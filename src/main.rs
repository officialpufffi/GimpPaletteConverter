#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod formats;
mod image_palette;
mod palette;
mod settings;
mod updater;
mod wheel;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Vec2};
use formats::Format;
use palette::{ColorOrder, Entry, Palette};
use std::{io::Cursor, path::PathBuf, sync::mpsc, time::Duration};

const ACCENT: Color32 = Color32::from_rgb(113, 173, 255);
const CONTROL_HEIGHT: f32 = 32.0;

fn control_switch(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    let text_color = if ui.is_enabled() {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let galley = ui.painter().layout_no_wrap(
        label.into(),
        egui::TextStyle::Button.resolve(ui.style()),
        text_color,
    );
    let (rect, mut response) = ui.allocate_exact_size(
        Vec2::new(40.0 + galley.size().x, CONTROL_HEIGHT),
        Sense::click(),
    );
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, label)
    });
    let track = Rect::from_center_size(
        Pos2::new(rect.left() + 16.0, rect.center().y),
        Vec2::new(32.0, 18.0),
    );
    let fill = if *value {
        Color32::from_rgb(55, 121, 205)
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    ui.painter().rect_filled(track, 9, fill);
    let position = ui.ctx().animate_bool(response.id, *value);
    ui.painter().circle_filled(
        Pos2::new(track.left() + 9.0 + position * 14.0, track.center().y),
        6.0,
        Color32::WHITE,
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 40.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            6,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Outside,
        );
    }
    response
}

struct LoadedImage {
    source: Option<PathBuf>,
    name: String,
    colors: image_palette::ImageColors,
}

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
    image_mode: bool,
    image_colors: Option<image_palette::ImageColors>,
    maximum_colors: usize,
    pending_image: Option<mpsc::Receiver<Result<LoadedImage, String>>>,
    source_name: String,
    default_columns: usize,
    auto_columns: bool,
    original_colors: Vec<[u8; 3]>,
    color_order: ColorOrder,
    reverse_order: bool,
    output_format: Format,
    clipboard: clipboard::Clipboard,
    paste_shortcut: clipboard::PasteShortcut,
}

impl PaletteApp {
    fn new(ctx: &egui::Context) -> Self {
        Self {
            preferences: settings::Preferences::new(ctx),
            palette: None,
            source: None,
            columns: 8,
            size: 1,
            status: "Open or drop a GIMP palette or image to get started.".into(),
            error: false,
            library: false,
            entries: Vec::new(),
            skipped: 0,
            search: String::new(),
            image_mode: false,
            image_colors: None,
            maximum_colors: image_palette::DEFAULT_COLORS,
            pending_image: None,
            source_name: String::new(),
            default_columns: 8,
            auto_columns: true,
            original_colors: Vec::new(),
            color_order: ColorOrder::Original,
            reverse_order: false,
            output_format: Format::Png,
            clipboard: clipboard::Clipboard::default(),
            paste_shortcut: clipboard::PasteShortcut::default(),
        }
    }
}

impl PaletteApp {
    fn load(&mut self, path: PathBuf) {
        if self.pending_image.is_some() {
            return;
        }
        if !formats::is_palette(&path) {
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let input = path.clone();
            self.start_image(Some(path), name, move || {
                image_palette::ImageColors::read(&input)
            });
            return;
        }
        match formats::read(&path) {
            Ok(palette) => {
                self.use_palette(palette, Some(path));
            }
            Err(error) => {
                self.status = error;
                self.error = true;
            }
        }
    }

    fn clear(&mut self) {
        self.pending_image = None;
        self.image_mode = false;
        self.image_colors = None;
        self.palette = None;
        self.source = None;
        self.source_name.clear();
        self.original_colors.clear();
        self.default_columns = 8;
        self.columns = 8;
        self.library = false;
        self.error = false;
        self.status = "Open, drop or paste a GIMP palette or image.".into();
    }

    fn use_palette(&mut self, palette: Palette, source: Option<PathBuf>) {
        self.clear();
        self.output_format = Format::Png;
        self.source_name = palette.name.clone();
        self.original_colors = palette.colors.clone();
        self.default_columns = if palette.columns > 0 {
            palette.columns
        } else {
            (palette.colors.len() as f64).sqrt().ceil() as usize
        }
        .clamp(1, palette.max_columns());
        self.columns = self.default_columns;
        self.palette = Some(palette);
        self.apply_color_order();

        self.source = source;
        self.preferences.open = false;
        self.status = "Ready to export. Empty cells will be transparent.".into();
    }

