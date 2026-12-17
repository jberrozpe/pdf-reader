mod epub_reader;

use eframe::egui;
use epub_reader::{EpubBlock, EpubBook};
use pdfium_render::prelude::*;
use std::path::PathBuf;

const SAMPLE_EPUB: &[u8] = include_bytes!("../ejemplo.epub");
const SAMPLE_PDF: &[u8] = include_bytes!("../ejemplo.pdf");

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: android_activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |builder| {
            builder.with_android_app(app);
        })),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "Lector PDF y EPUB",
        options,
        Box::new(|_cc| Ok(Box::new(AndroidReaderApp::new()))),
    );
}

fn init_pdfium() -> Result<&'static Pdfium, String> {
    let bindings = Pdfium::bind_to_library("libpdfium.so")
        .or_else(|_| Pdfium::bind_to_system_library());

    bindings
        .map(|b| &*Box::leak(Box::new(Pdfium::new(b))))
        .map_err(|e| format!("No se pudo cargar libpdfium.so: {e}"))
}

fn scan_device_files() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in ["/sdcard/Download", "/sdcard/Documents"] {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                        if ext.eq_ignore_ascii_case("pdf") || ext.eq_ignore_ascii_case("epub") {
                            found.push(path);
                        }
                    }
                }
            }
        }
    }
    found.sort();
    found
}

struct AndroidReaderApp {
    pdfium: Option<&'static Pdfium>,
    doc: Option<PdfDocument<'static>>,
    current_page: u16,
    page_count: u16,
    zoom: f32,
    fit_width: bool,
    last_viewport_width: f32,
    page_texture: Option<egui::TextureHandle>,
    needs_render: bool,

    book: Option<EpubBook>,
    current_chapter: usize,
    font_size: f32,
    night_mode: bool,

    show_files: bool,
    device_files: Vec<PathBuf>,
    error_msg: Option<String>,
}

impl AndroidReaderApp {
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

            book: None,
            current_chapter: 0,
            font_size: 20.0,
            night_mode: true,

            show_files: false,
            device_files: Vec::new(),
            error_msg,
        };

        app.open_sample_pdf();
        app
    }

    fn open_sample_pdf(&mut self) {
        let Some(pdfium) = self.pdfium else {
            self.open_sample_epub();
            return;
        };

        match pdfium.load_pdf_from_byte_slice(SAMPLE_PDF, None) {
            Ok(doc) => {
                self.book = None;
                self.page_count = doc.pages().len();
                self.doc = Some(doc);
                self.current_page = 0;
                self.needs_render = true;
                self.show_files = false;
                self.error_msg = None;
            }
            Err(e) => {
                self.error_msg = Some(format!("Error al cargar PDF de ejemplo: {e}"));
            }
        }
    }

    fn open_sample_epub(&mut self) {
        match EpubBook::load_from_bytes(SAMPLE_EPUB) {
            Ok(b) => {
                self.doc = None;
                self.page_texture = None;
                self.page_count = 0;
                self.book = Some(b);
                self.current_chapter = 0;
                self.show_files = false;
                self.error_msg = None;
            }
            Err(e) => {
                self.error_msg = Some(e);
            }
        }
    }

    fn open_file(&mut self, path: PathBuf) {
        let is_epub = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("epub"))
            .unwrap_or(false);

        if is_epub {
            match std::fs::read(&path) {
                Ok(bytes) => match EpubBook::load_from_bytes(&bytes) {
                    Ok(b) => {
                        self.doc = None;
                        self.page_texture = None;
                        self.page_count = 0;
                        self.book = Some(b);
                        self.current_chapter = 0;
                        self.show_files = false;
                        self.error_msg = None;
                    }
                    Err(e) => self.error_msg = Some(e),
                },
                Err(e) => self.error_msg = Some(format!("No se pudo leer el archivo: {e}")),
            }
        } else {
            let Some(pdfium) = self.pdfium else {
                self.error_msg = Some("Motor PDFium no disponible.".to_string());
                return;
            };
            match pdfium.load_pdf_from_file(&path, None) {
                Ok(doc) => {
                    self.book = None;
                    self.page_count = doc.pages().len();
                    self.doc = Some(doc);
                    self.current_page = 0;
                    self.needs_render = true;
                    self.show_files = false;
                    self.error_msg = None;
                }
                Err(e) => self.error_msg = Some(format!("Error al abrir PDF: {e}")),
            }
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
                    available_width.clamp(200.0, 2400.0) as i32
                } else {
                    (page.width().value * self.zoom).clamp(200.0, 2400.0) as i32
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
                    Err(e) => self.error_msg = Some(format!("Error al renderizar: {e}")),
                }
            }
            Err(e) => self.error_msg = Some(format!("Error al cargar página: {e}")),
        }
    }
}

