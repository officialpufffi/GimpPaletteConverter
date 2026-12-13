use eframe::egui::{self, Align2, Color32, Sense, Vec2};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const REPOSITORY: &str = "https://github.com/officialpufffi/GimpPaletteConverter";
const RELEASE_API: &str =
    "https://api.github.com/repos/officialpufffi/GimpPaletteConverter/releases/latest";
const DAY: u64 = 86_400;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    dark: bool,
    automatic_checks: bool,
    automatic_updates: bool,
    last_update_error: Option<String>,
    reminder_days: u16,
    skipped_version: Option<String>,
    deferred_version: Option<String>,
    remind_after: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: true,
            automatic_checks: true,
            automatic_updates: false,
            last_update_error: None,
            reminder_days: 3,
            skipped_version: None,
            deferred_version: None,
            remind_after: 0,
        }
    }
}

impl Settings {
    fn normalize(&mut self) {
        self.reminder_days = self.reminder_days.clamp(1, 30);
        self.remind_after = self.remind_after.min(now().saturating_add(30 * DAY));
        if self.automatic_updates {
            self.automatic_checks = true;
        }
    }

    fn reconcile(&mut self, before: &Self) {
        if self.automatic_updates && !before.automatic_updates {
            self.automatic_checks = true;
        } else if !self.automatic_checks {
            self.automatic_updates = false;
        }
        self.reminder_days = self.reminder_days.clamp(1, 30);
    }
    fn read(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(json) => {
                let mut settings: Self = serde_json::from_str(&json)
                    .map_err(|error| format!("Could not read settings: {error}"))?;
                settings.normalize();
                Ok(settings)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("Could not read settings: {error}")),
        }
    }

    fn write(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
        fs::write(path, json).map_err(|error| format!("Could not save settings: {error}"))
    }

    fn should_offer(&self, version: &str, now: u64) -> bool {
        self.skipped_version.as_deref() != Some(version)
            && (self.deferred_version.as_deref() != Some(version) || now >= self.remind_after)
    }

    fn remind_later(&mut self, version: &str, now: u64) {
        self.deferred_version = Some(version.into());
        self.remind_after = now.saturating_add(u64::from(self.reminder_days.clamp(1, 30)) * DAY);
    }

    fn skip(&mut self, version: &str) {
        self.skipped_version = Some(version.into());
        self.deferred_version = None;
        self.remind_after = 0;
    }
}

fn settings_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let root = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(target_os = "windows"))]
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    root.map(|root| root.join("GimpPaletteConverter/settings.json"))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Debug)]
struct Release {
    version: String,
    tag: String,
    url: String,
    assets: Vec<crate::updater::Asset>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<crate::updater::Asset>,
}

fn newer_release(release: ApiRelease, current: &str) -> Result<Option<Release>, String> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let version = Version::parse(
        release
            .tag_name
            .strip_prefix('v')
            .unwrap_or(&release.tag_name),
    )
    .map_err(|_| "The latest release has an invalid version tag.".to_owned())?;
    let current = Version::parse(current).map_err(|error| error.to_string())?;
    if !version.pre.is_empty() || version <= current {
        return Ok(None);
    }
    if release.html_url != format!("{REPOSITORY}/releases/tag/{}", release.tag_name) {
        return Err("The release did not contain a valid repository link.".into());
    }
    Ok(Some(Release {
        version: version.to_string(),
        tag: release.tag_name,
        url: release.html_url,
        assets: release.assets,
    }))
}

fn check_release() -> Result<Option<Release>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let mut response = match agent.get(RELEASE_API)
        .header("User-Agent", concat!("GimpPaletteConverter/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .call() {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(404)) => return Err("No public release was found. The repository may be private or have no published release.".into()),
        Err(ureq::Error::StatusCode(403 | 429)) => return Err("GitHub's request limit was reached. Please try again later.".into()),
        Err(error) => return Err(format!("Could not check for updates: {error}")),
    };
    let release = response
        .body_mut()
        .read_json::<ApiRelease>()
        .map_err(|error| format!("Could not read GitHub's response: {error}"))?;
    newer_release(release, env!("CARGO_PKG_VERSION"))
}