    fn start_image(
        &mut self,
        source: Option<PathBuf>,
        name: String,
        read: impl FnOnce() -> Result<image_palette::ImageColors, String> + Send + 'static,
    ) {
        self.clear();
        self.image_mode = true;
        self.output_format = Format::Gpl;
        self.preferences.open = false;
        self.status = "Reading image colors…".into();
        let (sender, receiver) = mpsc::channel();
        self.pending_image = Some(receiver);
        std::thread::spawn(move || {
            let result = read().map(|colors| LoadedImage {
                source,
                name,
                colors,
            });
            let _ = sender.send(result);
        });
    }

    fn reset_columns(&mut self) {
        self.columns = self.palette.as_ref().map_or(8, |palette| {
            self.default_columns.clamp(1, palette.max_columns())
        });
        self.apply_color_order();
    }

    fn apply_color_order(&mut self) {
        if self.color_order == ColorOrder::ColorWheel {
            self.size = 1;
        }
        if let Some(palette) = &mut self.palette {
            palette.columns = self.columns;
            palette.apply_order(&self.original_colors, self.color_order, self.reverse_order);
        }
    }

    fn valid_export(&self) -> bool {
        self.palette.as_ref().is_some_and(|palette| {
            !self.output_format.has_layout()
                || palette.dimensions(self.columns, self.export_size()).is_ok()
        })
    }

    fn export_size(&self) -> usize {
        if self.image_mode { 1 } else { self.size }
    }

    fn columns_ui(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.label("Columns");
        let maximum = self.palette.as_ref().map_or(256, Palette::max_columns);
        if ui
            .add_sized(
                [56.0, height],
                egui::DragValue::new(&mut self.columns)
                    .range(1..=maximum)
                    .speed(0.2),
            )
            .changed()
        {
            self.apply_color_order();
        }

        if ui
            .add_enabled(
                self.palette.is_some(),
                egui::Button::new("Reset").min_size(Vec2::new(64.0, height)),
            )
            .on_hover_text("Reset columns to the source default")
            .clicked()
        {
            self.reset_columns();
        }
        if control_switch(ui, &mut self.auto_columns, "Auto reset")
            .on_hover_text("Reset columns automatically when the palette color count changes")
            .changed()
            && self.auto_columns
        {
            self.reset_columns();
        }
    }

    fn paste(&mut self, text: Option<&str>) {
        if self.pending_image.is_some() {
            return;
        }
        match self.clipboard.read(text) {
            Ok(clipboard::Content::Palette(palette)) => self.use_palette(palette, None),
            Ok(clipboard::Content::File(path)) => self.load(path),
            Ok(clipboard::Content::Image {
                width,
                height,
                pixels,
            }) => {
                self.start_image(None, "Clipboard image".into(), move || {
                    image_palette::ImageColors::from_rgba(width, height, &pixels)
                });
            }
            Err(error) => {
                self.status = error;
                self.error = true;
            }
        }
    }

    fn copy_to_clipboard(&mut self) {
        let Some(palette) = &self.palette else {
            return;
        };
        let result = if self.output_format == Format::Png {
            self.clipboard
                .copy_image(palette, self.columns, self.export_size())
        } else {
            formats::text(
                palette,
                self.output_format,
                self.columns,
                self.export_size(),
            )
            .and_then(|text| self.clipboard.copy_text(text))
        };
        match result {
            Ok(()) => {
                self.status = format!(
                    "Copied {} {} to clipboard.",
                    self.output_format.label(),
                    if self.output_format == Format::Png {
                        "image"
                    } else {
                        "palette text"
                    }
                );
                self.error = false;
            }
            Err(error) => {
                self.status = error;
                self.error = true;
            }
        }
    }