impl eframe::App for AndroidReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (bg, text_color, heading_color) = if self.book.is_some() {
            if self.night_mode {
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

        egui::TopBottomPanel::top("android_bar").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(" 📂 Abrir ").clicked() {
                    self.show_files = !self.show_files;
                    if self.show_files {
                        self.device_files = scan_device_files();
                    }
                }
                ui.separator();

                if let Some(book) = &self.book {
                    let total = book.chapters.len();
                    if ui.button(" ◀ ").clicked() && self.current_chapter > 0 {
                        self.current_chapter -= 1;
                    }
                    ui.label(format!("{}/{}", self.current_chapter + 1, total));
                    if ui.button(" ▶ ").clicked() && self.current_chapter + 1 < total {
                        self.current_chapter += 1;
                    }
                    ui.separator();

                    if ui.button(" A- ").clicked() {
                        self.font_size = (self.font_size - 2.0).max(12.0);
                    }
                    if ui.button(" A+ ").clicked() {
                        self.font_size = (self.font_size + 2.0).min(40.0);
                    }
                    ui.separator();

                    let mode_label = if self.night_mode { "☀ Día" } else { "🌙 Noche" };
                    if ui.button(mode_label).clicked() {
                        self.night_mode = !self.night_mode;
                    }
                } else if self.doc.is_some() {
                    if ui.button(" ◀ ").clicked() && self.current_page > 0 {
                        self.current_page -= 1;
                        self.needs_render = true;
                    }
                    ui.label(format!("{}/{}", self.current_page + 1, self.page_count));
                    if ui.button(" ▶ ").clicked() && self.current_page + 1 < self.page_count {
                        self.current_page += 1;
                        self.needs_render = true;
                    }
                    ui.separator();

                    if ui.button(" - ").clicked() {
                        self.fit_width = false;
                        self.zoom = (self.zoom - 0.25).max(0.5);
                        self.needs_render = true;
                    }
                    if ui.button(" + ").clicked() {
                        self.fit_width = false;
                        self.zoom = (self.zoom + 0.25).min(4.0);
                        self.needs_render = true;
                    }
                    if ui.checkbox(&mut self.fit_width, "Ajustar").changed() {
                        self.needs_render = true;
                    }
                }
            });
            ui.add_space(6.0);
        });

        let frame = egui::Frame::none().fill(bg);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if let Some(err) = &self.error_msg {
                ui.colored_label(egui::Color32::RED, err);
            }

            if self.show_files {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(12.0);
                    ui.heading("Documentos de ejemplo");
                    ui.horizontal(|ui| {
                        if ui.button("📄 Abrir PDF ejemplo").clicked() {
                            self.open_sample_pdf();
                        }
                        if ui.button("📖 Abrir EPUB ejemplo").clicked() {
                            self.open_sample_epub();
                        }
                    });
                    ui.add_space(16.0);
                    ui.heading("Descargas y Documentos del móvil");
                    if self.device_files.is_empty() {
                        ui.label("No se encontraron PDF/EPUB en /sdcard/Download ni /sdcard/Documents (o faltan permisos de almacenamiento).");
                    } else {
                        let files = self.device_files.clone();
                        for path in files {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("archivo");
                            if ui.button(name).clicked() {
                                self.open_file(path);
                            }
                        }
                    }
                });
                return;
            }

            if let Some(book) = &self.book {
                let chapter = &book.chapters[self.current_chapter];
                egui::ScrollArea::vertical()
                    .id_salt(self.current_chapter)
                    .show(ui, |ui| {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(20.0, 24.0))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(&book.title)
                                        .size(self.font_size * 0.9)
                                        .color(heading_color),
                                );
                                ui.add_space(12.0);

                                for block in &chapter.blocks {
                                    match block {
                                        EpubBlock::Heading1(t) => {
                                            ui.label(
                                                egui::RichText::new(t)
                                                    .size(self.font_size * 1.4)
                                                    .strong()
                                                    .color(heading_color),
                                            );
                                            ui.add_space(12.0);
                                        }
                                        EpubBlock::Heading2(t) => {
                                            ui.label(
                                                egui::RichText::new(t)
                                                    .size(self.font_size * 1.2)
                                                    .strong()
                                                    .color(heading_color),
                                            );
                                            ui.add_space(10.0);
                                        }
                                        EpubBlock::Paragraph(t) => {
                                            ui.label(
                                                egui::RichText::new(t)
                                                    .size(self.font_size)
                                                    .color(text_color),
                                            );
                                            ui.add_space(self.font_size * 0.65);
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
                    egui::ScrollArea::both().show(ui, |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.image(texture);
                        });
                    });
                }
            }
        });
    }
}
