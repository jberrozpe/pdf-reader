#![windows_subsystem = "windows"]

mod epub_reader;

use eframe::egui;
use epub_reader::{EpubBlock, EpubBook};
use pdfium_render::prelude::*;
use std::path::PathBuf;

fn load_app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("No se pudo cargar assets/icon.png")
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 1000.0])
            .with_decorations(false)
            .with_title("Lector PDF y EPUB Rápido")
            .with_icon(load_app_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Lector PDF y EPUB Rápido",
        options,
        Box::new(|_cc| Ok(Box::new(PdfReaderApp::new()))),
    )
}

const PDFIUM_DLL: &[u8] = include_bytes!("../pdfium.dll");

fn ensure_embedded_pdfium() -> Result<PathBuf, std::io::Error> {
    let dir = std::env::temp_dir().join("pdf-reader");
    std::fs::create_dir_all(&dir)?;
    let dll_path = dir.join("pdfium.dll");

    let needs_write = match std::fs::metadata(&dll_path) {
        Ok(meta) => meta.len() != PDFIUM_DLL.len() as u64,
        Err(_) => true,
    };

    if needs_write {
        std::fs::write(&dll_path, PDFIUM_DLL)?;
    }

    Ok(dir)
}

fn init_pdfium() -> Result<&'static Pdfium, String> {
    let bindings = ensure_embedded_pdfium()
        .ok()
        .and_then(|dir| {
            Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(
                dir.to_str().unwrap_or("./"),
            ))
            .ok()
        })
        .ok_or_else(|| PdfiumError::UnrecognizedPath)
        .or_else(|_| Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path("./")))
        .or_else(|_| Pdfium::bind_to_system_library());

    bindings
        .map(|b| &*Box::leak(Box::new(Pdfium::new(b))))
        .map_err(|e| format!("No se encontró pdfium.dll: {e}"))
}

struct PdfReaderApp {
    pdfium: Option<&'static Pdfium>,
    doc: Option<PdfDocument<'static>>,
    current_page: u16,
    page_count: u16,
    zoom: f32,
    fit_width: bool,
    last_viewport_width: f32,
    page_texture: Option<egui::TextureHandle>,
    needs_render: bool,

    epub_book: Option<EpubBook>,
    current_chapter: usize,
    epub_font_size: f32,
    epub_night_mode: bool,

    show_menu: bool,
    is_fullscreen: bool,
    error_msg: Option<String>,
}

