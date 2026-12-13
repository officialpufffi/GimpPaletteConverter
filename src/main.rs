#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod palette;
mod settings;
mod updater;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Vec2};
use palette::{Entry, Palette};
use std::{io::Cursor, path::PathBuf};

const ACCENT: Color32 = Color32::from_rgb(113, 173, 255);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([740.0, 540.0])
            .with_min_inner_size([740.0, 540.0])
            .with_drag_and_drop(true)
            .with_icon(icon()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "GimpPaletteConverter",
        options,
        Box::new(|cc| {
            let mut style = (*cc.egui_ctx.style()).clone();
            style.spacing.item_spacing = Vec2::new(12.0, 12.0);
            style.spacing.button_padding = Vec2::new(15.0, 10.0);
            cc.egui_ctx.set_style(style);
            let mut app = PaletteApp::new(&cc.egui_ctx);
            if let Some(path) = std::env::args_os().nth(1) {
                app.load(PathBuf::from(path));
            }
            Ok(Box::new(app))
        }),
    )
}

fn icon() -> egui::IconData {
    let decoder = png::Decoder::new(Cursor::new(include_bytes!("../assets/app.png")));
    let mut reader = decoder.read_info().expect("embedded icon");
    let mut pixels = vec![0; reader.output_buffer_size().expect("icon size")];
    let info = reader.next_frame(&mut pixels).expect("icon pixels");
    pixels.truncate(info.buffer_size());
    egui::IconData {
        rgba: pixels,
        width: info.width,
        height: info.height,
    }
}

struct PaletteApp {
    preferences: settings::Preferences,
    palette: Option<Palette>,
    source: Option<PathBuf>,
    columns: usize,
    size: usize,
    status: String,
    error: bool,
    library: bool,
    entries: Vec<Entry>,
    skipped: usize,
    search: String,
}

impl PaletteApp {
    fn new(ctx: &egui::Context) -> Self {
        Self {
            preferences: settings::Preferences::new(ctx),
            palette: None,
            source: None,
            columns: 8,
            size: 1,
            status: "Drop a GIMP palette to get started.".into(),
            error: false,
            library: false,
            entries: Vec::new(),
            skipped: 0,
            search: String::new(),
        }
    }
}

impl PaletteApp {
    fn load(&mut self, path: PathBuf) {
        match Palette::read(&path) {
            Ok(palette) => {
                self.columns = if palette.columns > 0 {
                    palette.columns.clamp(1, palette.max_columns())
                } else {
                    (palette.colors.len() as f64).sqrt().ceil() as usize
                };
                self.columns = self.columns.clamp(1, palette.max_columns());
                self.palette = Some(palette);
                self.source = Some(path);
                self.library = false;
                self.error = false;
                self.status = "Ready to export. Empty cells will be transparent.".into();
            }
            Err(error) => {
                self.status = error;
                self.error = true;
            }
        }
    }

    fn browse(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open GIMP palette")
            .add_filter("GIMP palettes", &["gpl"]);
        let root = palette::gimp_root();
        if root.is_dir() {
            dialog = dialog.set_directory(root);
        }
        if let Some(path) = dialog.pick_file() {
            self.load(path);
        }
    }

    fn open_library(&mut self) {
        (self.entries, self.skipped) = palette::discover_installed();
        self.search.clear();
        self.library = true;
    }

    fn save(&mut self) {
        let (Some(palette), Some(source)) = (&self.palette, &self.source) else {
            return;
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save palette as PNG")
            .add_filter("PNG image", &["png"])
            .set_file_name(
                source
                    .with_extension("png")
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
            );
        if let Some(parent) = source.parent() {
            dialog = dialog.set_directory(parent);
        }
        let Some(mut path) = dialog.save_file() else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("png");
        }
        if path == *source {
            self.status = "Choose a different file so your original palette is preserved.".into();
            self.error = true;
            return;
        }
        match palette.save(&path, self.columns, self.size) {
            Ok(()) => {
                self.status = format!("Saved {}", path.display());
                self.error = false;
            }
            Err(error) => {
                self.status = error;
                self.error = true;
            }
        }
    }

