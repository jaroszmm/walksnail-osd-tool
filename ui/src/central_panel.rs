use std::time::Instant;

use backend::{
    ffmpeg::parse_time,
    osd::{sanitize_replacement_text, MAX_REPLACEMENT_TEXT_LENGTH},
    util::Coordinates,
};
use egui::{
    vec2, Align, Button, CentralPanel, Color32, CursorIcon, FontId, Grid, Image, Layout, Rect, RichText, ScrollArea,
    Sense, Slider, Stroke, TextEdit, TextureHandle, Ui, Vec2,
};

use crate::{
    osd_preview::{calculate_horizontal_offset, calculate_vertical_offset},
    util::{card, section, toggle, tooltip_text},
    video_preview::preview_size,
    WalksnailOsdTool,
};

impl WalksnailOsdTool {
    pub fn render_central_panel(&mut self, ctx: &egui::Context) {
        CentralPanel::default().show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                self.preview_and_options(ui, ctx);

                ui.add_space(8.0);

                self.render_ranges_options(ui, ctx);
            });
        });
    }

    /// The preview with the options to the right of it: in two columns when there is room for
    /// them, else in one. In a narrow window everything is below each other.
    fn preview_and_options(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        const MIN_COLUMN_WIDTH: f32 = 330.0;
        const MIN_LEFT_WIDTH: f32 = 440.0;

        let total_width = ui.available_width();
        let spacing = ui.spacing().item_spacing.x;
        if total_width < 700.0 {
            card(ui, "Preview", |ui| self.osd_preview(ui, ctx));
            ui.add_space(8.0);
            self.first_options_column(ui, ctx, total_width);
            ui.add_space(8.0);
            self.second_options_column(ui, ctx, total_width);
            return;
        }

        // The preview takes the width it can use at its largest, the options get the rest
        let aspect_ratio = self
            .video_info
            .as_ref()
            .map(|v| v.width as f32 / v.height as f32)
            .unwrap_or(16.0 / 9.0);
        let preview_width = ctx.screen_rect().height() * 0.4 * aspect_ratio + 24.0;
        let two_columns = total_width >= MIN_LEFT_WIDTH + 2.0 * (MIN_COLUMN_WIDTH + spacing);
        let columns = if two_columns { 2.0 } else { 1.0 };
        let min_options_width = columns * (MIN_COLUMN_WIDTH + spacing);
        let left_width = preview_width
            .min(total_width - min_options_width)
            .max(MIN_LEFT_WIDTH.min(total_width - MIN_COLUMN_WIDTH - spacing));
        let column_width = (total_width - left_width) / columns - spacing;

        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(left_width, 1.0), Layout::top_down(Align::Min), |ui| {
                card(ui, "Preview", |ui| self.osd_preview(ui, ctx));
            });
            ui.allocate_ui_with_layout(vec2(column_width, 1.0), Layout::top_down(Align::Min), |ui| {
                self.first_options_column(ui, ctx, column_width);
                if !two_columns {
                    ui.add_space(8.0);
                    self.second_options_column(ui, ctx, column_width);
                }
            });
            if two_columns {
                ui.allocate_ui_with_layout(vec2(column_width, 1.0), Layout::top_down(Align::Min), |ui| {
                    self.second_options_column(ui, ctx, column_width);
                });
            }
        });
    }

    fn first_options_column(&mut self, ui: &mut Ui, ctx: &egui::Context, width: f32) {
        self.fit_sliders(ui, width);
        card(ui, "Whole video", |ui| self.hide_options(ui, ctx));
        ui.add_space(8.0);
        section(ui, "OSD Position", |ui| self.osd_position_options(ui, ctx));
        ui.add_space(8.0);
        section(ui, "Mask", |ui| self.mask_options(ui, ctx));
    }

    fn second_options_column(&mut self, ui: &mut Ui, ctx: &egui::Context, width: f32) {
        self.fit_sliders(ui, width);
        section(ui, "SRT Options", |ui| self.srt_options(ui, ctx));
        ui.add_space(8.0);
        section(ui, "Rendering Options", |ui| self.rendering_options(ui));
    }

    /// Shorter sliders in a narrow column so the rows of options are not cut off
    fn fit_sliders(&self, ui: &mut Ui, column_width: f32) {
        ui.style_mut().spacing.slider_width = (column_width - self.ui_dimensions.options_column1_width - 250.0)
            .clamp(50.0, self.ui_dimensions.osd_position_sliders_length);
    }

    /// What is hidden in the whole video. The ranges can override this.
    fn hide_options(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let mut changed = false;

        Grid::new("hide_options").min_col_width(135.0).show(ui, |ui| {
                        let osd_on = !self.osd_options.no_osd;
                        ui.label("FAA mode").on_hover_text(tooltip_text(
                            "Ticks all the hide options below. During the flight the GPS coordinates, the altitude and the distance to home are not rendered. On the stats screen the max altitude and the max distance from home are replaced with the replacement text.",
                        ));
                        let mut faa_mode = self.osd_options.faa_mode();
                        ui.horizontal(|ui| {
                            if ui.add_enabled(osd_on, toggle(&mut faa_mode, "")).changed() {
                                self.osd_options.set_faa_mode(faa_mode);
                                changed = true;
                            }
                            ui.add_space(12.0);
                            changed |= ui
                                .add(toggle(&mut self.osd_options.no_osd, "NO OSD"))
                                .on_hover_text(tooltip_text(
                                    "Do not render the flight controller OSD. The SRT data follows its own settings.",
                                ))
                                .changed();
                        });
                        ui.end_row();

                        ui.label("Hide GPS").on_hover_text(tooltip_text(
                            "Automatically detect the GPS latitude and longitude during the flight and do not render them. Supported for INAV, ArduPilot and Betaflight OSD files.",
                        ));
                        ui.horizontal(|ui| {
                            changed |= ui.add_enabled(osd_on, toggle(&mut self.osd_options.auto_mask_gps, "Flight")).changed();
                        });
                        ui.end_row();

                        ui.label("Hide altitude").on_hover_text(tooltip_text(
                            "Flight: do not render the altitude during the flight. Stats: replace the max altitude on the stats screen with the replacement text (INAV and Betaflight).",
                        ));
                        ui.horizontal(|ui| {
                            changed |= ui.add_enabled(osd_on, toggle(&mut self.osd_options.auto_mask_altitude, "Flight")).changed();
                            changed |= ui.add_enabled(osd_on, toggle(&mut self.osd_options.stats_mask_altitude, "Stats")).changed();
                        });
                        ui.end_row();

                        ui.label("Hide home distance").on_hover_text(tooltip_text(
                            "Flight: do not render the distance to home during the flight. Stats: replace the max distance from home on the stats screen with the replacement text (INAV and Betaflight).",
                        ));
                        ui.horizontal(|ui| {
                            changed |= ui.add_enabled(osd_on, toggle(&mut self.osd_options.auto_mask_home_distance, "Flight")).changed();
                            changed |= ui.add_enabled(osd_on, toggle(&mut self.osd_options.stats_mask_home_distance, "Stats")).changed();
                        });
                        ui.end_row();

                        ui.label("Replacement text").on_hover_text(tooltip_text(
                            "Drawn in place of hidden stats values, and in place of the latitude when selected below. Capital letters, digits, spaces and . , - _ : / ! # + = ( ) with at most 10 characters. Also used in ranges.",
                        ));
                        let response = ui.add(
                            TextEdit::singleline(&mut self.osd_options.replacement_text)
                                .char_limit(MAX_REPLACEMENT_TEXT_LENGTH)
                                .desired_width(120.0),
                        );
                        if response.changed() {
                            self.osd_options.replacement_text =
                                sanitize_replacement_text(&self.osd_options.replacement_text);
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Text instead of GPS").on_hover_text(tooltip_text(
                            "Draw the replacement text where the latitude was, wherever GPS is hidden. The longitude stays blank. Available when GPS is hidden for the whole video or in a range.",
                        ));
                        let gps_hidden_somewhere = (osd_on && self.osd_options.auto_mask_gps)
                            || self.render_ranges.ranges.iter().any(|range| {
                                range.hide_options().is_some_and(|hide| hide.gps && !hide.no_osd)
                            });
                        changed |= ui
                            .add_enabled(gps_hidden_somewhere, toggle(&mut self.osd_options.gps_show_text, "Flight"))
                            .changed();
                        ui.end_row();
        });
        ui.add_space(4.0);
        ui.label(RichText::new("Ranges in the timeline below can use other settings.").weak());

        if changed {
            self.update_osd_preview(ctx);
            self.config_changed = Some(Instant::now());
        }
    }

    fn osd_position_options(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let mut changed = false;

        Grid::new("osd_options")
                    .min_col_width(self.ui_dimensions.options_column1_width)
                    .show(ui, |ui| {
                        ui.label("Horizontal position")
                            .on_hover_text(tooltip_text("Horizontal position of the flight controller OSD (pixels from the left edge of the video)."));
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(Slider::new(&mut self.osd_options.position.x, -200..=700).text("Pixels"))
                                .changed();

                            if ui.button("Center").clicked() {
                                if let (Some(video_info), Some(osd_file), Some(font_file)) =
                                    (&self.video_info, &self.osd_file, &self.font_file)
                                {
                                    self.osd_options.position.x = calculate_horizontal_offset(
                                        video_info.width,
                                        osd_file
                                            .frames
                                            .get(self.osd_preview.preview_frame as usize - 1)
                                            .unwrap(),
                                        &font_file.character_size,
                                    );
                                    changed |= true;
                                }
                            }

                            if ui.button("Reset").clicked() {
                                self.osd_options.position.x = 0;
                                changed |= true;
                            }
                        });
                        ui.end_row();

                        //

                        ui.label("Vertical position")
                            .on_hover_text(tooltip_text("Vertical position of the flight controller OSD (pixels from the top of the video).").small());
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(Slider::new(&mut self.osd_options.position.y, -200..=700).text("Pixels"))
                                .changed();

                            if ui.button("Center").clicked() {
                                if let (Some(video_info), Some(osd_file), Some(font_file)) =
                                    (&self.video_info, &self.osd_file, &self.font_file)
                                {
                                    self.osd_options.position.y = calculate_vertical_offset(
                                        video_info.height,
                                        osd_file
                                            .frames
                                            .get(self.osd_preview.preview_frame as usize - 1)
                                            .unwrap(),
                                        &font_file.character_size,
                                    );
                                    changed |= true
                                }
                            }

                            if ui.button("Reset").clicked() {
                                self.osd_options.position.y = 0;
                                changed |= true
                            }
                        });
                        ui.end_row();

                        ui.label("Adjust playback speed")
                            .on_hover_text(tooltip_text("Attempt to correct for wrong OSD timestamps in <=32.37.10 firmwares that causes video and OSD to get out of sync."));
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(toggle(&mut self.osd_options.adjust_playback_speed, ""))
                                .changed()
                        });
                        ui.end_row();

                    });

        if changed {
            self.update_osd_preview(ctx);
            self.config_changed = Some(Instant::now());
        }
    }

    fn mask_options(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        Grid::new("mask_options")
            .min_col_width(self.ui_dimensions.options_column1_width)
            .show(ui, |ui| {
                        ui.label("Mask")
                            .on_hover_text(tooltip_text("Click edit to select OSD elements on the preview that should not be rendered on the video. This can be useful to hide GPS coordinates, etc."));
                        ui.horizontal(|ui| {
                            let txt = if !self.osd_preview.mask_edit_mode_enabled || !self.all_files_loaded() {"Edit"} else {"Save"};
                            if ui.add_enabled(self.all_files_loaded(), Button::new(txt))
                                .on_disabled_hover_text(tooltip_text("First load the input files")).clicked() {
                                self.osd_preview.mask_edit_mode_enabled = !self.osd_preview.mask_edit_mode_enabled;
                                // While editing the mask the preview shows all the OSD, outside of the ranges too
                                self.update_osd_preview(ctx);
                            }
                            if ui.button("Reset").clicked() {
                                self.osd_options.reset_mask();
                                self.config_changed = Instant::now().into();
                                self.update_osd_preview(ctx);
                            }
                            let masked_positions = self.osd_options.masked_grid_positions.len();
                            ui.label(format!("{masked_positions} positions masked"));
                        });
                        ui.end_row();

            });
    }

    fn srt_options(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let mut changed = false;

        Grid::new("srt_options")
            .min_col_width(self.ui_dimensions.options_column1_width)
            .show(ui, |ui| {
                ui.label("Horizontal position").on_hover_text(tooltip_text(
                    "Horizontal position of the SRT data (% of the total video width from the left edge).",
                ));
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(Slider::new(&mut self.srt_options.position.x, 0.0..=100.0).fixed_decimals(1))
                        .changed();

                    if ui.button("Reset").clicked() {
                        self.srt_options.position.x = 1.5;
                        changed |= true;
                    }
                });
                ui.end_row();

                ui.label("Vertical position").on_hover_text(tooltip_text(
                    "Vertical position of the SR data (% of video height from the top edge).",
                ));
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(Slider::new(&mut self.srt_options.position.y, 0.0..=100.0).fixed_decimals(1))
                        .changed();

                    if ui.button("Reset").clicked() {
                        self.srt_options.position.y = 95.0;
                        changed |= true;
                    }
                });
                ui.end_row();

                ui.label("Size")
                    .on_hover_text(tooltip_text("Font size of the SRT data."));
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(Slider::new(&mut self.srt_options.scale, 10.0..=60.0).fixed_decimals(1))
                        .changed();

                    if ui.button("Reset").clicked() {
                        self.srt_options.scale = 35.0;
                        changed |= true;
                    }
                });
                ui.end_row();

                ui.label("SRT data").on_hover_text(tooltip_text(
                    "Select data from the SRT file to be rendered on the video.",
                ));
                let options = &mut self.srt_options;
                let has_distance = self.srt_file.as_ref().map(|s| s.has_distance).unwrap_or(true);
                Grid::new("srt_selection").show(ui, |ui| {
                    changed |= ui.add(toggle(&mut options.show_time, "Time")).changed();
                    changed |= ui.add(toggle(&mut options.show_sbat, "SBat")).changed();
                    ui.end_row();

                    changed |= ui.add(toggle(&mut options.show_gbat, "GBat")).changed();
                    changed |= ui.add(toggle(&mut options.show_signal, "Signal")).changed();
                    ui.end_row();

                    changed |= ui.add(toggle(&mut options.show_latency, "Latency")).changed();
                    changed |= ui.add(toggle(&mut options.show_bitrate, "Bitrate")).changed();
                    ui.end_row();

                    changed |= ui
                        .add_enabled(has_distance, toggle(&mut options.show_distance, "Distance"))
                        .changed();
                    ui.end_row();
                });
                ui.end_row();
            });

        if changed {
            self.update_osd_preview(ctx);
            self.config_changed = Some(Instant::now());
        }
    }

    /// The background (video or plain) with the OSD on top of it.
    fn paint_preview(&mut self, ui: &mut Ui, ctx: &egui::Context, rect: Rect, osd_texture: &TextureHandle) {
        let chroma_key = self.render_settings.use_chroma_key;
        let background = if self.osd_preview.show_video && chroma_key {
            let [r, g, b] = self.render_settings.chroma_key.map(|c| (c * 255.0) as u8);
            Color32::from_rgb(r, g, b)
        } else {
            Color32::LIGHT_GRAY
        };
        ui.painter().rect_filled(rect, 0.0, background);

        let show_video = self.osd_preview.show_video && !chroma_key;
        if show_video {
            if let Some(video_info) = &self.video_info {
                let (width, height) = preview_size(video_info.width, video_info.height);
                if let Some(request) = self.preview_frame_request(width, height) {
                    self.osd_preview.video.request(request, ctx);
                }
            }
            self.osd_preview.video.poll(ctx);
            if let Some(texture) = self.osd_preview.video.texture() {
                Image::new(texture).paint_at(ui, rect);
            }
        }

        Image::new(osd_texture).paint_at(ui, rect);

        if show_video {
            let message = if self.osd_preview.video.is_loading() {
                Some("Loading video...")
            } else if self.osd_preview.video.error().is_some() {
                Some("This video frame could not be read")
            } else {
                None
            };
            if let Some(message) = message {
                let galley = ui
                    .painter()
                    .layout_no_wrap(message.into(), FontId::proportional(13.0), Color32::WHITE);
                let position = rect.right_top() + vec2(-galley.size().x - 10.0, 8.0);
                let box_rect = Rect::from_min_size(position, galley.size()).expand(4.0);
                ui.painter().rect_filled(box_rect, 4.0, Color32::from_black_alpha(170));
                ui.painter().galley(position, galley, Color32::WHITE);
            }
        }
    }

    fn osd_preview(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if let (Some(handle), Some(video_info)) = (&self.osd_preview.texture_handle, &self.video_info) {
            let aspect_ratio = video_info.width as f32 / video_info.height as f32;
            // The preview fits in the part of the panel that is visible and takes at most 40% of the
            // window height. That keeps it from becoming huge in a large window and from being cut
            // off in a small one.
            let visible_width = ui
                .available_width()
                .min((ui.clip_rect().right() - ui.cursor().left()).max(100.0));
            let max_height = ctx.screen_rect().height() * 0.4;
            let largest_width = visible_width
                .min(max_height * aspect_ratio)
                .min(video_info.width as f32);
            let preview_width = (largest_width * self.osd_preview.size_percent / 100.0).max(100.0);
            let preview_height = preview_width / aspect_ratio;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(preview_width, preview_height), Sense::hover());
            let osd_texture = handle.clone();
            self.paint_preview(ui, ctx, rect, &osd_texture);

            if self.osd_preview.mask_edit_mode_enabled {
                self.draw_grid(ui, ctx, rect);
            }

            ui.horizontal(|ui| {
                        self.preview_step_buttons(ui, ctx);
                        ui.label("Position").on_hover_text(tooltip_text(
                            "The selected frame is also used for centering the OSD. Arrow keys: 1 step, Shift 10, Ctrl 100, Home and End first and last.",
                        ));
                        ui.spacing_mut().slider_width = (ui.available_width() - 100.0).clamp(100.0, 700.0);
                        let preview_frame_slider = ui.add(
                            Slider::new(
                                &mut self.osd_preview.preview_frame,
                                1..=self.osd_file.as_ref().map(|f| f.frame_count).unwrap_or(1),
                            )
                            .smart_aim(false)
                            .show_value(false),
                        );
                        if preview_frame_slider.changed() {
                            self.osd_preview.typed_secs = None;
                            self.update_osd_preview(ctx);
                        }
                        self.preview_position_field(ui, ctx);
                    });

            ui.horizontal(|ui| {
                ui.label("Show and enter the position as");
                ui.radio_value(&mut self.render_ranges.in_frames, false, "time");
                ui.radio_value(&mut self.render_ranges.in_frames, true, "video frame number");
            });

            ui.horizontal(|ui| {
                ui.add(toggle(&mut self.osd_preview.show_video, "Show video"))
                    .on_hover_text(tooltip_text(
                        "Show the video behind the OSD. Turn it off to see the OSD alone; a saved image then has a transparent background.",
                    ));
                ui.add_space(12.0);
                ui.label("Size");
                ui.spacing_mut().slider_width = 120.0;
                ui.add(
                    Slider::new(&mut self.osd_preview.size_percent, 30.0..=100.0)
                        .suffix("%")
                        .fixed_decimals(0),
                );
            });

            ui.horizontal(|ui| {
                        if ui
                            .button("Save frame as image")
                            .on_hover_text(tooltip_text(
                                "Save what the preview shows as a PNG image at the size of the video. With \"Show video\" off the background is transparent, for example to use the stats screen in a video editor.",
                            ))
                            .clicked()
                        {
                            self.save_preview_image();
                        }
                        if let Some(message) = &self.osd_preview.status_message {
                            ui.label(message);
                        }
                    });
            if let Some(note) = self.preview_note() {
                ui.label(note);
            }
        }
    }

    /// The position of the preview as time or video frame number. Type a value and press Enter to go
    /// there.
    fn preview_position_field(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let in_frames = self.render_ranges.in_frames;
        let Some((secs, _)) = self.preview_video_interval() else {
            return;
        };
        let Some(video_info) = &self.video_info else {
            return;
        };
        let frame_rate = video_info.frame_rate;

        let response = ui
            .add(TextEdit::singleline(&mut self.osd_preview.position_text).desired_width(70.0))
            .on_hover_text(if in_frames {
                "Video frame number. Press Enter to go there."
            } else {
                "Time as m:ss, m:ss.s or seconds. Press Enter to go there."
            });
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            let text = self.osd_preview.position_text.trim();
            let target = if in_frames {
                text.parse::<u32>().ok().map(|frame| frame as f32 / frame_rate)
            } else {
                parse_time(text)
            };
            if let Some(target) = target {
                self.go_to_video_time(target, ctx);
            }
        } else if !response.has_focus() {
            self.osd_preview.position_text = if in_frames {
                format!("{}", (secs * frame_rate).round() as u32)
            } else {
                self.preview_time_text(secs)
            };
        }
    }

    /// Buttons that step the preview by one frame. Holding a button repeats.
    fn preview_step_buttons(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let left = ui.add(Button::new("◀")).on_hover_text("Previous frame");
        let right = ui.add(Button::new("▶")).on_hover_text("Next frame");
        let direction = if left.is_pointer_button_down_on() {
            -1
        } else if right.is_pointer_button_down_on() {
            1
        } else {
            0
        };

        if direction == 0 {
            self.osd_preview.held = None;
            return;
        }
        let now = ctx.input(|input| input.time);
        match self.osd_preview.held {
            // Step right away when the button is pressed
            None => {
                self.osd_preview.held = Some((now, now));
                self.step_preview_frame(direction, ctx);
            }
            // After holding for a while keep stepping
            Some((pressed, last_step)) if now - pressed > 0.4 && now - last_step > 0.04 => {
                self.osd_preview.held = Some((pressed, now));
                self.step_preview_frame(direction, ctx);
            }
            Some(_) => {}
        }
        ctx.request_repaint();
    }

    fn draw_grid(&mut self, ui: &mut Ui, ctx: &egui::Context, image_rect: Rect) {
        let video_width = self.video_info.as_ref().unwrap().width as f32;
        let video_height = self.video_info.as_ref().unwrap().height as f32;

        let top_left = image_rect.left_top();
        let preview_width = image_rect.width();
        let preview_height = image_rect.height();

        let grid_width = preview_width * 0.99375;
        let grid_height = preview_height;
        let cell_width = grid_width / 53.0;
        let cell_height = grid_height / 20.0;

        let painter = ui.painter_at(image_rect);

        let horizontal_offset = self.osd_options.position.x as f32 / video_width * preview_width;
        let vertical_offset = self.osd_options.position.y as f32 / video_height * preview_height;

        let response = ui
            .allocate_rect(image_rect, Sense::click())
            .on_hover_cursor(CursorIcon::Crosshair);

        for i in 0..53 {
            for j in 0..20 {
                let rect = Rect::from_min_size(
                    top_left
                        + vec2(i as f32 * cell_width, j as f32 * cell_height)
                        + vec2(horizontal_offset, vertical_offset),
                    vec2(cell_width, cell_height),
                );

                let grid_position = Coordinates::new(i, j);
                let masked = self.osd_options.get_mask(&grid_position);
                if masked {
                    painter.rect_filled(rect, 0.0, Color32::RED.gamma_multiply(0.5));
                }

                if let Some(hover_pos) = ctx.pointer_hover_pos() {
                    if rect.contains(hover_pos) {
                        painter.rect_filled(rect, 0.0, Color32::RED.gamma_multiply(0.2));
                    }
                }

                if response.clicked() {
                    if let Some(click_pos) = ctx.pointer_interact_pos() {
                        if rect.contains(click_pos) {
                            self.osd_options.toggle_mask(grid_position);
                            self.update_osd_preview(ctx);
                            self.config_changed = Instant::now().into();
                        }
                    }
                }
            }
        }

        let line_stroke = Stroke::new(1.0_f32, Color32::GRAY.gamma_multiply(0.5));

        for i in 0..=53 {
            let x = top_left.x + i as f32 * cell_width + horizontal_offset;
            let y_min = image_rect.y_range().min + vertical_offset;
            let y_max = image_rect.y_range().max + vertical_offset;
            painter.vline(x, y_min..=y_max, line_stroke);
        }
        for i in 0..=20 {
            let x_min = image_rect.x_range().min + horizontal_offset;
            let x_max = image_rect.x_range().max + horizontal_offset;
            let y = top_left.y + i as f32 * cell_height + vertical_offset;
            painter.hline(x_min..=x_max, y, line_stroke);
        }
    }

    fn rendering_options(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let encoder_list_width =
            (ui.available_width() - self.ui_dimensions.options_column1_width - 80.0).clamp(120.0, 350.0);
        let selectable_encoders = self
            .encoders
            .iter()
            .filter(|e| self.render_settings.show_undetected_encoders || e.detected)
            .collect::<Vec<_>>();

        Grid::new("render_options")
                    .min_col_width(self.ui_dimensions.options_column1_width)
                    .show(ui, |ui| {
                        ui.label("Encoder")
                            .on_hover_text(tooltip_text("Encoder used for rendering. In some cases not all available encoders are detected. Check the box to also show these."));
                        ui.horizontal(|ui| {
                            let selection = egui::ComboBox::from_id_source("encoder").width(encoder_list_width).show_index(
                                ui,
                                &mut self.render_settings.selected_encoder_idx,
                                selectable_encoders.len(),
                                |i| {
                                    selectable_encoders
                                        .get(i)
                                        .map(|e| e.to_string())
                                        .unwrap_or("None".to_string())
                                },
                            );
                            if selection.changed() {
                                // This is a little hacky but it's nice to have a single struct that keeps track of all render settings
                                self.render_settings.encoder =
                                    (*selectable_encoders.get(self.render_settings.selected_encoder_idx).unwrap()).clone();
                                changed |= true;
                            }

                            if ui
                                .add(toggle(&mut self.render_settings.show_undetected_encoders, ""))
                                .changed() {
                                    self.render_settings.selected_encoder_idx = 0;
                                    self.render_settings.encoder =
                                        (*selectable_encoders.first().unwrap()).clone();
                                    changed |= true;
                            }
                        });
                        ui.end_row();

                        ui.label("Match source video")
                            .on_hover_text(tooltip_text("Render with the same codec, resolution, frame rate and bitrate as the input video, so nothing is scaled and the encoder does no more work than needed. If the selected encoder uses a different codec than the input video, an encoder with the right codec is picked automatically (same hardware vendor first)."));
                        ui.vertical(|ui| {
                            changed |= ui
                                .add(toggle(&mut self.render_settings.match_source, ""))
                                .changed();
                            if self.render_settings.match_source {
                                if let Some(info) = &self.video_info {
                                    let resolved = self.render_settings.for_video(info, &self.encoders);
                                    ui.label(format!(
                                        "{}x{} @ {:.2} fps, {:.1} Mbps, {}",
                                        info.width,
                                        info.height,
                                        info.frame_rate,
                                        info.bitrate as f32 / 1_000_000.0,
                                        resolved.encoder.name
                                    ));
                                }
                            }
                        });
                        ui.end_row();

                        let match_source = self.render_settings.match_source;

                        ui.label("Encoding bitrate").on_hover_text(tooltip_text("Target bitrate of the rendered video."));
                        changed |= ui
                            .add_enabled(
                                !match_source,
                                Slider::new(&mut self.render_settings.bitrate_mbps, 0..=160).text("Mbps"),
                            )
                            .on_disabled_hover_text(tooltip_text("The bitrate of the input video is used."))
                            .changed();
                        ui.end_row();

                        ui.label("Upscale to 1440p").on_hover_text(tooltip_text("Upscale the output video to 1440p to get better quality after uplaoding to YouTube."));
                        changed |= ui
                            .add_enabled(!match_source, toggle(&mut self.render_settings.upscale, ""))
                            .on_disabled_hover_text(tooltip_text("The output has the resolution of the input video."))
                            .changed();
                        ui.end_row();

                        ui.label("Chroma key").on_hover_text(tooltip_text("Render the video with a chroma key instead of the input video so the OSD can be overlay in video editing software."));
                        ui.horizontal(|ui| {
                            changed |= ui.add(toggle(&mut self.render_settings.use_chroma_key, "")).changed();
                            changed |= ui.color_edit_button_rgb(&mut self.render_settings.chroma_key).changed();
                        });
                        ui.end_row();
                    });

        if changed {
            self.config_changed = Some(Instant::now());
        }
    }
}
