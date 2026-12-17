#![windows_subsystem = "windows"]

use eframe::egui;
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
            .with_title("Lector PDF Rápido")
            .with_icon(load_app_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Lector PDF Rápido",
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
    show_menu: bool,
    is_fullscreen: bool,
    last_viewport_width: f32,
    page_texture: Option<egui::TextureHandle>,
    needs_render: bool,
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
            show_menu: false,
            is_fullscreen: false,
            last_viewport_width: 0.0,
            page_texture: None,
            needs_render: false,
            error_msg,
        };

        if let Some(arg_path) = std::env::args().nth(1) {
            app.open_pdf(PathBuf::from(arg_path));
        }

        app
    }

    fn open_pdf(&mut self, path: PathBuf) {
        let Some(pdfium) = self.pdfium else {
            self.error_msg = Some("Motor PDFium no inicializado.".to_string());
            return;
        };

        match pdfium.load_pdf_from_file(&path, None) {
            Ok(doc) => {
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

            if self.doc.is_some() {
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
                    self.open_pdf(path.clone());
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
                    if ui.button("Abrir PDF").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("PDF", &["pdf"])
                            .pick_file()
                        {
                            self.open_pdf(path);
                        }
                    }

                    ui.separator();

                    if self.doc.is_some() {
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

        let frame = egui::Frame::none().fill(egui::Color32::from_rgb(30, 30, 30));
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if !self.show_menu && ui.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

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

            if let Some(err) = &self.error_msg {
                ui.colored_label(egui::Color32::RED, err);
            }

            if let Some(texture) = &self.page_texture {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.image(texture);
                    });
                });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("Arrastra un PDF aquí o pulsa Esc para abrir el menú.");
                });
            }
        });
    }
}