    fn library_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("‹  Back").clicked() {
                self.library = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Browse files…").clicked() {
                    self.browse();
                }
                if ui.button("Refresh").clicked() {
                    (self.entries, self.skipped) = palette::discover_installed();
                }
            });
        });
        ui.add_space(12.0);
        ui.heading("Choose a palette");
        ui.label(
            RichText::new(palette::gimp_root().to_string_lossy())
                .color(ui.visuals().weak_text_color()),
        );
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("Search palettes or GIMP version…")
                .desired_width(f32::INFINITY),
        );
        ui.label(
            RichText::new(format!(
                "{} palettes · {} unreadable files or folders skipped",
                self.entries.len(),
                self.skipped
            ))
            .small()
            .color(ui.visuals().weak_text_color()),
        );
        let query = self.search.trim().to_lowercase();
        let mut selected = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut shown = 0;
                for entry in &self.entries {
                    if !format!("{} {}", entry.palette.name, entry.version)
                        .to_lowercase()
                        .contains(&query)
                    {
                        continue;
                    }
                    shown += 1;
                    let frame = egui::Frame::new()
                        .fill(ui.visuals().widgets.noninteractive.bg_fill)
                        .corner_radius(8)
                        .inner_margin(14);
                    let response = frame
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&entry.palette.name).strong().size(16.0));
                                ui.label(
                                    RichText::new(format!(
                                        "GIMP {} · {} colors",
                                        entry.version,
                                        entry.palette.colors.len()
                                    ))
                                    .color(ui.visuals().weak_text_color()),
                                );
                            });
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 26.0),
                                Sense::hover(),
                            );
                            color_strip(ui, rect, &entry.palette.colors);
                        })
                        .response;
                    let click =
                        ui.interact(response.rect, response.id.with("palette"), Sense::click());
                    if click.hovered() {
                        ui.painter().rect_stroke(
                            response.rect,
                            8,
                            egui::Stroke::new(1.0_f32, ACCENT),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if click
                        .on_hover_text(entry.path.display().to_string())
                        .clicked()
                    {
                        selected = Some(entry.path.clone());
                    }
                    ui.add_space(6.0);
                }
                if shown == 0 {
                    ui.add_space(25.0);
                    ui.label(if self.entries.is_empty() {
                        "No palettes found. Use Browse files to choose a .gpl file."
                    } else {
                        "No palettes match your search."
                    });
                }
            });
        if let Some(path) = selected {
            self.load(path);
        }
    }

    fn main_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Your GIMP colors, ready for anything.")
                .color(ui.visuals().weak_text_color())
                .size(15.0),
        );
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if ui.button("Open palette…").clicked() {
                self.open_library();
            }
            ui.add_space(6.0);
            ui.label("Columns");
            let max_columns = self.palette.as_ref().map_or(256, Palette::max_columns);
            ui.add(
                egui::DragValue::new(&mut self.columns)
                    .range(1..=max_columns)
                    .speed(0.2),
            );
            ui.label("Swatch size");
            ui.add(
                egui::DragValue::new(&mut self.size)
                    .range(1..=256)
                    .speed(0.2)
                    .suffix(" px"),
            );
            let valid = self
                .palette
                .as_ref()
                .is_some_and(|p| p.dimensions(self.columns, self.size).is_ok());
            if ui
                .add_enabled(
                    valid,
                    egui::Button::new(RichText::new("Save PNG…").color(if valid {
                        Color32::WHITE
                    } else {
                        ui.visuals().weak_text_color()
                    }))
                    .fill(Color32::from_rgb(44, 91, 158)),
                )
                .clicked()
            {
                self.save();
            }
        });
        ui.add_space(6.0);
        if let Some(palette) = &self.palette {
            let rows = palette.colors.len().div_ceil(self.columns);
            ui.label(
                RichText::new(format!(
                    "{}  ·  {} colors  ·  {} × {} px",
                    palette.name,
                    palette.colors.len(),
                    self.columns * self.size,
                    rows * self.size
                ))
                .color(ui.visuals().weak_text_color()),
            );
            if let Err(error) = palette.dimensions(self.columns, self.size) {
                ui.colored_label(Color32::from_rgb(255, 160, 150), error);
            }
        } else {
            ui.label(RichText::new("No palette selected").color(ui.visuals().weak_text_color()));
        }
        ui.add_space(8.0);
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        ui.painter()
            .rect_filled(rect, 10, ui.visuals().extreme_bg_color);
        if let Some(palette) = &self.palette {
            let rows = palette.colors.len().div_ceil(self.columns);
            let space = rect.shrink(24.0);
            let cell = (space.width() / self.columns as f32)
                .min(space.height() / rows as f32)
                .max(0.0);
            let origin =
                rect.center() - Vec2::new(cell * self.columns as f32, cell * rows as f32) / 2.0;
            for index in 0..rows * self.columns {
                let min = origin
                    + Vec2::new(
                        (index % self.columns) as f32 * cell,
                        (index / self.columns) as f32 * cell,
                    );
                let max = min + Vec2::splat(cell);
                let bounds = Rect::from_min_max(
                    Pos2::new(min.x.round(), min.y.round()),
                    Pos2::new(max.x.round(), max.y.round()),
                );
                let color = palette
                    .colors
                    .get(index)
                    .map(|[r, g, b]| Color32::from_rgb(*r, *g, *b))
                    .unwrap_or(ui.visuals().faint_bg_color);
                ui.painter().rect_filled(bounds, 0, color);
            }
        } else {
            ui.painter().text(
                rect.center() - Vec2::new(0.0, 15.0),
                Align2::CENTER_CENTER,
                "Drop a .gpl palette here",
                FontId::proportional(21.0),
                ui.visuals().text_color(),
            );
            ui.painter().text(
                rect.center() + Vec2::new(0.0, 20.0),
                Align2::CENTER_CENTER,
                "or click to browse your palettes",
                FontId::proportional(14.0),
                ui.visuals().weak_text_color(),
            );
            if response.clicked() {
                self.open_library();
            }
        }
    }
}

