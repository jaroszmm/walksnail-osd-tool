use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use backend::{
    config::AppConfig,
    ffmpeg::{grab_frame, seek_time_secs, Encoder, FromFfmpegMessage, RenderSettings, ToFfmpegMessage, VideoInfo},
    font::FontFile,
    osd::{OsdFile, OsdOptions},
    srt::{SrtFile, SrtOptions},
};
use crossbeam_channel::{Receiver, Sender};
use derivative::Derivative;
use egui::{
    pos2, text::LayoutJob, vec2, Align2, Color32, Frame, Grid, TextFormat, TextStyle, TextureHandle, Visuals, Window,
};
use github_release_check::{GitHubReleaseItem, LookupError};
use poll_promise::Promise;

use crate::{
    fonts::UserFonts,
    osd_preview::create_osd_preview,
    render_ranges::RenderRanges,
    render_status::RenderStatus,
    util::{set_custom_fonts, set_style, toggle},
    video_preview::{FrameRequest, VideoPreview},
};

#[derive(Default)]
pub struct WalksnailOsdTool {
    pub config_changed: Option<Instant>,
    pub video_file: Option<PathBuf>,
    pub video_info: Option<VideoInfo>,
    pub osd_file: Option<OsdFile>,
    pub font_file: Option<FontFile>,
    pub user_fonts: UserFonts,
    pub srt_file: Option<SrtFile>,
    pub ui_dimensions: UiDimensions,
    pub to_ffmpeg_sender: Option<Sender<ToFfmpegMessage>>,
    pub from_ffmpeg_receiver: Option<Receiver<FromFfmpegMessage>>,
    pub render_status: RenderStatus,
    pub render_ranges: RenderRanges,
    pub encoders: Vec<Encoder>,
    pub dependencies: Dependencies,
    pub render_settings: RenderSettings,
    pub osd_preview: OsdPreview,
    pub osd_options: OsdOptions,
    pub srt_options: SrtOptions,
    pub srt_font: Option<rusttype::Font<'static>>,
    pub about_window_open: bool,
    pub dark_mode: bool,
    pub app_update: AppUpdate,
    pub app_version: String,
    pub target: String,
}

impl WalksnailOsdTool {
    pub fn new(
        ctx: &egui::Context,
        dependencies_satisfied: bool,
        ffmpeg_path: PathBuf,
        ffprobe_path: PathBuf,
        encoders: Vec<Encoder>,
        saved_settings: AppConfig,
        app_version: String,
        target: String,
        update_check_promise: Option<Promise<Result<Option<GitHubReleaseItem>, LookupError>>>,
    ) -> Self {
        set_style(ctx);
        let mut visuals = Visuals::dark();
        visuals.indent_has_left_vline = false;
        set_custom_fonts(ctx);
        ctx.set_visuals(visuals);

        let srt_font: rusttype::Font<'static> =
            rusttype::Font::try_from_bytes(include_bytes!("../../resources/fonts/AzeretMono-Regular.ttf")).unwrap();

        let srt_options = saved_settings.srt_options;
        let osd_options = saved_settings.osd_options;

        // The fonts the user chose last time
        let saved_path = |path: String| (!path.is_empty()).then(|| PathBuf::from(path));
        let mut user_fonts = UserFonts {
            inav: saved_path(saved_settings.inav_font_path),
            ardupilot: saved_path(saved_settings.ardupilot_font_path),
            other: saved_path(saved_settings.font_path),
            unassigned: None,
        };
        let font_file = user_fonts.font_for(None);

        let app_update = AppUpdate {
            promise: update_check_promise,
            ..Default::default()
        };

        Self {
            dependencies: Dependencies {
                dependencies_satisfied,
                ffmpeg_path,
                ffprobe_path,
            },
            encoders,
            srt_font: Some(srt_font),
            dark_mode: true,
            osd_options,
            srt_options,
            font_file,
            user_fonts,
            app_update,
            app_version,
            target,
            ..Default::default()
        }
    }
}

#[derive(Default)]
pub struct Dependencies {
    pub dependencies_satisfied: bool,
    pub ffmpeg_path: PathBuf,
    pub ffprobe_path: PathBuf,
}

