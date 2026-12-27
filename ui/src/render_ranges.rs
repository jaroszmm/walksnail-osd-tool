use backend::{
    ffmpeg::{format_time, parse_time, validate_ranges, OsdRange, RangeRenderMode, RenderPlan},
    osd::{HideOptions, OsdOptions},
    srt::{SrtItems, SrtOptions},
};
use egui::{Color32, DragValue, RichText, TextEdit, Ui};

use crate::{
    timeline::{legend, timeline},
    util::{card, get_output_video_path, toggle, tooltip_text},
    WalksnailOsdTool,
};

/// The parts of the video where the OSD is rendered. Without ranges the whole video is rendered with OSD.
#[derive(Default)]
pub struct RenderRanges {
    pub ranges: Vec<RangeInput>,
    pub mode: RangeRenderMode,
    /// Enter the start and stop as video frame numbers instead of time.
    pub in_frames: bool,
}

/// What is hidden in a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HideChoice {
    /// The hide options of the OSD options.
    #[default]
    SameAsOsdOptions,
    Nothing,
    /// FAA mode, everything is hidden.
    Faa,
    Custom,
    /// The OSD is not rendered at all.
    NoOsd,
}

impl HideChoice {
    const ALL: [Self; 5] = [
        Self::SameAsOsdOptions,
        Self::Nothing,
        Self::Faa,
        Self::Custom,
        Self::NoOsd,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::SameAsOsdOptions => "Same as OSD options",
            Self::Nothing => "Nothing hidden",
            Self::Faa => "FAA mode (sensitive data hidden)",
            Self::Custom => "Custom",
            Self::NoOsd => "NO OSD",
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Self::SameAsOsdOptions => "Hide what is ticked in the OSD options.",
            Self::Nothing => "Show everything in this range.",
            Self::Faa => "Hide the GPS, altitude and home distance during the flight and replace the max altitude and max distance from home on the stats screen.",
            Self::Custom => "Choose what to hide in this range.",
            Self::NoOsd => "Do not render the OSD in this range. The SRT data follows its own setting.",
        }
    }
}

/// Which SRT data is shown in a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SrtChoice {
    /// The items selected in the SRT options.
    #[default]
    SameAsSrtOptions,
    NoData,
    AllData,
    Custom,
}

impl SrtChoice {
    const ALL: [Self; 4] = [Self::SameAsSrtOptions, Self::NoData, Self::AllData, Self::Custom];

    fn label(self) -> &'static str {
        match self {
            Self::SameAsSrtOptions => "Same as SRT options",
            Self::NoData => "No SRT data",
            Self::AllData => "All SRT data",
            Self::Custom => "Custom",
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Self::SameAsSrtOptions => "Show the SRT data that is ticked in the SRT options.",
            Self::NoData => "Do not show any SRT data in this range.",
            Self::AllData => "Show all the SRT data in this range.",
            Self::Custom => "Choose which SRT data is shown in this range.",
        }
    }
}

pub struct RangeInput {
    pub start_secs: f32,
    pub end_secs: f32,
    pub srt_choice: SrtChoice,
    /// What is shown when `srt_choice` is `Custom`
    pub custom_srt: SrtItems,
    pub hide_choice: HideChoice,
    /// What is hidden when `hide_choice` is `Custom`
    pub custom_hide: HideOptions,
    start_text: String,
    end_text: String,
}

impl RangeInput {
    fn new(start_secs: f32, end_secs: f32) -> Self {
        Self {
            start_secs,
            end_secs,
            srt_choice: SrtChoice::default(),
            custom_srt: SrtItems::ALL,
            hide_choice: HideChoice::default(),
            custom_hide: HideOptions::NOTHING,
            start_text: String::new(),
            end_text: String::new(),
        }
    }