pub struct Preferences {
    settings: Settings,
    path: Option<PathBuf>,
    pub open: bool,
    save_error: Option<String>,
    status: String,
    receiver: Option<Receiver<Result<Option<Release>, String>>>,
    manual_check: bool,
    next_check: Instant,
    offer: Option<Release>,
    download_receiver: Option<Receiver<Result<crate::updater::PreparedUpdate, String>>>,
    download_progress: Arc<crate::updater::Progress>,
    download_release: Option<Release>,
    download_automatic: bool,
    download_error: Option<String>,
    pending: Option<crate::updater::PreparedUpdate>,
    pending_automatic: bool,
    restart_requested: bool,
}

impl Preferences {
    pub fn new(ctx: &egui::Context) -> Self {
        let path = settings_path();
        let loaded = path
            .as_deref()
            .map(Settings::read)
            .unwrap_or_else(|| Err("The settings directory is unavailable.".into()));
        let (settings, save_error) = match loaded {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error)),
        };
        apply_theme(ctx, settings.dark);
        let previous_error = settings.last_update_error.clone();
        let has_error = previous_error.is_some();
        Self {
            settings,
            path,
            open: has_error,
            save_error,
            status: previous_error.unwrap_or_else(|| "Not checked yet.".into()),
            receiver: None,
            manual_check: false,
            next_check: if has_error {
                Instant::now() + Duration::from_secs(DAY)
            } else {
                Instant::now()
            },
            offer: None,
            download_receiver: None,
            download_progress: Arc::new(crate::updater::Progress::default()),
            download_release: None,
            download_automatic: false,
            download_error: None,
            pending: None,
            pending_automatic: false,
            restart_requested: false,
        }
    }

    fn save(&mut self) {
        self.save_error = match &self.path {
            Some(path) => self.settings.write(path).err(),
            None => Some("The settings directory is unavailable.".into()),
        };
        if self.save_error.is_some() {
            self.open = true;
        }
    }

    fn start_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.receiver.is_some() || self.download_receiver.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.manual_check = manual;
        self.next_check = Instant::now() + Duration::from_secs(DAY);
        self.status = "Checking GitHub…".into();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(check_release());
            ctx.request_repaint();
        });
    }

    fn start_download(&mut self, ctx: &egui::Context, release: Release, automatic: bool) {
        if self.download_receiver.is_some() {
            return;
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.version == release.version)
        {
            self.status = format!(
                "Version {} is ready to install when the app closes.",
                release.version
            );
            self.offer = None;
            return;
        }
        self.download_error = None;
        self.settings.last_update_error = None;
        self.save();
        self.status = format!("Downloading and verifying version {}…", release.version);
        self.download_progress = Arc::new(crate::updater::Progress::default());
        self.download_automatic = automatic;
        self.download_release = Some(release.clone());
        self.offer = None;
        let progress = self.download_progress.clone();
        let (sender, receiver) = mpsc::channel();
        self.download_receiver = Some(receiver);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result =
                crate::updater::prepare(&release.version, &release.tag, &release.assets, &progress);
            let _ = sender.send(result);
            ctx.request_repaint();
        });
    }

    pub fn activity(&self) -> Option<&str> {
        if self.download_receiver.is_some() || self.pending.is_some() {
            Some(&self.status)
        } else {
            None
        }
    }

    pub fn install_pending(&mut self) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let executable = std::env::current_exe();
        match pending.install() {
            Ok(()) => {
                self.settings.last_update_error = None;
                self.save();
                if self.restart_requested {
                    let result = executable.and_then(|path| {
                        std::process::Command::new(path)
                            .args(std::env::args_os().skip(1))
                            .spawn()
                    });
                    if let Err(error) = result {
                        self.settings.last_update_error = Some(format!(
                            "The update was installed, but restarting failed: {error}"
                        ));
                        self.save();
                    }
                }
            }
            Err(error) => {
                self.settings.last_update_error = Some(error);
                self.settings.automatic_updates = false;
                self.save();
            }
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        let downloaded = self
            .download_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        if let Some(Ok(result)) = downloaded {
            self.download_receiver = None;
            let release = self.download_release.take();
            match result {
                Ok(update) if !self.download_automatic || self.settings.automatic_updates => {
                    self.status = format!(
                        "Version {} is ready. It will install when the app closes.",
                        update.version
                    );
                    self.pending = Some(update);
                    self.pending_automatic = self.download_automatic;
                }
                Ok(_) => self.status = "The automatic update was cancelled.".into(),
                Err(error) => {
                    self.status = error.clone();
                    self.download_error = Some(error);
                    self.offer = release;
                }
            }
        } else if let Some(Err(mpsc::TryRecvError::Disconnected)) = downloaded {
            self.download_receiver = None;
            self.status = "The update download ended unexpectedly. Please try again.".into();
            self.download_error = Some(self.status.clone());
            self.offer = self.download_release.take();
        }
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        if let Some(Ok(result)) = received {
            self.receiver = None;
            match result {
                Ok(Some(release)) => {
                    self.status = format!("Version {} is available.", release.version);
                    self.download_error = None;
                    if self.manual_check {
                        self.offer = Some(release);
                    } else if self.settings.automatic_checks
                        && self.settings.should_offer(&release.version, now())
                    {
                        if self.settings.automatic_updates
                            && !env!("GPC_DISPLAY_VERSION").contains("-dev.")
                        {
                            self.start_download(ctx, release, true);
                        } else {
                            self.offer = Some(release);
                        }
                    }
                }
                Ok(None) => self.status = "You are up to date.".into(),
                Err(error) => self.status = error,
            }
        } else if let Some(Err(mpsc::TryRecvError::Disconnected)) = received {
            self.receiver = None;
            self.status = "The update check ended unexpectedly. Please try again.".into();
        }
        if self.settings.automatic_checks
            && self.pending.is_none()
            && self.offer.is_none()
            && self.download_receiver.is_none()
            && Instant::now() >= self.next_check
        {
            self.start_check(ctx, false);
        }
        if self.download_receiver.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.settings.automatic_checks || self.receiver.is_some() {
            ctx.request_repaint_after(Duration::from_secs(60));
        }
    }

    pub fn settings_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let before = self.settings.clone();
        let width = ui.available_width().min(440.0);
        let height = ui.available_height();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
            ui.allocate_ui_with_layout(
                Vec2::new(width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(width);
                    ui.set_max_width(width);
                    ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);
                    ui.spacing_mut().button_padding = Vec2::new(10.0, 6.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Settings").size(24.0).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Back to palette").clicked() {
                                self.open = false;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    let mut scroll = egui::style::ScrollStyle::solid();
                    scroll.bar_width = 6.0;
                    scroll.bar_inner_margin = 12.0;
                    scroll.bar_outer_margin = 2.0;
                    ui.spacing_mut().scroll = scroll;
                    egui::ScrollArea::vertical()
                        .id_salt("settings_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Appearance").size(16.0).strong());
                            toggle(ui, &mut self.settings.dark, "Dark mode");
                            ui.add_space(2.0);
                            ui.separator();
                            ui.add_space(2.0);
                            ui.label(egui::RichText::new("Updates").size(16.0).strong());
                            toggle(
                                ui,
                                &mut self.settings.automatic_checks,
                                "Check automatically",
                            );
                            ui.label(
                                egui::RichText::new("At startup and once a day.")
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                            toggle(ui, &mut self.settings.automatic_updates, "Automatic updates");
                            ui.label(
                                egui::RichText::new("Download stable updates and install when the app closes.")
                                    .small().color(ui.visuals().weak_text_color()),
                            );
                            if env!("GPC_DISPLAY_VERSION").contains("-dev.") {
                                ui.weak("Development builds require Update now; automatic installation is paused.");
                            }
                            ui.horizontal(|ui| {
                                ui.label("Remind me later");
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::DragValue::new(&mut self.settings.reminder_days)
                                                .range(1..=30)
                                                .suffix(" days"),
                                        );
                                    },
                                );
                            });
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(
                                        self.receiver.is_none() && self.download_receiver.is_none(),
                                        egui::Button::new("Check for updates"),
                                    )
                                    .clicked()
                                {
                                    self.start_check(ctx, true);
                                }
                                if self.receiver.is_some() {
                                    ui.spinner();
                                }
                            });
                            ui.label(&self.status);
                            if self.download_receiver.is_some() {
                                ui.add(egui::ProgressBar::new(self.download_progress.fraction()).show_percentage());
                            }
                            if self.pending.is_some() {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("Restart and update").clicked() {
                                        self.restart_requested = true;
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                    if ui.button("Cancel scheduled update").clicked() {
                                        if let Some(update) = self.pending.take() {
                                            self.settings.remind_later(&update.version, now());
                                        }
                                        self.pending_automatic = false;
                                        self.status = "The scheduled update was cancelled.".into();
                                    }
                                });
                            }
                            if let Some(error) = &self.settings.last_update_error {
                                ui.colored_label(Color32::from_rgb(220, 90, 75), error);
                                if ui.small_button("Dismiss previous update error").clicked() {
                                    self.settings.last_update_error = None;
                                    self.status = "Previous update error dismissed.".into();
                                }
                            }
                            if let Some(version) = &self.settings.skipped_version {
                                ui.weak(format!("Skipped version: {version}"));
                            }
                            if (self.settings.skipped_version.is_some()
                                || self.settings.deferred_version.is_some())
                                && ui
                                    .small_button("Reset skipped versions and reminders")
                                    .clicked()
                            {
                                self.settings.skipped_version = None;
                                self.settings.deferred_version = None;
                                self.settings.remind_after = 0;
                            }
                            if let Some(error) = &self.save_error {
                                ui.colored_label(Color32::from_rgb(220, 90, 75), error);
                                if ui.button("Retry saving").clicked() {
                                    self.save();
                                }
                            }
                        });
                },
            );
        });
        if self.settings != before {
            self.settings.reconcile(&before);
            if self.settings.dark != before.dark {
                apply_theme(ctx, self.settings.dark);
            }
            if self.settings.automatic_checks && !before.automatic_checks {
                self.next_check = Instant::now();
            }
            if !self.settings.automatic_updates && self.pending_automatic {
                self.pending = None;
                self.pending_automatic = false;
                self.status = "The scheduled automatic update was cancelled.".into();
            }
            self.save();
        }
    }

    pub fn show_notification(&mut self, ctx: &egui::Context) {
        if let Some(release) = self.offer.clone() {
            let mut open = true;
            let mut action = None;
            let before_days = self.settings.reminder_days;
            egui::Window::new("Update available")
                .id(egui::Id::new("update"))
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(440.0).collapsible(false).resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.heading(format!("GimpPaletteConverter {}", release.version));
                    ui.label("A newer version is available on GitHub.");
                    ui.weak("Update now downloads and verifies the update. It installs when the app closes, or after Restart and update.");
                    if let Some(error) = &self.download_error {
                        ui.colored_label(Color32::from_rgb(220, 90, 75), error);
                        ui.hyperlink_to("Open GitHub downloads", &release.url);
                    }
                    ui.horizontal(|ui| {
                        ui.label("Remind me again in");
                        ui.add(egui::DragValue::new(&mut self.settings.reminder_days).range(1..=30).suffix(" days"));
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Update now").clicked() { action = Some(0); }
                        if ui.button("Skip this version").clicked() { action = Some(1); }
                        if ui.button("Remind me later").clicked() { action = Some(2); }
                    });
                });
            if action == Some(0) {
                self.start_download(ctx, release, false);
            } else if action.is_some() || !open {
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|update| update.version == release.version)
                {
                    self.pending = None;
                    self.pending_automatic = false;
                }
                if action == Some(1) {
                    self.settings.skip(&release.version);
                    self.status = format!("Version {} was skipped.", release.version);
                } else {
                    self.settings.remind_later(&release.version, now());
                    self.status = "The update reminder was scheduled.".into();
                }
                self.offer = None;
                self.save();
            } else if self.settings.reminder_days != before_days {
                self.settings.reminder_days = self.settings.reminder_days.clamp(1, 30);
                self.save();
            }
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    if dark {
        visuals.panel_fill = Color32::from_rgb(23, 28, 38);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(40, 49, 65);
        visuals.selection.bg_fill = Color32::from_rgb(46, 80, 125);
    }
    ctx.set_visuals(visuals);
}