#[derive(Derivative)]
#[derivative(Default)]
pub struct OsdPreview {
    pub texture_handle: Option<TextureHandle>,
    #[derivative(Default(value = "1"))]
    pub preview_frame: u32,
    pub mask_edit_mode_enabled: bool,
    /// Size of the preview as a percentage of the largest size that fits the window
    #[derivative(Default(value = "100.0"))]
    pub size_percent: f32,
    /// Result of the last "Save frame as image"
    pub status_message: Option<String>,
    /// Video time typed under the preview, used as long as the preview shows the OSD of that moment
    pub typed_secs: Option<f32>,
    /// What is being typed in the field under the preview
    pub position_text: String,
    /// While a step button is held: when it was pressed and when it last stepped (seconds)
    pub held: Option<(f64, f64)>,
    /// Show the video behind the OSD
    #[derivative(Default(value = "true"))]
    pub show_video: bool,
    pub video: VideoPreview,
}

pub struct UiDimensions {
    pub options_column1_width: f32,
    pub osd_position_sliders_length: f32,
}

impl Default for UiDimensions {
    fn default() -> Self {
        Self {
            options_column1_width: 180.0,
            osd_position_sliders_length: 200.0,
        }
    }
}

#[derive(Derivative)]
#[derivative(Default, Debug)]
pub struct AppUpdate {
    #[derivative(Debug = "ignore")]
    pub promise: Option<Promise<Result<Option<GitHubReleaseItem>, LookupError>>>,
    pub new_release: Option<GitHubReleaseItem>,
    pub window_open: bool,
    pub check_finished: bool,
    pub check_on_startup: bool,
}

impl Clone for AppUpdate {
    fn clone(&self) -> Self {
        Self {
            promise: None,
            new_release: self.new_release.clone(),
            window_open: self.window_open,
            check_finished: self.check_finished,
            check_on_startup: self.check_on_startup,
        }
    }
}

impl eframe::App for WalksnailOsdTool {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.missing_dependencies_warning(ctx);

        self.update_window(ctx);

        // Keep updating the UI thread when rendering to make sure the indicated progress is up-to-date
        if self.render_status.is_in_progress() {
            ctx.request_repaint();
        }

        self.receive_ffmpeg_message();
        self.poll_update_check();

        self.handle_preview_keys(ctx);

        self.render_top_panel(ctx);

        self.render_bottom_panel(ctx);

        self.render_central_panel(ctx);

        self.save_config_if_changed();
    }
}

impl WalksnailOsdTool {
    fn missing_dependencies_warning(&mut self, ctx: &egui::Context) {
        if !self.dependencies.dependencies_satisfied || self.encoders.is_empty() {
            egui::Window::new("Missing dependencies")
                .default_pos(pos2(175.0, 200.0))
                .fixed_size(vec2(350.0, 300.0))
                .collapsible(false)
                .show(ctx, |ui| {
                    let style = ctx.style();

                    let (default_color, strong_color) = if ui.visuals().dark_mode {
                        (Color32::LIGHT_GRAY, Color32::WHITE)
                    } else {
                        (Color32::DARK_GRAY, Color32::BLACK)
                    };
                    let default_font = TextFormat::simple(style.text_styles.get(&TextStyle::Body).unwrap().clone(), default_color);
                    let mono_font = TextFormat::simple(style.text_styles.get(&TextStyle::Monospace).unwrap().clone(), strong_color);

                    let mut job = LayoutJob::default();
                    job.append("ffmpeg", 0.0, mono_font.clone());
                    job.append(" and/or ", 0.0, default_font.clone());
                    job.append("ffprobe", 0.0, mono_font);
                    job.append(" could not be found. Nothing will work. They should have been installed together with this program. Please check your installation and report the problem on GitHub", 0.0, default_font);
                    ui.label(job);
                });
        }
    }

    /// The previewed frame with the OSD and SRT data on a transparent background.
    pub fn osd_preview_image(&self) -> Option<image::RgbaImage> {
        let video_info = self.video_info.as_ref()?;
        self.draw_on(image::RgbaImage::new(video_info.width, video_info.height))
    }

