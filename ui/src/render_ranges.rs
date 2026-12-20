use backend::ffmpeg::{format_time, parse_time, validate_ranges, OsdRange, RangeRenderMode, RenderPlan};
use egui::{CollapsingHeader, Color32, DragValue, RichText, TextEdit, Ui};

use crate::{
    util::{get_output_video_path, tooltip_text},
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

pub struct RangeInput {
    pub start_secs: f32,
    pub end_secs: f32,
    pub include_srt: bool,
    start_text: String,
    end_text: String,
}

impl RangeInput {
    fn new(start_secs: f32, end_secs: f32) -> Self {
        Self {
            start_secs,
            end_secs,
            include_srt: true,
            start_text: String::new(),
            end_text: String::new(),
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
                include_srt: range.include_srt,
            })
            .collect()
    }

    pub fn validate(&self, video_duration_secs: f32) -> Result<(), String> {
        validate_ranges(&self.osd_ranges(), video_duration_secs)
    }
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

    pub fn render_ranges_options(&mut self, ui: &mut Ui) {
        CollapsingHeader::new(RichText::new("Render Ranges").heading())
            .default_open(false)
            .show_unindented(ui, |ui| {
                let (Some(video_info), Some(osd_file)) = (&self.video_info, &self.osd_file) else {
                    ui.label("Load the video and OSD file to select ranges.");
                    return;
                };
                let duration = video_info.duration.as_secs_f32();
                let fps = video_info.frame_rate;
                let with_hours = duration >= 3600.0;
                let preview_time = osd_file
                    .frames
                    .get((self.osd_preview.preview_frame as usize).saturating_sub(1))
                    .map(|frame| frame.time_millis as f32 / 1000.0 * self.osd_speed_factor());
                let output_path = self.video_file.as_ref().map(|path| get_output_video_path(path));

                let render_ranges = &mut self.render_ranges;

                if render_ranges.ranges.is_empty() {
                    ui.label("No ranges: the whole video is rendered with the OSD.");
                } else {
                    ui.label("The OSD is rendered in these parts of the video:");
                }

                let mut remove = None;
                let in_frames = render_ranges.in_frames;
                for (i, range) in render_ranges.ranges.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}.", i + 1));
                            ui.label("Start");
                            range_field(
                                ui,
                                &mut range.start_secs,
                                &mut range.start_text,
                                in_frames,
                                fps,
                                with_hours,
                            );
                            if ui
                                .add_enabled(preview_time.is_some(), egui::Button::new("From preview"))
                                .on_hover_text(tooltip_text("Use the time of the frame selected in the preview."))
                                .clicked()
                            {
                                range.start_secs = preview_time.unwrap_or(range.start_secs);
                            }

                            ui.add_space(12.0);
                            ui.label("Stop");
                            range_field(ui, &mut range.end_secs, &mut range.end_text, in_frames, fps, with_hours);
                            if ui
                                .add_enabled(preview_time.is_some(), egui::Button::new("From preview"))
                                .on_hover_text(tooltip_text("Use the time of the frame selected in the preview."))
                                .clicked()
                            {
                                range.end_secs = preview_time.unwrap_or(range.end_secs);
                            }

                            ui.add_space(12.0);
                            ui.checkbox(&mut range.include_srt, "SRT data")
                                .on_hover_text(tooltip_text(
                                    "Also draw the SRT data in this range (when it is enabled under SRT Options).",
                                ));
                            if ui.button("Remove").clicked() {
                                remove = Some(i);
                            }
                        });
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
                    }
                    ui.add_space(12.0);
                    ui.label("Enter start and stop as");
                    ui.radio_value(&mut render_ranges.in_frames, false, "time")
                        .on_hover_text(tooltip_text(
                            "Minutes and seconds (m:ss), or hours, minutes and seconds (h:mm:ss) for long videos.",
                        ));
                    ui.radio_value(&mut render_ranges.in_frames, true, "frame number")
                        .on_hover_text(tooltip_text("Frame number of the video, counted from 0."));
                });

                if render_ranges.ranges.is_empty() {
                    return;
                }

                ui.add_space(4.0);
                ui.label("Render");
                ui.radio_value(
                    &mut render_ranges.mode,
                    RangeRenderMode::WholeVideo,
                    "the whole video, with the OSD only inside the ranges",
                );
                ui.radio_value(
                    &mut render_ranges.mode,
                    RangeRenderMode::RangesJoined,
                    "only the ranges, joined into one file",
                );
                if render_ranges.ranges.len() >= 2 {
                    ui.radio_value(
                        &mut render_ranges.mode,
                        RangeRenderMode::RangesSeparate,
                        "only the ranges, every range as a separate clip (_01, _02, ...)",
                    );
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
            });
    }
}

/// Text field for a time (`m:ss`) or a number field for a video frame number.
fn range_field(ui: &mut Ui, secs: &mut f32, text: &mut String, in_frames: bool, fps: f32, with_hours: bool) {
    if in_frames {
        let mut frame = (*secs * fps).round().max(0.0) as u32;
        if ui.add(DragValue::new(&mut frame).speed(1.0)).changed() {
            *secs = frame as f32 / fps;
        }
    } else {
        let width = if with_hours { 70.0 } else { 52.0 };
        let response = ui.add(TextEdit::singleline(text).desired_width(width));
        if response.changed() {
            if let Some(parsed) = parse_time(text) {
                *secs = parsed;
            }
        } else if !response.has_focus() {
            // Show the current value, which may have been set with "From preview"
            *text = format_time(*secs, with_hours);
        }
    }
}