    fn rebuild_image_palette(&mut self) {
        let Some(colors) = &self.image_colors else {
            return;
        };
        match colors.palette(&self.source_name, self.maximum_colors) {
            Ok(palette) => {
                self.original_colors = palette.colors.clone();
                self.default_columns = palette.columns.clamp(1, palette.max_columns());
                self.columns = if self.auto_columns {
                    self.default_columns
                } else {
                    self.columns.clamp(1, palette.max_columns())
                };
                self.status = format!(
                    "{} colors · Ready to save a GIMP palette.",
                    palette.colors.len()
                );
                self.palette = Some(palette);
                self.apply_color_order();

                self.error = false;
            }
            Err(error) => {
                self.status = error;
                self.error = true;
            }
        }
    }

    fn poll_image(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.pending_image else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Image loading stopped unexpectedly.".into())
            }
        };
        self.pending_image = None;
        match result {
            Ok(image) => {
                self.source = image.source;
                self.source_name = image.name;
                self.image_colors = Some(image.colors);
                self.rebuild_image_palette();
                self.reset_columns();
            }
            Err(error) => {
                self.status = error;
                self.error = true;
            }
        }
    }

    fn browse_image(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open image")
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
            .pick_file()
        {
            self.load(path);
        }
    }

    fn browse(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open palette")
            .add_filter("Palettes", formats::PALETTE_EXTENSIONS);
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
        let Some(palette) = &self.palette else {
            return;
        };
        let extension = self.output_format.extension();
        let source = self
            .source
            .clone()
            .unwrap_or_else(|| PathBuf::from(&self.source_name));
        let mut dialog = rfd::FileDialog::new()
            .set_title(format!("Save {}", self.output_format.label()))
            .add_filter(self.output_format.label(), &[extension])
            .set_file_name(
                source
                    .with_extension(extension)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
            );
        if let Some(parent) = self.source.as_ref().and_then(|path| path.parent()) {
            dialog = dialog.set_directory(parent);
        }
        let Some(mut path) = dialog.save_file() else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension(extension);
        }
        if !path
            .extension()
            .is_some_and(|value| value.eq_ignore_ascii_case(extension))
        {
            self.status = format!("The output filename must have a .{extension} extension.");
            self.error = true;
            return;
        }
        if self.source.as_ref().is_some_and(|source| {
            path == *source
                || std::fs::canonicalize(&path)
                    .ok()
                    .zip(std::fs::canonicalize(source).ok())
                    .is_some_and(|(output, input)| output == input)
        }) {
            self.status = "Choose a different file so your original is preserved.".into();
            self.error = true;
            return;
        }
        let result = formats::save(
            palette,
            &path,
            self.output_format,
            self.columns,
            self.export_size(),
        );
        match result {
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
                        "No GIMP palettes found. Use Browse files to open another palette."
                    } else {
                        "No palettes match your search."
                    });
                }
            });
        if let Some(path) = selected {
            self.load(path);
        }
    }

    fn save_control(&mut self, ui: &mut egui::Ui, height: f32) {
        let valid = self.valid_export();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(144.0, height), Sense::hover());
        let split = rect.right() - 32.0;
        let save_rect = Rect::from_min_max(rect.min, Pos2::new(split, rect.bottom()));
        let format_rect = Rect::from_min_max(Pos2::new(split, rect.top()), rect.max);
        let save = ui.interact(
            save_rect,
            ui.id().with("save_export"),
            if valid {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let format = ui.interact(format_rect, ui.id().with("export_format"), Sense::click());
        let label = format!("Save {}…", self.output_format.label());
        save.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, valid, &label));
        format.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Choose export format")
        });
        let background = if valid {
            Color32::from_rgb(44, 91, 158)
        } else if ui.visuals().dark_mode {
            Color32::from_rgb(39, 57, 82)
        } else {
            Color32::from_rgb(193, 208, 229)
        };
        ui.painter().rect_filled(rect, 4, background);
        for (response, bounds, corners) in [
            (
                &save,
                save_rect,
                egui::CornerRadius {
                    nw: 4,
                    sw: 4,
                    ne: 0,
                    se: 0,
                },
            ),
            (
                &format,
                format_rect,
                egui::CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 4,
                    se: 4,
                },
            ),
        ] {
            if response.hovered() && (valid || response.id == format.id) {
                ui.painter()
                    .rect_filled(bounds, corners, Color32::from_white_alpha(20));
            }
            if response.has_focus() {
                ui.painter().rect_stroke(
                    bounds.shrink(2.0),
                    2,
                    ui.visuals().selection.stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        let text_color = if valid {
            Color32::WHITE
        } else {
            ui.visuals().weak_text_color()
        };
        ui.painter().text(
            save_rect.center(),
            Align2::CENTER_CENTER,
            label,
            egui::TextStyle::Button.resolve(ui.style()),
            text_color,
        );
        ui.painter().line_segment(
            [
                Pos2::new(split, rect.top() + 8.0),
                Pos2::new(split, rect.bottom() - 8.0),
            ],
            egui::Stroke::new(1.0_f32, Color32::from_white_alpha(45)),
        );
        let center = format_rect.center();
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                center + Vec2::new(-4.0, -2.0),
                center + Vec2::new(4.0, -2.0),
                center + Vec2::new(0.0, 2.0),
            ],
            if valid {
                Color32::WHITE
            } else {
                ui.visuals().text_color()
            },
            egui::Stroke::NONE,
        ));
        if valid && save.clicked() {
            self.save();
        }
        egui::Popup::menu(&format).width(144.0).show(|ui| {
            for output in Format::ALL {
                if ui
                    .selectable_value(&mut self.output_format, output, output.label())
                    .clicked()
                {
                    ui.close();
                }
            }
        });
        format.on_hover_text("Choose export format. Also used for Copy to clipboard.");
    }

    fn clipboard_actions_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending_image.is_none(),
                    egui::Button::new("Paste from clipboard")
                        .min_size(Vec2::new(0.0, CONTROL_HEIGHT)),
                )
                .on_hover_text("Paste an image, file or palette text (Ctrl+V)")
                .clicked()
            {
                self.paste(None);
            }
            let valid = self.valid_export();
            if ui
                .add_enabled(
                    valid,
                    egui::Button::new("Copy to clipboard").min_size(Vec2::new(0.0, CONTROL_HEIGHT)),
                )
                .on_hover_text(format!(
                    "Copy {} {}",
                    self.output_format.label(),
                    if self.output_format == Format::Png {
                        "image data"
                    } else {
                        "palette text"
                    }
                ))
                .clicked()
            {
                self.copy_to_clipboard();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.palette.is_some() || self.pending_image.is_some(),
                        egui::Button::new("Clear").min_size(Vec2::new(72.0, CONTROL_HEIGHT)),
                    )
                    .clicked()
                {
                    self.clear();
                }
            });
        });
    }

    fn main_ui(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().interact_size.y = CONTROL_HEIGHT;
        ui.spacing_mut().button_padding = Vec2::new(12.0, 6.0);
        ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);
        let button_height = CONTROL_HEIGHT;
        let controls_height = button_height * 3.0 + ui.spacing().item_spacing.y * 2.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(144.0, controls_height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.add_enabled_ui(self.pending_image.is_none(), |ui| {
                    if ui.add_sized([144.0, button_height], egui::Button::new("Open palette…")).clicked() {
                        self.open_library();
                    }
                    if ui.add_sized([144.0, button_height], egui::Button::new("Open image…")).clicked() {
                        self.browse_image();
                    }
                });
                self.save_control(ui, button_height);
            });
            ui.add_space(12.0);
            let (separator, _) = ui.allocate_exact_size(Vec2::new(1.0, controls_height), Sense::hover());
            ui.painter().line_segment([separator.center_top(), separator.center_bottom()], ui.visuals().widgets.noninteractive.bg_stroke);
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    self.columns_ui(ui, button_height);
                });
                ui.horizontal(|ui| {
                    if self.image_mode {
                        ui.label("Max colors");
                        if ui.add_sized([64.0, button_height], egui::DragValue::new(&mut self.maximum_colors).range(1..=image_palette::MAX_COLORS).speed(1.0)).changed() {
                            self.rebuild_image_palette();
                        }
                    } else if self.color_order == ColorOrder::ColorWheel {
                        ui.set_min_height(button_height);
                        ui.label("1 px per color");
                    } else {
                        ui.label("Swatch size");
                        ui.add_sized([64.0, button_height], egui::DragValue::new(&mut self.size).range(1..=256).speed(0.2).suffix(" px"));
                    }

                });
                ui.horizontal(|ui| {
                    ui.label("Sort");
                    let previous = (self.color_order, self.reverse_order);
                    ui.add_enabled_ui(self.palette.is_some(), |ui| {
                        egui::ComboBox::from_id_salt("color_order").width(150.0).selected_text(self.color_order.label()).show_ui(ui, |ui| {
                            for order in [ColorOrder::Original, ColorOrder::ColorCode, ColorOrder::ColorGroups, ColorOrder::ColorWheel] {
                                ui.selectable_value(&mut self.color_order, order, order.label());
                            }
                        }).response.on_hover_text("Color wheel: pale colors near the center, hue arranged around the rectangular grid");
                        control_switch(ui, &mut self.reverse_order, "Reverse").on_hover_text("Reverse the selected order without changing any RGB values");
                    });
                    if previous != (self.color_order, self.reverse_order) { self.apply_color_order(); }
                });
            });
        });
        ui.add_space(8.0);
        if self.image_mode {
            ui.label(
                RichText::new(
                    "Up to 2048 colors. Fully transparent pixels are skipped; GPL stores RGB only.",
                )
                .small()
                .color(ui.visuals().weak_text_color()),
            );
        }
        ui.add_space(6.0);
        if let Some(palette) = &self.palette {
            let rows = palette.colors.len().div_ceil(self.columns);
            ui.label(
                RichText::new(if let Some(image) = &self.image_colors {
                    format!(
                        "{}  ·  {} total colors / {} palette colors  ·  {} × {} px",
                        palette.name,
                        image.total_colors,
                        palette.colors.len(),
                        image.width,
                        image.height
                    )
                } else {
                    format!(
                        "{}  ·  {} colors  ·  {} × {} px",
                        palette.name,
                        palette.colors.len(),
                        self.columns * self.size,
                        rows * self.size
                    )
                })
                .color(ui.visuals().weak_text_color()),
            );
            if self.output_format.has_layout() {
                if let Err(error) = palette.dimensions(self.columns, self.export_size()) {
                    ui.colored_label(Color32::from_rgb(255, 160, 150), error);
                }
            }
        } else {
            ui.label(RichText::new("No file selected").color(ui.visuals().weak_text_color()));
        }
        ui.add_space(8.0);
        let canvas_size = Vec2::new(
            ui.available_width(),
            (ui.available_height() - button_height - ui.spacing().item_spacing.y).max(0.0),
        );
        let (rect, response) = ui.allocate_exact_size(canvas_size, Sense::click());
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
                if self.pending_image.is_some() {
                    "Reading image colors…"
                } else {
                    "Drop a palette or image here"
                },
                FontId::proportional(21.0),
                ui.visuals().text_color(),
            );
            ui.painter().text(
                rect.center() + Vec2::new(0.0, 20.0),
                Align2::CENTER_CENTER,
                "GPL, HEX, CSV, JSON, SVG or image · Ctrl+V to paste",
                FontId::proportional(14.0),
                ui.visuals().weak_text_color(),
            );
            if response.clicked() && self.pending_image.is_none() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Open palette or image")
                    .add_filter(
                        "Palettes and images",
                        &[
                            "gpl", "hex", "csv", "json", "svg", "png", "jpg", "jpeg", "bmp", "webp",
                        ],
                    )
                    .pick_file()
                {
                    self.load(path);
                }
            }
        }
        self.clipboard_actions_ui(ui);
    }
}

impl eframe::App for PaletteApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let editing = ctx
            .memory(|memory| memory.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
        if self.preferences.open || editing || !input.focused {
            self.paste_shortcut.reset();
            return;
        }
        let text = input.events.iter().find_map(|event| {
            if let egui::Event::Paste(text) = event {
                Some(text.clone())
            } else {
                None
            }
        });
        let released_v = input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: egui::Key::V,
                    pressed: false,
                    ..
                }
            )
        });
        let time = input.time.unwrap_or_else(|| ctx.input(|state| state.time));
        if self
            .paste_shortcut
            .request(input.modifiers.command, released_v, text.is_some(), time)
        {
            self.paste(text.as_deref());
            input
                .events
                .retain(|event| !matches!(event, egui::Event::Paste(_)));
        }
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll_image(ctx);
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
                        #[cfg(gpc_dev_build)]
                        self.preferences.debug_menu(ui);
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
                "Drop to open palette or image",
                FontId::proportional(26.0),
                Color32::WHITE,
            );
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.clipboard.close();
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