    /// Draw the OSD and SRT data of the previewed frame on an image of the size of the video.
    fn draw_on(&self, image: image::RgbaImage) -> Option<image::RgbaImage> {
        if let (Some(osd_file), Some(font_file)) = (&self.osd_file, &self.font_file) {
            // What is rendered in the range of the previewed frame
            let settings = self.preview_settings();
            // The SRT data that is shown at this moment of the video
            let srt_frame = self.srt_file.as_ref().and_then(|srt_file| {
                let time = self.preview_video_time().unwrap_or(0.0);
                srt_file
                    .frames
                    .iter()
                    .take_while(|frame| frame.start_time_secs < time)
                    .last()
                    .or(srt_file.frames.first())
            });
            Some(create_osd_preview(
                image,
                osd_file
                    .frames
                    .get(self.osd_preview.preview_frame as usize - 1)
                    .unwrap(),
                srt_frame,
                font_file,
                self.srt_font.as_ref().unwrap(),
                settings.draw_osd.then_some(&settings.osd_options),
                settings.draw_srt.then_some(&settings.srt_options),
            ))
        } else {
            None
        }
    }

    /// Select another frame in the preview, limited to the frames of the OSD file.
    pub fn set_preview_frame(&mut self, frame: u32, ctx: &egui::Context) {
        let Some(osd_file) = &self.osd_file else {
            return;
        };
        let frame = frame.clamp(1, osd_file.frame_count.max(1));
        // A typed time no longer applies when the preview is moved in another way
        let had_typed_time = self.osd_preview.typed_secs.take().is_some();
        if frame != self.osd_preview.preview_frame || had_typed_time {
            self.osd_preview.preview_frame = frame;
            self.update_osd_preview(ctx);
        }
    }

    pub fn step_preview_frame(&mut self, delta: i64, ctx: &egui::Context) {
        let target = (self.osd_preview.preview_frame as i64 + delta).clamp(1, u32::MAX as i64);
        self.set_preview_frame(target as u32, ctx);
    }