    /// What is hidden in this range. `None` is what is selected in the OSD options.
    pub fn hide_options(&self) -> Option<HideOptions> {
        match self.hide_choice {
            HideChoice::SameAsOsdOptions => None,
            HideChoice::Nothing => Some(HideOptions::NOTHING),
            HideChoice::Faa => Some(HideOptions::ALL),
            HideChoice::Custom => Some(self.custom_hide),
            HideChoice::NoOsd => Some(HideOptions::NO_OSD),
        }
    }

    /// Which SRT data is shown in this range. `None` is what is selected in the SRT options.
    pub fn srt_items(&self) -> Option<SrtItems> {
        match self.srt_choice {
            SrtChoice::SameAsSrtOptions => None,
            SrtChoice::NoData => Some(SrtItems::NONE),
            SrtChoice::AllData => Some(SrtItems::ALL),
            SrtChoice::Custom => Some(self.custom_srt),
        }
    }
}

impl RenderRanges {
    pub fn osd_ranges(&self) -> Vec<OsdRange> {
        self.ranges
            .iter()
            .map(|range| OsdRange {
                start_secs: range.start_secs,
                end_secs: range.end_secs,
                hide: range.hide_options(),
                srt: range.srt_items(),
            })
            .collect()
    }

    pub fn validate(&self, video_duration_secs: f32) -> Result<(), String> {
        validate_ranges(&self.osd_ranges(), video_duration_secs)
    }

    /// Index and range that contain the time in the video.
    fn range_at(&self, video_time_secs: f32) -> Option<(usize, &RangeInput)> {
        self.ranges
            .iter()
            .enumerate()
            .find(|(_, range)| range.start_secs <= video_time_secs && video_time_secs < range.end_secs)
    }
}

/// What the preview shows: the frame as it is rendered.
pub struct PreviewSettings {
    pub osd_options: OsdOptions,
    pub srt_options: SrtOptions,
    /// False for a frame that is not rendered
    pub draw_osd: bool,
    pub draw_srt: bool,
}

impl WalksnailOsdTool {
    /// Factor between the time of the OSD file and the time of the video.
    pub fn osd_speed_factor(&self) -> f32 {
        match (&self.video_info, &self.osd_file) {
            (Some(video_info), Some(osd_file)) if self.osd_options.adjust_playback_speed => {
                video_info.duration.as_secs_f32() / osd_file.duration.as_secs_f32()
            }
            _ => 1.0,
        }
    }

    /// Start and end (in seconds) of the part of the video in which the frame selected in the preview is shown.
    pub fn preview_video_interval(&self) -> Option<(f32, f32)> {
        // A typed time is one exact moment
        if let Some(secs) = self.typed_preview_secs() {
            return Some((secs, secs));
        }
        let osd_file = self.osd_file.as_ref()?;
        let video_info = self.video_info.as_ref()?;
        osd_file.frame_interval_secs(
            (self.osd_preview.preview_frame as usize).checked_sub(1)?,
            self.osd_speed_factor(),
            video_info.duration.as_secs_f32(),
        )
    }

    /// The time typed under the preview, if the preview still shows the OSD of that moment.
    fn typed_preview_secs(&self) -> Option<f32> {
        let secs = self.osd_preview.typed_secs?;
        let frame_rate = self.video_info.as_ref()?.frame_rate;
        let index = self
            .osd_file
            .as_ref()?
            .frame_index_at(secs + 0.5 / frame_rate, self.osd_speed_factor());
        (index as u32 + 1 == self.osd_preview.preview_frame).then_some(secs)
    }

    /// Show the video at exactly this time in the preview.
    pub fn go_to_video_time(&mut self, secs: f32, ctx: &egui::Context) {
        let (Some(osd_file), Some(video_info)) = (&self.osd_file, &self.video_info) else {
            return;
        };
        let frame_time = 1.0 / video_info.frame_rate;
        let last = (video_info.duration.as_secs_f32() - frame_time).max(0.0);
        let secs = secs.clamp(0.0, last);
        let index = osd_file.frame_index_at(secs + 0.5 * frame_time, self.osd_speed_factor());
        self.osd_preview.preview_frame = index as u32 + 1;
        self.osd_preview.typed_secs = Some(secs);
        self.update_osd_preview(ctx);
    }

