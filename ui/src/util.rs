use std::{
    env::current_exe,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use backend::{config::AppConfig, ffmpeg::VideoInfo, font::FontFile, osd::OsdFile, srt::SrtFile};
use egui::{FontFamily, FontId, Frame, Margin, RichText, TextStyle, Ui};
use github_release_check::{GitHubReleaseItem, LookupError};
use semver::Version;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{filter, prelude::__tracing_subscriber_SubscriberExt, util::SubscriberInitExt, Layer};

use super::WalksnailOsdTool;
use crate::util::build_info::Build;

impl WalksnailOsdTool {
    pub fn all_files_loaded(&self) -> bool {
        self.video_loaded() && self.osd_loaded() && self.srt_loaded() && self.font_loaded()
    }

    pub fn video_loaded(&self) -> bool {
        self.video_file.is_some() && self.video_info.is_some()
    }

    pub fn osd_loaded(&self) -> bool {
        self.osd_file.is_some()
    }

    pub fn srt_loaded(&self) -> bool {
        self.srt_file.is_some()
    }

    pub fn font_loaded(&self) -> bool {
        self.font_file.is_some()
    }

    pub fn import_video_file(&mut self, file_handles: &[PathBuf]) {
        if let Some(video_file) = filter_file_with_extention(file_handles, "mp4") {
            self.video_file = Some(video_file.clone());
            self.video_info = VideoInfo::get(video_file, &self.dependencies.ffprobe_path).ok();

            // Try to load the matching OSD and SRT files
            self.import_osd_file(&[matching_file_with_extension(video_file, "osd")]);
            self.import_srt_file(&[matching_file_with_extension(video_file, "srt")]);
        }
    }

    pub fn import_osd_file(&mut self, file_handles: &[PathBuf]) {
        if let Some(osd_file_path) = filter_file_with_extention(file_handles, "osd") {
            self.osd_file = OsdFile::open(osd_file_path.clone()).ok();
            self.osd_preview.preview_frame = 1;
            self.apply_font();
        }
    }

    pub fn import_srt_file(&mut self, file_handles: &[PathBuf]) {
        if let Some(str_file_path) = filter_file_with_extention(file_handles, "srt") {
            self.srt_file = SrtFile::open(str_file_path.clone()).ok();
            self.srt_options.show_distance &= self.srt_file.as_ref().map(|s| s.has_distance).unwrap_or(true);
            self.config_changed = Some(Instant::now());
        }
    }

    pub fn import_font_file(&mut self, file_handles: &[PathBuf]) {
        if let Some(font_file_path) = filter_file_with_extention(file_handles, "png") {
            // A file that is not a font changes nothing
            if FontFile::open(font_file_path.clone()).is_err() {
                return;
            }
            let firmware = self.osd_file.as_ref().map(|osd| &osd.fc_firmware);
            self.user_fonts.choose(font_file_path.clone(), firmware);
            self.apply_font();
            self.config_changed = Some(Instant::now());
        }
    }
}

pub fn filter_file_with_extention<'a>(files: &'a [PathBuf], extention: &'a str) -> Option<&'a PathBuf> {
    files.iter().find_map(|f| {
        f.extension().and_then(|e| {
            if e.to_string_lossy() == extention {
                Some(f)
            } else {
                None
            }
        })
    })
}

#[tracing::instrument(ret, level = "info")]
pub fn matching_file_with_extension(path: &PathBuf, extention: &str) -> PathBuf {
    let file_name = path.file_stem().unwrap();
    let parent = path.parent().unwrap();
    parent.join(file_name).with_extension(extention)
}

/// A rounded box with a small heading.
pub fn card<R>(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::group(ui.style())
        .rounding(8.0)
        .inner_margin(10.0)
        .fill(ui.visuals().faint_bg_color)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title.to_uppercase())
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(4.0);
            add_contents(ui)
        })
        .inner
}

/// A card whose content can be folded away. Closed when the app starts.
pub fn section<R>(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    Frame::group(ui.style())
        .rounding(8.0)
        .inner_margin(10.0)
        .fill(ui.visuals().faint_bg_color)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(RichText::new(title.to_uppercase()).size(13.0))
                .default_open(false)
                .show_unindented(ui, add_contents)
                .body_returned
        })
        .inner
}

pub fn format_minutes_seconds(duration: &Duration) -> String {
    let minutes = duration.as_secs() / 60;
    let seconds = duration.as_secs() % 60;
    format!("{}:{:0>2}", minutes, seconds)
}

pub fn get_output_video_path(input_video_path: &Path) -> PathBuf {
    let input_video_file_name = input_video_path.file_stem().unwrap().to_string_lossy();
    let output_video_file_name = format!("{}_with_osd.mp4", input_video_file_name);
    let mut output_video_path = input_video_path.parent().unwrap().to_path_buf();
    output_video_path.push(output_video_file_name);
    output_video_path
}