    /// Arrow keys move the preview: 1 frame, Shift 10 frames, Ctrl 100 frames. Home and End go to the first
    /// and last frame. Not while typing in a field.
    fn handle_preview_keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};

        if self.osd_file.is_none() || ctx.wants_keyboard_input() {
            return;
        }
        let (step, first, last) = ctx.input_mut(|input| {
            let mut step = 0i64;
            for (modifiers, amount) in [(Modifiers::NONE, 1), (Modifiers::SHIFT, 10), (Modifiers::COMMAND, 100)] {
                if input.consume_key(modifiers, Key::ArrowRight) {
                    step += amount;
                }
                if input.consume_key(modifiers, Key::ArrowLeft) {
                    step -= amount;
                }
            }
            (
                step,
                input.consume_key(Modifiers::NONE, Key::Home),
                input.consume_key(Modifiers::NONE, Key::End),
            )
        });
        if first {
            self.set_preview_frame(1, ctx);
        } else if last {
            self.set_preview_frame(u32::MAX, ctx);
        } else if step != 0 {
            self.step_preview_frame(step, ctx);
        }
    }

    pub fn update_osd_preview(&mut self, ctx: &egui::Context) {
        if let Some(preview) = self.osd_preview_image() {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [preview.width() as usize, preview.height() as usize],
                preview.as_raw(),
            );
            let handle = ctx.load_texture("OSD preview", image, egui::TextureOptions::default());
            self.osd_preview.texture_handle = Some(handle);
        } else {
            self.osd_preview.texture_handle = None;
        }
    }

    /// The video picture that belongs to the previewed frame, at the given size.
    pub fn preview_frame_request(&self, width: u32, height: u32) -> Option<FrameRequest> {
        let video_info = self.video_info.as_ref()?;
        Some(FrameRequest {
            ffmpeg_path: self.dependencies.ffmpeg_path.clone(),
            video: self.video_file.clone()?,
            seek_secs: seek_time_secs(
                self.preview_video_time()?,
                video_info.frame_rate,
                video_info.duration.as_secs_f32(),
            ),
            width,
            height,
        })
    }

    /// What the preview shows, at the full size of the video.
    fn preview_image_with_video(&self) -> Result<image::RgbaImage, String> {
        let video_info = self.video_info.as_ref().ok_or("No video loaded")?;
        let (width, height) = (video_info.width, video_info.height);
        let background = if self.render_settings.use_chroma_key {
            let [r, g, b] = self.render_settings.chroma_key.map(|c| (c * 255.0) as u8);
            image::RgbaImage::from_pixel(width, height, image::Rgba([r, g, b, 255]))
        } else {
            let request = self.preview_frame_request(width, height).ok_or("No video loaded")?;
            grab_frame(
                &request.ffmpeg_path,
                &request.video,
                request.seek_secs,
                request.width,
                request.height,
            )?
        };
        self.draw_on(background).ok_or_else(|| "No OSD loaded".to_string())
    }

    /// Save the previewed frame as a PNG image: with the video picture when it is shown, else with
    /// a transparent background.
    pub fn save_preview_image(&mut self) {
        let with_video = self.osd_preview.show_video;
        if !with_video && !self.preview_settings().draw_osd {
            self.osd_preview.status_message = Some(
                "Nothing to save: this frame is not rendered (outside the ranges). Render the whole video to save it."
                    .into(),
            );
            return;
        }
        let image = if with_video {
            self.preview_image_with_video()
        } else {
            self.osd_preview_image().ok_or_else(|| "No OSD loaded".to_string())
        };
        let image = match image {
            Ok(image) => image,
            Err(e) => {
                self.osd_preview.status_message = Some(format!("Failed to save the image: {e}"));
                return;
            }
        };
        let Some(video_path) = &self.video_file else {
            return;
        };
        let video_name = video_path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "video".into());
        let mut dialog = rfd::FileDialog::new()
            .set_file_name(format!(
                "{video_name}_{}_{}.png",
                if with_video { "frame" } else { "osd_frame" },
                self.osd_preview.preview_frame
            ))
            .add_filter("PNG image", &["png"]);
        if let Some(directory) = video_path.parent() {
            dialog = dialog.set_directory(directory);
        }
        if let Some(path) = dialog.save_file() {
            self.osd_preview.status_message = Some(match image.save_with_format(&path, image::ImageFormat::Png) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(e) => format!("Failed to save the image: {e}"),
            });
        }
    }

    pub fn receive_ffmpeg_message(&mut self) {
        if let (Some(tx), Some(rx)) = (&self.to_ffmpeg_sender, &self.from_ffmpeg_receiver) {
            while let Ok(message) = rx.try_recv() {
                if matches!(message, FromFfmpegMessage::EncoderFatalError(_))
                    || matches!(message, FromFfmpegMessage::EncoderFinished)
                {
                    tx.send(ToFfmpegMessage::AbortRender).ok();
                }
                self.render_status.update_from_ffmpeg_message(message)
            }
        }
    }

    fn save_config_if_changed(&mut self) {
        if self
            .config_changed
            .is_some_and(|t| t.elapsed() > Duration::from_millis(2000))
        {
            let config: AppConfig = self.into();
            config.save();
            self.config_changed = None;
        }
    }

    fn poll_update_check(&mut self) {
        if !self.app_update.check_finished {
            if let Some(promise) = &self.app_update.promise {
                if let Some(result) = promise.ready() {
                    self.app_update.check_finished = true;
                    if let Ok(Some(latest_release)) = result {
                        self.app_update.new_release = Some(latest_release.clone());
                        self.app_update.window_open = true;
                    };
                }
            }
        }
    }

    fn update_window(&mut self, ctx: &egui::Context) {
        if self.app_update.window_open {
            if let Some(latest_release) = &self.app_update.new_release {
                let frame = Frame::window(&ctx.style());
                Window::new("App update!")
                    .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
                    .frame(frame)
                    .open(&mut self.app_update.window_open)
                    .collapsible(false)
                    .auto_sized()
                    .show(ctx, |ui| {
                        ui.add_space(10.0);

                        Grid::new("update").spacing(vec2(10.0, 5.0)).show(ui, |ui| {
                            ui.label("Current version:");
                            ui.label(&self.app_version);
                            ui.end_row();

                            ui.label("New version:");
                            ui.label(latest_release.tag_name.trim_start_matches('v'));
                            ui.end_row();
                        });
                        ui.add_space(5.0);
                        ui.hyperlink_to("View release on GitHub", &latest_release.html_url);

                        ui.add_space(10.0);

                        ui.horizontal(|ui| {
                            if ui
                                .add(toggle(
                                    &mut self.app_update.check_on_startup,
                                    "Check for updates on when program starts",
                                ))
                                .changed()
                            {
                                self.config_changed = Instant::now().into();
                            };
                        });
                    });
            }
        }
    }
}