pub fn gear(ui: &mut egui::Ui, open: bool) -> egui::Response {
    let response = ui.add(
        egui::Button::new("")
            .min_size(Vec2::new(38.0, 34.0))
            .selected(open),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Settings")
    });
    let center = response.rect.center();
    let points = (0..64)
        .map(|index| {
            let radius = if matches!(index % 8, 2..=5) {
                10.0
            } else {
                8.0
            };
            let angle = index as f32 * std::f32::consts::TAU / 64.0;
            center + Vec2::angled(angle) * radius
        })
        .collect();
    let stroke = egui::Stroke::new(1.5_f32, ui.visuals().text_color());
    ui.painter().add(egui::Shape::closed_line(points, stroke));
    ui.painter().circle_stroke(center, 3.2, stroke);
    response.on_hover_text("Settings")
}

fn toggle(ui: &mut egui::Ui, value: &mut bool, label: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, mut response) =
                ui.allocate_exact_size(Vec2::new(38.0, 22.0), Sense::click());
            if response.clicked() {
                *value = !*value;
                response.mark_changed();
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Checkbox,
                    ui.is_enabled(),
                    *value,
                    label,
                )
            });
            let fill = if *value {
                Color32::from_rgb(55, 121, 205)
            } else {
                ui.visuals().widgets.inactive.bg_fill
            };
            ui.painter().rect_filled(rect, 11, fill);
            let x = if *value {
                rect.right() - 11.0
            } else {
                rect.left() + 11.0
            };
            ui.painter()
                .circle_filled(egui::pos2(x, rect.center().y), 8.0, Color32::WHITE);
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    12,
                    ui.visuals().selection.stroke,
                    egui::StrokeKind::Outside,
                );
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_updates_enable_checks_and_disabling_checks_disables_updates() {
        let mut settings = Settings::default();
        settings.automatic_checks = false;
        let before = settings.clone();
        settings.automatic_updates = true;
        settings.reconcile(&before);
        assert!(settings.automatic_checks && settings.automatic_updates);
        let before = settings.clone();
        settings.automatic_checks = false;
        settings.reconcile(&before);
        assert!(!settings.automatic_checks && !settings.automatic_updates);
    }

    #[test]
    fn old_settings_are_migrated_to_the_thirty_day_limit() {
        let mut settings: Settings = serde_json::from_str(r#"{"reminder_days":365,"automatic_checks":false,"automatic_updates":true,"remind_after":18446744073709551615}"#).unwrap();
        let before = now();
        settings.normalize();
        assert_eq!(settings.reminder_days, 30);
        assert!(settings.automatic_checks);
        assert!(settings.remind_after <= before + 30 * DAY + 1);
    }

    #[test]
    fn reminders_and_skips_apply_only_to_the_chosen_version() {
        let mut settings = Settings::default();
        settings.remind_later("0.2.0", 100);
        assert!(!settings.should_offer("0.2.0", 100 + 3 * DAY - 1));
        assert!(settings.should_offer("0.2.0", 100 + 3 * DAY));
        assert!(settings.should_offer("0.3.0", 101));
        settings.reminder_days = 30;
        settings.remind_later("0.2.0", 100);
        assert!(!settings.should_offer("0.2.0", 100 + 29 * DAY));
        assert!(settings.should_offer("0.2.0", 100 + 30 * DAY));
        settings.skip("0.2.0");
        assert!(!settings.should_offer("0.2.0", u64::MAX));
        assert!(settings.should_offer("0.2.1", 100));
    }

    #[test]
    fn settings_persist_and_invalid_values_are_bounded() {
        let root = std::env::temp_dir().join(format!("gpc-settings-test-{}", std::process::id()));
        let path = root.join("settings.json");
        let mut settings = Settings::default();
        settings.dark = false;
        settings.automatic_checks = false;
        settings.reminder_days = 30;
        settings.skip("0.2.0");
        settings.write(&path).unwrap();
        assert_eq!(Settings::read(&path).unwrap(), settings);
        fs::write(&path, r#"{"reminder_days":0}"#).unwrap();
        assert_eq!(Settings::read(&path).unwrap().reminder_days, 1);
        fs::write(&path, r#"{"reminder_days":900}"#).unwrap();
        assert_eq!(Settings::read(&path).unwrap().reminder_days, 30);
        fs::write(&path, "invalid JSON").unwrap();
        assert!(Settings::read(&path).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn compares_release_versions_numerically_and_rejects_untrusted_links() {
        let release = |tag: &str| ApiRelease {
            tag_name: tag.into(),
            html_url: format!("{REPOSITORY}/releases/tag/{tag}"),
            draft: false,
            prerelease: false,
            assets: Vec::new(),
        };
        assert!(
            newer_release(release("v0.1.10"), "0.1.9")
                .unwrap()
                .is_some()
        );
        assert!(newer_release(release("v0.1.0"), "0.1.1").unwrap().is_none());
        assert!(newer_release(release("v0.1.1"), "0.1.1").unwrap().is_none());
        assert!(
            newer_release(release("v0.2.0-dev.1"), "0.1.1")
                .unwrap()
                .is_none()
        );
        assert!(newer_release(release("invalid"), "0.1.1").is_err());
        let mut bad = release("v0.2.0");
        bad.html_url = "https://example.com".into();
        assert!(newer_release(bad, "0.1.1").is_err());
    }
}