pub fn set_style(ctx: &egui::Context) {
    use egui::{
        FontFamily::{Monospace, Proportional},
        Style,
    };
    let mut style = Style::clone(&ctx.style());
    style.text_styles = [
        (TextStyle::Small, FontId::new(9.0, Proportional)),
        (TextStyle::Body, FontId::new(15.0, Proportional)),
        (TextStyle::Button, FontId::new(15.0, Proportional)),
        (TextStyle::Heading, FontId::new(17.0, Proportional)),
        (TextStyle::Monospace, FontId::new(14.0, Monospace)),
        (TextStyle::Name("Tooltip".into()), FontId::new(14.0, Proportional)),
    ]
    .into();
    style.spacing.window_margin = Margin {
        left: 20.0,
        right: 20.0,
        top: 6.0,
        bottom: 20.0,
    };
    ctx.set_style(style);
}

pub fn tooltip_text(text: &str) -> RichText {
    RichText::new(text).font(FontId::new(14.0, FontFamily::Proportional))
}

pub fn set_custom_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "inter-regular".to_owned(),
        egui::FontData::from_static(include_bytes!("../../resources/fonts/Inter-Regular.ttf")),
    );

    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "inter-regular".to_owned());

    ctx.set_fonts(fonts);
}

fn path_text(path: &Option<PathBuf>) -> String {
    path.as_ref()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[allow(clippy::from_over_into)]
impl Into<AppConfig> for &mut WalksnailOsdTool {
    fn into(self) -> AppConfig {
        AppConfig {
            osd_options: self.osd_options.clone(),
            srt_options: self.srt_options.clone(),
            render_options: self.render_settings.clone(),
            app_update: backend::util::AppUpdate {
                check_on_startup: self.app_update.check_on_startup,
            },
            font_path: path_text(&self.user_fonts.other),
            inav_font_path: path_text(&self.user_fonts.inav),
            ardupilot_font_path: path_text(&self.user_fonts.ardupilot),
        }
    }
}

pub fn init_tracing() -> Option<WorkerGuard> {
    directories::ProjectDirs::from("rs", "", "walksnail-osd-tool").map(|dir| {
        let log_dir = dir.data_dir();

        std::fs::remove_file(log_dir.join("walksnail-osd-tool.log")).ok();

        let file_appender = tracing_appender::rolling::never(log_dir, "walksnail-osd-tool.log");
        let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

        let stdout_log = tracing_subscriber::fmt::layer()
            .pretty()
            .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE)
            .with_filter(filter::LevelFilter::INFO);
        let file_log = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .compact()
            .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE)
            .with_writer(non_blocking)
            .with_filter(filter::LevelFilter::INFO);
        tracing_subscriber::registry().with(stdout_log).with(file_log).init();

        guard
    })
}

pub fn get_dependency_path(dependency: &str) -> PathBuf {
    let cur_exe = current_exe().unwrap();
    let exe_dir = cur_exe.parent().unwrap();

    if cfg!(all(target_os = "macos", feature = "macos-app-bundle")) {
        // Folder structure:
        // |
        // +-- MacOS
        //     +-- walksnail-osd-tool
        //     +-- ffmpeg
        //     +-- ffprobe
        exe_dir.join(dependency)
    } else if cfg!(all(target_os = "windows", feature = "windows-installer")) {
        // Folder structure:
        // |
        // +-- bin
        // |   +-- walksnail-osd-tool.exe
        // +-- ffmpeg
        //     +-- ffmpeg.exe
        //     +-- ffprobe.exe
        exe_dir.parent().unwrap().join("ffmpeg").join(dependency)
    } else {
        dependency.into()
    }
}

pub mod build_info {
    use std::fmt::Display;

    use semver::Version;

    pub enum Build {
        Release {
            version: Version,
            #[allow(unused)] // For some reason this field gets flagged as unused
            commit: String,
        },
        Dev {
            commit: String,
        },
        Unknown,
    }

    impl Display for Build {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Build::Release { version, .. } => write!(f, "{version}"),
                Build::Dev { commit } => write!(f, "dev ({commit})"),
                Build::Unknown => write!(f, "Unknown"),
            }
        }
    }

    pub fn get_version() -> Build {
        let version: Option<Version> = option_env!("GIT_VERSION").and_then(parse_tag);
        let short_hash: Option<&'static str> = option_env!("GIT_COMMIT_HASH");

        match (version, short_hash.map(|s| s.to_string())) {
            (Some(version), Some(commit)) => Build::Release { version, commit },
            (None, Some(commit)) => Build::Dev { commit },
            _ => Build::Unknown,
        }
    }

    /// The version in a release tag such as "v0.4.0".
    pub(super) fn parse_tag(tag: &str) -> Option<Version> {
        Version::parse(tag.trim().trim_start_matches('v')).ok()
    }

    pub fn get_compiler() -> &'static str {
        env!("VERGEN_RUSTC_SEMVER")
    }

    pub fn get_target() -> &'static str {
        env!("VERGEN_CARGO_TARGET_TRIPLE")
    }
}