    /// Time in the video that represents the frame selected in the preview: the middle of the part in
    /// which it is shown, so it does not depend on exactly where a range starts or stops.
    pub fn preview_video_time(&self) -> Option<f32> {
        if let (Some(secs), Some(video_info)) = (self.typed_preview_secs(), &self.video_info) {
            // The middle of the video frame that starts at this time
            return Some(secs + 0.5 / video_info.frame_rate);
        }
        let (start, end) = self.preview_video_interval()?;
        Some((start + end) / 2.0)
    }

    /// Whether the preview shows what is rendered in the ranges. Not when the mask is edited because
    /// then all the OSD has to be visible.
    fn preview_follows_ranges(&self) -> bool {
        !self.render_ranges.ranges.is_empty() && !self.osd_preview.mask_edit_mode_enabled
    }

    /// The options and what is drawn for the frame in the preview: exactly what is rendered.
    pub fn preview_settings(&self) -> PreviewSettings {
        let mut osd_options = self.osd_options.clone();
        // The mask is edited on the OSD, so it has to be visible then
        if self.osd_preview.mask_edit_mode_enabled {
            osd_options.no_osd = false;
        }
        let whole_video = PreviewSettings {
            osd_options,
            srt_options: self.srt_options.clone(),
            draw_osd: true,
            draw_srt: self.srt_options.items().any(),
        };
        if !self.preview_follows_ranges() {
            return whole_video;
        }
        let Some(video_time) = self.preview_video_time() else {
            return whole_video;
        };
        match self.render_ranges.range_at(video_time) {
            Some((_, range)) => {
                let srt_options = match range.srt_items() {
                    Some(items) => self.srt_options.with_items(items),
                    None => self.srt_options.clone(),
                };
                PreviewSettings {
                    osd_options: match range.hide_options() {
                        Some(hide) => self.osd_options.with_hide_options(hide),
                        None => self.osd_options.clone(),
                    },
                    draw_srt: srt_options.items().any(),
                    srt_options,
                    draw_osd: true,
                }
            }
            // Outside of the ranges the options for the whole video apply
            None if self.render_ranges.mode == RangeRenderMode::WholeVideo => whole_video,
            // This part of the video is not rendered at all
            None => PreviewSettings {
                draw_osd: false,
                draw_srt: false,
                ..whole_video
            },
        }
    }

    /// The time of the previewed frame as text. A typed time keeps its decimals.
    pub fn preview_time_text(&self, secs: f32) -> String {
        let with_hours = self.video_info.as_ref().is_some_and(|v| v.duration.as_secs() >= 3600);
        let fraction = secs - secs.floor();
        if self.typed_preview_secs().is_none() || fraction < 0.005 {
            return format_time(secs, with_hours);
        }
        let decimals = format!("{:.2}", fraction.min(0.99));
        let decimals = decimals.trim_start_matches('0').trim_end_matches('0');
        format!("{}{decimals}", format_time(secs.floor(), with_hours))
    }