impl PdfReaderApp {
    fn new() -> Self {
        let (pdfium, error_msg) = match init_pdfium() {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e)),
        };

        let mut app = Self {
            pdfium,
            doc: None,
            current_page: 0,
            page_count: 0,
            zoom: 1.0,
            fit_width: true,
            last_viewport_width: 0.0,
            page_texture: None,
            needs_render: false,

            epub_book: None,
            current_chapter: 0,
            epub_font_size: 19.0,
            epub_night_mode: true,

            show_menu: false,
            is_fullscreen: false,
            error_msg,
        };

        if let Some(arg_path) = std::env::args().nth(1) {
            app.open_file(PathBuf::from(arg_path));
        }

        app
    }

    fn open_file(&mut self, path: PathBuf) {
        let is_epub = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("epub"))
            .unwrap_or(false);

        if is_epub {
            self.open_epub(path);
        } else {
            self.open_pdf(path);
        }
    }

    fn open_epub(&mut self, path: PathBuf) {
        match EpubBook::load(&path) {
            Ok(book) => {
                self.doc = None;
                self.page_texture = None;
                self.page_count = 0;
                self.epub_book = Some(book);
                self.current_chapter = 0;
                self.error_msg = None;
            }
            Err(e) => {
                self.error_msg = Some(e);
            }
        }
    }

    fn open_pdf(&mut self, path: PathBuf) {
        let Some(pdfium) = self.pdfium else {
            self.error_msg = Some("Motor PDFium no inicializado.".to_string());
            return;
        };

        match pdfium.load_pdf_from_file(&path, None) {
            Ok(doc) => {
                self.epub_book = None;
                self.page_count = doc.pages().len();
                self.doc = Some(doc);
                self.current_page = 0;
                self.needs_render = true;
                self.error_msg = None;
            }
            Err(e) => {
                self.error_msg = Some(format!("Error al abrir el PDF: {e}"));
            }
        }
    }

    fn next_page(&mut self) {
        if self.current_page + 1 < self.page_count {
            self.current_page += 1;
            self.needs_render = true;
        }
    }

    fn prev_page(&mut self) {
        if self.current_page > 0 {
            self.current_page -= 1;
            self.needs_render = true;
        }
    }

    fn next_chapter(&mut self) {
        if let Some(book) = &self.epub_book {
            if self.current_chapter + 1 < book.chapters.len() {
                self.current_chapter += 1;
            }
        }
    }

    fn prev_chapter(&mut self) {
        if self.current_chapter > 0 {
            self.current_chapter -= 1;
        }
    }

    fn render_current_page(&mut self, ctx: &egui::Context, available_width: f32) {
        self.needs_render = false;

        let Some(doc) = &self.doc else {
            return;
        };

        if self.page_count == 0 {
            return;
        }

        match doc.pages().get(self.current_page) {
            Ok(page) => {
                let target_width = if self.fit_width {
                    (available_width.clamp(100.0, 4000.0)) as i32
                } else {
                    ((page.width().value * self.zoom).clamp(100.0, 4000.0)) as i32
                };

                let config = PdfRenderConfig::new().set_target_width(target_width);

                match page.render_with_config(&config) {
                    Ok(bitmap) => {
                        let rgba = bitmap.as_rgba_bytes();
                        let w = bitmap.width() as usize;
                        let h = bitmap.height() as usize;
                        let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                        self.page_texture = Some(ctx.load_texture(
                            "pdf_page",
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                        self.error_msg = None;
                    }
                    Err(e) => {
                        self.error_msg = Some(format!("Error al renderizar página: {e}"));
                    }
                }
            }
            Err(e) => {
                self.error_msg = Some(format!("Error al cargar página: {e}"));
            }
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let mut do_close = false;
        let mut toggle_max = false;
        let mut do_minimize = false;

        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                self.show_menu = !self.show_menu;
            }
            if i.key_pressed(egui::Key::Num0) || (i.modifiers.ctrl && i.key_pressed(egui::Key::Q)) {
                do_close = true;
            }
            if i.key_pressed(egui::Key::ArrowRight) {
                toggle_max = true;
            }
            if i.key_pressed(egui::Key::ArrowLeft) {
                do_minimize = true;
            }

            if self.epub_book.is_some() {
                if i.key_pressed(egui::Key::N) {
                    self.epub_night_mode = !self.epub_night_mode;
                }
                if i.key_pressed(egui::Key::PageDown) {
                    self.next_chapter();
                } else if i.key_pressed(egui::Key::PageUp) {
                    self.prev_chapter();
                }

                if i.modifiers.shift {
                    let scroll = if i.raw_scroll_delta.y.abs() > i.raw_scroll_delta.x.abs() {
                        i.raw_scroll_delta.y
                    } else {
                        i.raw_scroll_delta.x
                    };
                    if scroll > 1.0 {
                        self.epub_font_size = (self.epub_font_size + 1.5).min(40.0);
                    } else if scroll < -1.0 {
                        self.epub_font_size = (self.epub_font_size - 1.5).max(12.0);
                    }
                }
            } else if self.doc.is_some() {
                if i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::PageDown) {
                    self.next_page();
                } else if i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::PageUp) {
                    self.prev_page();
                }

                let scroll_y = i.raw_scroll_delta.y;
                if i.modifiers.shift {
                    let zoom_delta = if scroll_y.abs() > i.raw_scroll_delta.x.abs() {
                        scroll_y
                    } else {
                        i.raw_scroll_delta.x
                    };
                    if zoom_delta > 1.0 {
                        self.fit_width = false;
                        self.zoom = (self.zoom + 0.15).min(5.0);
                        self.needs_render = true;
                    } else if zoom_delta < -1.0 {
                        self.fit_width = false;
                        self.zoom = (self.zoom - 0.15).max(0.25);
                        self.needs_render = true;
                    }
                } else if scroll_y < -1.0 {
                    self.next_page();
                } else if scroll_y > 1.0 {
                    self.prev_page();
                }
            }

            if let Some(dropped) = i.raw.dropped_files.first() {
                if let Some(path) = &dropped.path {
                    self.open_file(path.clone());
                }
            }
        });

        if do_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if toggle_max {
            self.is_fullscreen = !self.is_fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(self.is_fullscreen));
        }
        if do_minimize {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }
}