#[tracing::instrument(ret)]
pub fn check_updates() -> Result<Option<GitHubReleaseItem>, LookupError> {
    if let Build::Release {
        version: current_version,
        ..
    } = build_info::get_version()
    {
        let github = github_release_check::GitHub::new().unwrap();
        let releases = github.query("jaroszmm/walksnail-osd-tool")?;
        let update_target = releases
            .iter()
            .find(|release| {
                Version::parse(release.tag_name.trim_start_matches('v'))
                    .is_ok_and(|version| should_update_to_version(&current_version, &version))
            })
            .cloned();
        Ok(update_target)
    } else {
        Ok(None)
    }
}

fn should_update_to_version(current_version: &Version, to_version: &Version) -> bool {
    if to_version <= current_version {
        return false;
    }

    let version_is_full_release = to_version.pre.is_empty();
    if version_is_full_release {
        return true;
    }

    let current_version_is_prerelease = !current_version.pre.is_empty();
    if current_version_is_prerelease {
        return to_version.major == current_version.major && to_version.minor == current_version.minor;
    }

    false
}

/// An on/off switch with an optional label. Clicking the label also flips it.
pub fn toggle<'a>(on: &'a mut bool, label: &'a str) -> impl egui::Widget + 'a {
    move |ui: &mut Ui| -> egui::Response {
        let height = ui.spacing().interact_size.y;
        let switch_size = egui::vec2(height * 1.8, height);
        let gap = if label.is_empty() {
            0.0
        } else {
            ui.spacing().icon_spacing
        };
        let text = egui::WidgetText::from(label).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            TextStyle::Button,
        );
        let text_width = if label.is_empty() { 0.0 } else { text.size().x };
        let size = egui::vec2(switch_size.x + gap + text_width, height.max(text.size().y));

        let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
        if response.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, label));

        if ui.is_rect_visible(rect) {
            let how_on = ui.ctx().animate_bool(response.id, *on);
            let visuals = ui.style().interact(&response);
            let switch = egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.center().y - switch_size.y / 2.0),
                switch_size,
            );
            let radius = switch.height() / 2.0;
            let off_color = if ui.visuals().dark_mode {
                egui::Color32::from_gray(85)
            } else {
                egui::Color32::from_gray(180)
            };
            let fill = if *on {
                egui::Color32::from_rgb(10, 110, 168)
            } else {
                off_color
            };
            ui.painter().rect_filled(switch, radius, fill);
            let knob_x = egui::lerp((switch.left() + radius)..=(switch.right() - radius), how_on);
            ui.painter().circle_filled(
                egui::pos2(knob_x, switch.center().y),
                0.75 * radius,
                egui::Color32::WHITE,
            );
            let text_position = egui::pos2(switch.right() + gap, rect.center().y - text.size().y / 2.0);
            ui.painter().galley(text_position, text, visuals.text_color());
        }
        response
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_read_from_release_tag() {
        let version = super::build_info::parse_tag("v0.4.0").unwrap();
        assert_eq!(version.to_string(), "0.4.0");
    }

    use super::*;

    fn version(version: &str) -> Version {
        Version::parse(version).unwrap()
    }

    #[test]
    fn update_to_new_release() {
        let current_version = version("0.1.0");
        let new_version = version("0.2.0");
        assert!(should_update_to_version(&current_version, &new_version));
    }

    #[test]
    fn not_update_to_older_release() {
        let current_version = version("0.2.0");
        let new_version = version("0.1.0");
        assert!(!should_update_to_version(&current_version, &new_version));
    }

    #[test]
    fn update_from_prerelease_to_full_release() {
        let current_version = version("0.1.0-beta.2");
        let new_version = version("0.1.0");
        assert!(should_update_to_version(&current_version, &new_version));
    }

    #[test]
    fn update_from_prerelease_to_new_prerelease() {
        let current_version = version("0.1.0-beta.1");
        let new_version = version("0.1.0-beta.3");
        assert!(should_update_to_version(&current_version, &new_version));
    }

    #[test]
    fn not_update_from_prerelease_to_older_prerelease() {
        let current_version = version("0.1.0-beta.3");
        let new_version = version("0.1.0-beta.2");
        assert!(!should_update_to_version(&current_version, &new_version));
    }

    #[test]
    fn not_update_from_prerelease_to_prerelease_in_new_cyce() {
        let current_version = version("0.1.0-beta.3");
        let new_version = version("0.2.0-beta.2");
        assert!(!should_update_to_version(&current_version, &new_version));
    }

    #[test]
    fn not_update_from_release_to_prerelease_of_new_release() {
        let current_version = version("0.1.0");
        let new_version = version("0.2.0-beta.2");
        assert!(!should_update_to_version(&current_version, &new_version));
    }

    #[test]
    fn not_update_to_same_release() {
        let current_version = version("0.1.0");
        assert!(!should_update_to_version(&current_version, &current_version));
    }
}