    /// Short text under the preview: where the previewed frame is in the video and which range it is in.
    pub fn preview_note(&self) -> Option<String> {
        let (start, _) = self.preview_video_interval()?;
        let video_info = self.video_info.as_ref()?;
        // The preview counts OSD frames, ranges are entered as time or as video frames
        let position = format!(
            "Preview frame {} is at {} (video frame {}).",
            self.osd_preview.preview_frame,
            self.preview_time_text(start),
            (start * video_info.frame_rate).round() as u32
        );
        if !self.preview_follows_ranges() {
            return Some(position);
        }
        let range_note = match self.render_ranges.range_at(self.preview_video_time()?) {
            Some((i, range)) => {
                let hidden = match range.hide_choice {
                    HideChoice::SameAsOsdOptions => "OSD as in the OSD options",
                    HideChoice::Nothing => "nothing hidden",
                    HideChoice::Faa => "FAA mode",
                    HideChoice::Custom => "custom hiding",
                    HideChoice::NoOsd => "no OSD",
                };
                format!("It is in range {}: {hidden}.", i + 1)
            }
            None if self.render_ranges.mode == RangeRenderMode::WholeVideo => {
                "It is outside the ranges: the options for the whole video apply.".into()
            }
            None => "It is outside the ranges: it is not rendered.".into(),
        };
        Some(format!("{position} {range_note}"))
    }

