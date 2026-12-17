mod epub_reader;

use eframe::egui;
use epub_reader::{EpubBlock, EpubBook};

const SAMPLE_EPUB: &[u8] = include_bytes!("../ejemplo.epub");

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

struct AndroidReaderApp {
    book: Option<EpubBook>,
    current_chapter: usize,
    font_size: f32,
    night_mode: bool,
    error_msg: Option<String>,
}

impl AndroidReaderApp {
    fn new() -> Self {
        let (book, error_msg) = match EpubBook::load_from_bytes(SAMPLE_EPUB) {
            Ok(b) => (Some(b), None),
            Err(e) => (None, Some(e)),
        };

        Self {
            book,
            current_chapter: 0,
            font_size: 20.0,
            night_mode: true,
            error_msg,
        }
    }
}

impl eframe::App for AndroidReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (bg, text_color, heading_color) = if self.night_mode {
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
        };

        egui::TopBottomPanel::top("android_bar").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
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
                }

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
            });
            ui.add_space(6.0);
        });

        let frame = egui::Frame::none().fill(bg);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if let Some(err) = &self.error_msg {
                ui.colored_label(egui::Color32::RED, err);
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
            }
        });
    }
}
