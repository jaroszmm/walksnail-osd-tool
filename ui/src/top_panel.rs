use std::path::Path;

use egui::{vec2, Align, Align2, Button, Color32, Frame, Label, Layout, Margin, RichText, Sense, Ui, Visuals, Window};

use super::{util::format_minutes_seconds, WalksnailOsdTool};

impl WalksnailOsdTool {
    pub fn render_top_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                self.import_files(ui, ctx);
                self.reset_files(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.about_window(ui, ctx);
                    self.toggle_light_dark_theme(ui, ctx);
                });
            });
            ui.add_space(4.0);
            self.file_chips(ui);
            ui.add_space(4.0);
        });
    }

    /// One chip for every input file with the most important info. The details are in the tooltip.
    fn file_chips(&self, ui: &mut Ui) {
        let file_name = |path: &Path| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };

        let video = self
            .video_file
            .as_ref()
            .zip(self.video_info.as_ref())
            .map(|(path, info)| {
                (
                    format!(
                        "{} · {}x{} · {}",
                        file_name(path),
                        info.width,
                        info.height,
                        format_minutes_seconds(&info.duration)
                    ),
                    format!(
                        "{}\n{}x{} at {:.2} fps\nBitrate {:.2} Mbps\nDuration {}",
                        file_name(path),
                        info.width,
                        info.height,
                        info.frame_rate,
                        info.bitrate as f32 / 1_000_000.0,
                        format_minutes_seconds(&info.duration)
                    ),
                )
            });
        let osd = self.osd_file.as_ref().map(|osd| {
            (
                format!(
                    "{} · {} · {} frames",
                    file_name(&osd.file_path),
                    osd.fc_firmware,
                    osd.frame_count
                ),
                format!(
                    "{}\nFlight controller firmware {}\n{} frames\nDuration {}",
                    file_name(&osd.file_path),
                    osd.fc_firmware,
                    osd.frame_count,
                    format_minutes_seconds(&osd.duration)
                ),
            )
        });
        let srt = self.srt_file.as_ref().map(|srt| {
            (
                format!(
                    "{} · {}",
                    file_name(&srt.file_path),
                    format_minutes_seconds(&srt.duration)
                ),
                format!(
                    "{}\nDuration {}",
                    file_name(&srt.file_path),
                    format_minutes_seconds(&srt.duration)
                ),
            )
        });
        let font = self.font_file.as_ref().map(|font| {
            (
                format!("{} · {}", file_name(&font.file_path), font.character_size),
                format!(
                    "{}\nFont size {}\n{} characters",
                    file_name(&font.file_path),
                    font.character_size,
                    font.character_count
                ),
            )
        });

        let dark = ui.visuals().dark_mode;
        ui.horizontal_wrapped(|ui| {
            for (title, info) in [("Video", video), ("OSD", osd), ("SRT", srt), ("Font", font)] {
                file_chip(ui, dark, title, info);
            }
        });
    }

    fn import_files(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if ui
            .add_enabled(self.render_status.is_not_in_progress(), Button::new("Open files"))
            .clicked()
        {
            if let Some(file_handles) = rfd::FileDialog::new()
                .add_filter("Avatar files", &["mp4", "osd", "png", "srt"])
                .pick_files()
            {
                tracing::info!("Opened files {:?}", file_handles);
                self.import_video_file(&file_handles);
                self.import_osd_file(&file_handles);
                self.import_font_file(&file_handles);
                self.import_srt_file(&file_handles);

                self.update_osd_preview(ctx);
                self.render_status.reset();
            }
        }

        // Collect dropped files
        let file_handles = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .flat_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !file_handles.is_empty() {
            tracing::info!("Dropped files {:?}", file_handles);
            self.import_video_file(&file_handles);
            self.import_osd_file(&file_handles);
            self.import_font_file(&file_handles);
            self.import_srt_file(&file_handles);
            self.update_osd_preview(ctx);
            self.render_status.reset();
        }
    }

    fn reset_files(&mut self, ui: &mut Ui) {
        if ui
            .add_enabled(self.render_status.is_not_in_progress(), Button::new("Reset files"))
            .clicked()
        {
            self.video_file = None;
            self.video_info = None;
            self.osd_file = None;
            self.font_file = None;
            self.srt_file = None;
            self.osd_preview.texture_handle = None;
            self.osd_preview.preview_frame = 1;
            self.render_status.reset();
            tracing::info!("Reset files");
        }
    }

    fn toggle_light_dark_theme(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let icon = if self.dark_mode { "☀" } else { "🌙" };
        if ui.add(Button::new(icon).frame(false)).clicked() {
            let mut visuals = if self.dark_mode {
                Visuals::light()
            } else {
                Visuals::dark()
            };
            visuals.indent_has_left_vline = false;
            ctx.set_visuals(visuals);
            self.dark_mode = !self.dark_mode;
        }
    }

    fn about_window(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if ui.add(Button::new(RichText::new("ℹ")).frame(false)).clicked() {
            self.about_window_open = !self.about_window_open;
        }

        let frame = Frame::window(&ctx.style());
        if self.about_window_open {
            Window::new("About")
                .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .frame(frame)
                .open(&mut self.about_window_open)
                .auto_sized()
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.add_space(10.0);

                    ui.strong("Walksnail OSD overlay and hide tool");
                    ui.label("Puts the OSD on your video and hides what you do not want to share.");

                    ui.add_space(10.0);

                    egui::Grid::new("about").spacing(vec2(10.0, 5.0)).show(ui, |ui| {
                        ui.label("Original author:");
                        ui.hyperlink_to(
                            "Alexander van Saase (avsaase)",
                            "https://github.com/avsaase/walksnail-osd-tool",
                        );
                        ui.end_row();

                        ui.label("This edition:");
                        ui.hyperlink_to("jaroszmm", "https://github.com/jaroszmm/walksnail-osd-tool");
                        ui.end_row();

                        ui.label("Changes coded by:");
                        ui.label("Claude, Anthropic's AI");
                        ui.end_row();

                        ui.label("Version:");
                        let version = &self.app_version;
                        if ui
                            .add(Label::new(version).sense(Sense::click()))
                            .on_hover_text_at_pointer("Double-click to copy to clipboard")
                            .double_clicked()
                        {
                            ui.output_mut(|o| o.copied_text.clone_from(version));
                        }
                        ui.end_row();

                        ui.label("Target:");
                        ui.label(&self.target);
                        ui.end_row();

                        ui.label("License:");
                        ui.hyperlink_to(
                            "General Public License v3.0",
                            "https://github.com/jaroszmm/walksnail-osd-tool/blob/master/LICENSE.md",
                        );
                        ui.end_row();
                    });

                    ui.add_space(10.0);

                    ui.label("Huge thanks to Alexander van Saase for the original tool!");
                });
        }
    }
}

/// A rounded label. Green when the file is loaded.
fn file_chip(ui: &mut Ui, dark: bool, title: &str, info: Option<(String, String)>) {
    let (fill, text_color) = match (&info, dark) {
        (Some(_), true) => (Color32::from_rgb(31, 58, 43), Color32::from_rgb(155, 224, 176)),
        (Some(_), false) => (Color32::from_rgb(214, 240, 224), Color32::from_rgb(25, 95, 55)),
        (None, true) => (Color32::from_gray(45), Color32::from_gray(150)),
        (None, false) => (Color32::from_gray(225), Color32::from_gray(110)),
    };
    let text = match &info {
        Some((summary, _)) => format!("{title}: {summary}"),
        None => format!("{title}: not loaded"),
    };
    let response = Frame::none()
        .fill(fill)
        .rounding(10.0)
        .inner_margin(Margin::symmetric(9.0, 3.0))
        .show(ui, |ui| ui.label(RichText::new(text).size(13.0).color(text_color)))
        .response;
    if let Some((_, details)) = info {
        response.on_hover_text(details);
    }
}