    pub fn render_ranges_options(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let mut changed = false;
        let mut seek_to = None;
        card(ui, "Timeline and render ranges", |ui| {
            {
                let (Some(video_info), Some(_)) = (&self.video_info, &self.osd_file) else {
                    ui.label("Load the video and OSD file to select ranges.");
                    return;
                };
                let duration = video_info.duration.as_secs_f32();
                let fps = video_info.frame_rate;
                let with_hours = duration >= 3600.0;
                let preview_interval = self.preview_video_interval();
                let global_hide = self.osd_options.hide_options();
                let global_srt = self.srt_options.items();
                let output_path = self.video_file.as_ref().map(|path| get_output_video_path(path));

                let render_ranges = &mut self.render_ranges;

                // The video with the ranges on it. Clicking it moves the preview, dragging an edge changes a range.
                let outside_ranges_rendered =
                    render_ranges.ranges.is_empty() || render_ranges.mode == RangeRenderMode::WholeVideo;
                let timeline_output = timeline(
                    ui,
                    &mut render_ranges.ranges,
                    duration,
                    preview_interval.map(|(start, _)| start),
                    outside_ranges_rendered,
                );
                changed |= timeline_output.ranges_changed;
                seek_to = timeline_output.seek_to_secs;
                legend(ui);
                ui.add_space(4.0);

                if render_ranges.ranges.is_empty() {
                    ui.label("No ranges: the settings for the whole video apply to all of it.");
                } else {
                    ui.label("Settings for these parts of the video:");
                }

                let mut remove = None;
                let in_frames = render_ranges.in_frames;
                for (i, range) in render_ranges.ranges.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}.", i + 1));
                            ui.label("Start");
                            changed |= range_field(
                                ui,
                                &mut range.start_secs,
                                &mut range.start_text,
                                in_frames,
                                fps,
                                with_hours,
                            );
                            if ui
                                .add_enabled(preview_interval.is_some(), egui::Button::new("From preview"))
                                .on_hover_text(tooltip_text("Start at the frame selected in the preview."))
                                .clicked()
                            {
                                range.start_secs = preview_interval.map_or(range.start_secs, |(start, _)| start);
                                changed = true;
                            }

                            ui.add_space(12.0);
                            ui.label("Stop");
                            changed |=
                                range_field(ui, &mut range.end_secs, &mut range.end_text, in_frames, fps, with_hours);
                            if ui
                                .add_enabled(preview_interval.is_some(), egui::Button::new("From preview"))
                                .on_hover_text(tooltip_text(
                                    "Stop after the frame selected in the preview, so it is still inside the range. For the last frame that is the end of the video.",
                                ))
                                .clicked()
                            {
                                range.end_secs = preview_interval.map_or(range.end_secs, |(_, end)| end);
                                changed = true;
                            }

                            ui.add_space(12.0);
                            if ui.button("Remove").clicked() {
                                remove = Some(i);
                                changed = true;
                            }
                        });

                        // What is hidden in this range
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(22.0);
                            ui.label("Hide");
                            let previous_choice = range.hide_choice;
                            egui::ComboBox::from_id_source("hide_choice")
                                .selected_text(range.hide_choice.label())
                                .show_ui(ui, |ui| {
                                    for choice in HideChoice::ALL {
                                        ui.selectable_value(&mut range.hide_choice, choice, choice.label())
                                            .on_hover_text(tooltip_text(choice.tooltip()));
                                    }
                                });
                            if range.hide_choice != previous_choice {
                                changed = true;
                                if range.hide_choice == HideChoice::Custom {
                                    // Start from what was hidden in this range
                                    range.custom_hide = match previous_choice {
                                        HideChoice::SameAsOsdOptions => global_hide,
                                        HideChoice::Nothing => HideOptions::NOTHING,
                                        HideChoice::Faa => HideOptions::ALL,
                                        HideChoice::Custom => range.custom_hide,
                                        HideChoice::NoOsd => HideOptions::NOTHING,
                                    };
                                    // Custom always shows the OSD, also when the whole video has none
                                    range.custom_hide.no_osd = false;
                                }
                            }

                            if range.hide_choice == HideChoice::Custom {
                                ui.add_space(8.0);
                                ui.label("Flight:");
                                changed |= ui.add(toggle(&mut range.custom_hide.gps, "GPS")).changed();
                                changed |= ui.add(toggle(&mut range.custom_hide.altitude, "Altitude")).changed();
                                changed |= ui
                                    .add(toggle(&mut range.custom_hide.home_distance, "Home distance"))
                                    .changed();
                                ui.add_space(8.0);
                                ui.label("Stats:");
                                changed |= ui.add(toggle(&mut range.custom_hide.stats_altitude, "Altitude")).changed();
                                changed |= ui
                                    .add(toggle(&mut range.custom_hide.stats_home_distance, "Home distance"))
                                    .changed();
                            }
                        });

                        // Which SRT data is shown in this range
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(22.0);
                            ui.label("SRT");
                            let previous_choice = range.srt_choice;
                            egui::ComboBox::from_id_source("srt_choice")
                                .selected_text(range.srt_choice.label())
                                .show_ui(ui, |ui| {
                                    for choice in SrtChoice::ALL {
                                        ui.selectable_value(&mut range.srt_choice, choice, choice.label())
                                            .on_hover_text(tooltip_text(choice.tooltip()));
                                    }
                                });
                            if range.srt_choice != previous_choice {
                                changed = true;
                                if range.srt_choice == SrtChoice::Custom {
                                    // Start from what was shown in this range
                                    range.custom_srt = match previous_choice {
                                        SrtChoice::SameAsSrtOptions => global_srt,
                                        SrtChoice::NoData => SrtItems::NONE,
                                        SrtChoice::AllData => SrtItems::ALL,
                                        SrtChoice::Custom => range.custom_srt,
                                    };
                                }
                            }

                            if range.srt_choice == SrtChoice::Custom {
                                ui.add_space(8.0);
                                let items = &mut range.custom_srt;
                                changed |= ui.add(toggle(&mut items.time, "Time")).changed();
                                changed |= ui.add(toggle(&mut items.sbat, "SBat")).changed();
                                changed |= ui.add(toggle(&mut items.gbat, "GBat")).changed();
                                changed |= ui.add(toggle(&mut items.signal, "Signal")).changed();
                                changed |= ui.add(toggle(&mut items.latency, "Latency")).changed();
                                changed |= ui.add(toggle(&mut items.bitrate, "Bitrate")).changed();
                                changed |= ui.add(toggle(&mut items.distance, "Distance")).changed();
                            }
                        });
                        ui.add_space(4.0);
                    });
                }
                if let Some(i) = remove {
                    render_ranges.ranges.remove(i);
                }

                ui.horizontal(|ui| {
                    if ui.button("Add range").clicked() {
                        let start = render_ranges
                            .ranges
                            .iter()
                            .map(|range| range.end_secs)
                            .fold(0.0, f32::max)
                            .min(duration);
                        render_ranges.ranges.push(RangeInput::new(start, duration));
                        changed = true;
                    }
                    ui.add_space(12.0);
                    ui.label("Enter start and stop as");
                    ui.radio_value(&mut render_ranges.in_frames, false, "time")
                        .on_hover_text(tooltip_text(
                            "Minutes and seconds (m:ss), or hours, minutes and seconds (h:mm:ss) for long videos.",
                        ));
                    ui.radio_value(&mut render_ranges.in_frames, true, "video frame number")
                        .on_hover_text(tooltip_text(
                            "Frame number of the video, counted from 0. This is not the frame number of the preview, which counts OSD frames.",
                        ));
                });

                if render_ranges.ranges.is_empty() {
                    return;
                }

                ui.add_space(4.0);
                ui.label("Render");
                changed |= ui
                    .radio_value(
                        &mut render_ranges.mode,
                        RangeRenderMode::WholeVideo,
                        "the whole video (outside the ranges the options for the whole video apply)",
                    )
                    .changed();
                changed |= ui
                    .radio_value(
                        &mut render_ranges.mode,
                        RangeRenderMode::RangesJoined,
                        "only the ranges, joined into one file",
                    )
                    .changed();
                if render_ranges.ranges.len() >= 2 {
                    changed |= ui
                        .radio_value(
                            &mut render_ranges.mode,
                            RangeRenderMode::RangesSeparate,
                            "only the ranges, every range as a separate clip (_01, _02, ...)",
                        )
                        .changed();
                }

                match render_ranges.validate(duration) {
                    Err(error) => {
                        ui.label(RichText::new(error).color(Color32::RED));
                    }
                    Ok(()) => {
                        if let Some(output_path) = output_path {
                            let plan = RenderPlan::new(
                                &output_path,
                                duration,
                                &render_ranges.osd_ranges(),
                                render_ranges.mode,
                            );
                            let names: Vec<String> = plan
                                .jobs
                                .iter()
                                .filter_map(|job| job.output.file_name().map(|n| n.to_string_lossy().into_owned()))
                                .collect();
                            let summary = match names.as_slice() {
                                [] => String::new(),
                                [only] => only.clone(),
                                [first, .., last] => format!("{first} ... {last}"),
                            };
                            ui.label(format!("Output: {summary}"));
                        }
                    }
                }
            }
        });

        if let Some(video_secs) = seek_to {
            // Move the preview to the clicked time. This also updates the preview.
            self.seek_preview_to(video_secs, ctx);
        } else if changed {
            // The preview shows what is rendered in the range of the previewed frame
            self.update_osd_preview(ctx);
        }
    }

    /// Select the preview frame that is shown at this time of the video.
    fn seek_preview_to(&mut self, video_secs: f32, ctx: &egui::Context) {
        let Some(osd_file) = &self.osd_file else {
            return;
        };
        let index = osd_file.frame_index_at(video_secs, self.osd_speed_factor());
        self.set_preview_frame(index as u32 + 1, ctx);
    }
}

/// Text field for a time (`m:ss`) or a number field for a video frame number. Returns whether the value changed.
fn range_field(ui: &mut Ui, secs: &mut f32, text: &mut String, in_frames: bool, fps: f32, with_hours: bool) -> bool {
    if in_frames {
        let mut frame = (*secs * fps).round().max(0.0) as u32;
        if ui.add(DragValue::new(&mut frame).speed(1.0)).changed() {
            *secs = frame as f32 / fps;
            return true;
        }
    } else {
        let width = if with_hours { 70.0 } else { 52.0 };
        let response = ui.add(TextEdit::singleline(text).desired_width(width));
        if response.changed() {
            if let Some(parsed) = parse_time(text) {
                *secs = parsed;
                return true;
            }
        } else if !response.has_focus() {
            // Show the current value, which may have been set with "From preview"
            *text = format_time(*secs, with_hours);
        }
    }
    false
}