impl eframe::App for PaletteApp {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.preferences.tick(ctx);
        if self.preferences.open && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.preferences.open = false;
        }
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(28, 16)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("GimpPaletteConverter").size(26.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if settings::gear(ui, self.preferences.open).clicked() {
                            if !self.preferences.open {
                                self.library = false;
                            }
                            self.preferences.open = !self.preferences.open;
                        }
                    });
                });
            });
        if let Some(path) = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .find_map(|file| file.path.clone())
        }) {
            self.load(path);
        }
        if self.library && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.library = false;
        }
        egui::TopBottomPanel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(28, 16)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.hyperlink_to("GitHub", settings::REPOSITORY);
                        ui.label(
                            RichText::new(concat!("v", env!("GPC_DISPLAY_VERSION")))
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        self.preferences.activity().unwrap_or(&self.status),
                                    )
                                    .color(
                                        if self.error && self.preferences.activity().is_none() {
                                            Color32::from_rgb(255, 160, 150)
                                        } else {
                                            ui.visuals().weak_text_color()
                                        },
                                    ),
                                )
                                .wrap(),
                            );
                        });
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(28),
            )
            .show(ctx, |ui| {
                if self.preferences.open {
                    self.preferences.settings_ui(ui, ctx);
                } else if self.library {
                    self.library_ui(ui);
                } else {
                    self.main_ui(ui);
                }
            });
        self.preferences.show_notification(ctx);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop"),
            ));
            let rect = ctx.content_rect();
            painter.rect_filled(rect, 0, Color32::from_black_alpha(210));
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Drop to open palette",
                FontId::proportional(26.0),
                Color32::WHITE,
            );
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.preferences.install_pending();
    }
}

fn color_strip(ui: &egui::Ui, rect: Rect, colors: &[[u8; 3]]) {
    let count = colors.len().min(128);
    for index in 0..count {
        let [r, g, b] = colors[index * colors.len() / count];
        let left = rect.left() + rect.width() * index as f32 / count as f32;
        let right = rect.left() + rect.width() * (index + 1) as f32 / count as f32;
        ui.painter().rect_filled(
            Rect::from_min_max(Pos2::new(left, rect.top()), Pos2::new(right, rect.bottom())),
            0,
            Color32::from_rgb(r, g, b),
        );
    }
}