impl eframe::App for PdfReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_input(ctx);

        if self.show_menu {
            egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Abrir PDF / EPUB").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Documentos (PDF, EPUB)", &["pdf", "epub"])
                            .pick_file()
                        {
                            self.open_file(path);
                        }
                    }

                    ui.separator();

                    if let Some(book) = &self.epub_book {
                        let total = book.chapters.len();
                        let title = book.title.clone();
                        ui.label(egui::RichText::new(title).strong());
                        ui.separator();

                        if ui.button("◀ Cap.").clicked() {
                            self.prev_chapter();
                        }
                        ui.label(format!("Cap. {} / {}", self.current_chapter + 1, total));
                        if ui.button("Cap. ▶").clicked() {
                            self.next_chapter();
                        }

                        ui.separator();

                        if ui.button("A-").clicked() {
                            self.epub_font_size = (self.epub_font_size - 2.0).max(12.0);
                        }
                        ui.label(format!("{:.0} px", self.epub_font_size));
                        if ui.button("A+").clicked() {
                            self.epub_font_size = (self.epub_font_size + 2.0).min(40.0);
                        }

                        ui.separator();

                        let mode_label = if self.epub_night_mode {
                            "☀ Modo día (N)"
                        } else {
                            "🌙 Modo noche (N)"
                        };
                        if ui.button(mode_label).clicked() {
                            self.epub_night_mode = !self.epub_night_mode;
                        }
                    } else if self.doc.is_some() {
                        if ui.button("◀ Anterior").clicked() {
                            self.prev_page();
                        }

                        ui.label(format!(
                            "Página {} / {}",
                            self.current_page + 1,
                            self.page_count
                        ));

                        if ui.button("Siguiente ▶").clicked() {
                            self.next_page();
                        }

                        ui.separator();

                        if ui.checkbox(&mut self.fit_width, "Ajustar al ancho").changed() {
                            self.needs_render = true;
                        }

                        if !self.fit_width {
                            if ui.button("➖").clicked() && self.zoom > 0.25 {
                                self.zoom = (self.zoom - 0.25).max(0.25);
                                self.needs_render = true;
                            }
                            ui.label(format!("{:.0}%", self.zoom * 100.0));
                            if ui.button("➕").clicked() && self.zoom < 5.0 {
                                self.zoom = (self.zoom + 0.25).min(5.0);
                                self.needs_render = true;
                            }
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("✕ Cerrar").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        ui.label("Esc: menú");
                    });
                });
            });
        }

        let (bg, text_color, heading_color) = if self.epub_book.is_some() {
            if self.epub_night_mode {
                (
                    egui::Color32::from_rgb(24, 26, 30),
                    egui::Color32::from_rgb(220, 224, 230),
                    egui::Color32::from_rgb(120, 215, 255),
                )
            } else {
                (
                    egui::Color32::from_rgb(247, 243, 233),
                    egui::Color32::from_rgb(34, 34, 34),
                    egui::Color32::from_rgb(20, 70, 120),
                )
            }
        } else {
            (
                egui::Color32::from_rgb(30, 30, 30),
                egui::Color32::LIGHT_GRAY,
                egui::Color32::WHITE,
            )
        };

        let frame = egui::Frame::none().fill(bg);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if !self.show_menu && ui.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            if let Some(err) = &self.error_msg {
                ui.colored_label(egui::Color32::RED, err);
            }

            if let Some(book) = &self.epub_book {
                let chapter = &book.chapters[self.current_chapter];
                let available_w = ui.available_width();
                let col_w = available_w.min(760.0);
                let side_margin = ((available_w - col_w) * 0.5).max(24.0);

                egui::ScrollArea::vertical()
                    .id_salt(self.current_chapter)
                    .show(ui, |ui| {
                        egui::Frame::none()
                            .inner_margin(egui::Margin {
                                left: side_margin,
                                right: side_margin,
                                top: 36.0,
                                bottom: 48.0,
                            })
                            .show(ui, |ui| {
                                ui.set_width(col_w - 48.0_f32.min(col_w * 0.1));
                                for block in &chapter.blocks {
                                    match block {
                                        EpubBlock::Heading1(t) => {
                                            ui.add_space(12.0);
                                            ui.label(
                                                egui::RichText::new(t)
                                                    .size(self.epub_font_size * 1.45)
                                                    .strong()
                                                    .color(heading_color),
                                            );
                                            ui.add_space(14.0);
                                        }
                                        EpubBlock::Heading2(t) => {
                                            ui.add_space(10.0);
                                            ui.label(
                                                egui::RichText::new(t)
                                                    .size(self.epub_font_size * 1.2)
                                                    .strong()
                                                    .color(heading_color),
                                            );
                                            ui.add_space(10.0);
                                        }
                                        EpubBlock::Paragraph(t) => {
                                            ui.label(
                                                egui::RichText::new(t)
                                                    .size(self.epub_font_size)
                                                    .color(text_color),
                                            );
                                            ui.add_space(self.epub_font_size * 0.65);
                                        }
                                    }
                                }
                            });
                    });
            } else {
                let available_width = ui.available_width();
                if self.fit_width && (available_width - self.last_viewport_width).abs() > 12.0 {
                    self.last_viewport_width = available_width;
                    if self.doc.is_some() {
                        self.needs_render = true;
                    }
                }

                if self.needs_render {
                    self.render_current_page(ctx, available_width);
                }

                if let Some(texture) = &self.page_texture {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.image(texture);
                        });
                    });
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.label("Arrastra un PDF o EPUB aquí, o pulsa Esc para abrir el menú.");
                    });
                }
            }
        });
    }
}
