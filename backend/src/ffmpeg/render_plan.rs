//! Which parts of the video are rendered, with or without OSD, and into which output files.
//!
//! A render is split into *jobs* (one output file each) that consist of *windows*: a part of the
//! input video that is decoded and either gets the OSD (and SRT data) drawn on it or is just copied.

use std::path::{Path, PathBuf};

use crate::{osd::HideOptions, srt::SrtItems};

const TOLERANCE_SECS: f32 = 0.001;

/// A part of the video that gets its own hide options and SRT data.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OsdRange {
    pub start_secs: f32,
    pub end_secs: f32,
    /// What is hidden in the OSD in this range. `None` is what is selected in the OSD options.
    pub hide: Option<HideOptions>,
    /// Which SRT data is shown in this range. `None` is what is selected in the SRT options.
    pub srt: Option<SrtItems>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeRenderMode {
    /// The whole video is rendered. Outside of the ranges the options for the whole video apply.
    #[default]
    WholeVideo,
    /// Only the ranges are rendered, joined together in one file.
    RangesJoined,
    /// Only the ranges are rendered, every range in its own file.
    RangesSeparate,
}

/// A continuous part of the input video.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderWindow {
    pub start_secs: f32,
    /// `None` is until the end of the video.
    pub end_secs: Option<f32>,
    /// What is hidden in the OSD. `None` is what is selected in the OSD options.
    pub hide: Option<HideOptions>,
    /// Which SRT data is shown. `None` is what is selected in the SRT options.
    pub srt: Option<SrtItems>,
}

impl RenderWindow {
    pub fn duration_secs(&self, video_duration_secs: f32) -> f32 {
        (self.end_secs.unwrap_or(video_duration_secs) - self.start_secs).max(0.0)
    }
}

/// One output file.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderJob {
    pub output: PathBuf,
    pub windows: Vec<RenderWindow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderPlan {
    pub jobs: Vec<RenderJob>,
}

impl RenderPlan {
    /// `output` is the file name of a single output file, for separate clips `_01`, `_02`, ... is added to it.
    pub fn new(output: &Path, video_duration_secs: f32, ranges: &[OsdRange], mode: RangeRenderMode) -> Self {
        let mut ranges = ranges.to_vec();
        ranges.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));

        // A part of the video for which the options for the whole video apply
        let default_window = |start_secs: f32, end_secs: Option<f32>| RenderWindow {
            start_secs,
            end_secs,
            hide: None,
            srt: None,
        };
        let range_window = |range: &OsdRange| RenderWindow {
            start_secs: range.start_secs,
            end_secs: Some(range.end_secs),
            hide: range.hide,
            srt: range.srt,
        };

        if ranges.is_empty() {
            return Self {
                jobs: vec![RenderJob {
                    output: output.to_path_buf(),
                    windows: vec![default_window(0.0, None)],
                }],
            };
        }

        match mode {
            RangeRenderMode::WholeVideo => {
                let mut windows = Vec::new();
                let mut cursor = 0.0;
                for range in &ranges {
                    if range.start_secs > cursor + TOLERANCE_SECS {
                        windows.push(default_window(cursor, Some(range.start_secs)));
                    }
                    windows.push(range_window(range));
                    cursor = range.end_secs;
                }
                if cursor < video_duration_secs - TOLERANCE_SECS {
                    windows.push(default_window(cursor, None));
                }
                Self {
                    jobs: vec![RenderJob {
                        output: output.to_path_buf(),
                        windows,
                    }],
                }
            }
            RangeRenderMode::RangesJoined => Self {
                jobs: vec![RenderJob {
                    output: output.to_path_buf(),
                    windows: ranges.iter().map(range_window).collect(),
                }],
            },
            RangeRenderMode::RangesSeparate if ranges.len() == 1 => Self {
                jobs: vec![RenderJob {
                    output: output.to_path_buf(),
                    windows: vec![range_window(&ranges[0])],
                }],
            },
            RangeRenderMode::RangesSeparate => Self {
                jobs: ranges
                    .iter()
                    .enumerate()
                    .map(|(i, range)| RenderJob {
                        output: numbered_output(output, i + 1),
                        windows: vec![range_window(range)],
                    })
                    .collect(),
            },
        }
    }

    /// Number of video frames that will be rendered, used for the progress.
    pub fn total_frames(&self, video_duration_secs: f32, frame_rate: f32) -> u32 {
        let secs: f32 = self
            .jobs
            .iter()
            .flat_map(|job| &job.windows)
            .map(|window| window.duration_secs(video_duration_secs))
            .sum();
        ((secs * frame_rate).round() as u32).max(1)
    }
}

/// `video_with_osd.mp4` -> `video_with_osd_01.mp4`
pub fn numbered_output(output: &Path, number: usize) -> PathBuf {
    let stem = output.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default();
    let extension = output.extension().map(|e| e.to_string_lossy()).unwrap_or("mp4".into());
    output.with_file_name(format!("{stem}_{number:02}.{extension}"))
}

/// Check the ranges the user entered. Ranges may be entered in any order.
pub fn validate_ranges(ranges: &[OsdRange], video_duration_secs: f32) -> Result<(), String> {
    for (i, range) in ranges.iter().enumerate() {
        let n = i + 1;
        if range.end_secs <= range.start_secs + TOLERANCE_SECS {
            return Err(format!("Range {n}: the stop must be after the start"));
        }
        if range.start_secs < 0.0 || range.end_secs > video_duration_secs + 1.0 {
            return Err(format!(
                "Range {n}: outside of the video ({})",
                format_time(video_duration_secs, video_duration_secs >= 3600.0)
            ));
        }
    }
    let mut sorted: Vec<(usize, &OsdRange)> = ranges.iter().enumerate().collect();
    sorted.sort_by(|a, b| a.1.start_secs.total_cmp(&b.1.start_secs));
    for pair in sorted.windows(2) {
        if pair[1].1.start_secs < pair[0].1.end_secs - TOLERANCE_SECS {
            return Err(format!("Ranges {} and {} overlap", pair[0].0 + 1, pair[1].0 + 1));
        }
    }
    Ok(())
}

/// `m:ss`, or `h:mm:ss` for long videos. Rounded to whole seconds.
pub fn format_time(secs: f32, with_hours: bool) -> String {
    let total = secs.max(0.0).round() as u32;
    if with_hours {
        format!("{}:{:02}:{:02}", total / 3600, (total / 60) % 60, total % 60)
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

/// Parse `ss`, `m:ss` or `h:mm:ss`.
pub fn parse_time(text: &str) -> Option<f32> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut secs = 0.0;
    for part in &parts {
        let value: f32 = part.trim().parse().ok()?;
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        secs = secs * 60.0 + value;
    }
    Some(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(start: f32, end: f32) -> OsdRange {
        OsdRange {
            start_secs: start,
            end_secs: end,
            hide: None,
            srt: None,
        }
    }

    fn window(start: f32, end: Option<f32>) -> RenderWindow {
        RenderWindow {
            start_secs: start,
            end_secs: end,
            hide: None,
            srt: None,
        }
    }

    const OUT: &str = "/videos/AvatarG0001_with_osd.mp4";
    const DURATION: f32 = 217.0;

    #[test]
    fn no_ranges_renders_the_whole_video_with_the_options_for_the_whole_video() {
        for mode in [
            RangeRenderMode::WholeVideo,
            RangeRenderMode::RangesJoined,
            RangeRenderMode::RangesSeparate,
        ] {
            let plan = RenderPlan::new(Path::new(OUT), DURATION, &[], mode);
            assert_eq!(plan.jobs.len(), 1);
            assert_eq!(plan.jobs[0].output, PathBuf::from(OUT));
            assert_eq!(plan.jobs[0].windows, vec![window(0.0, None)]);
        }
    }

    #[test]
    fn whole_video_uses_the_options_for_the_whole_video_outside_the_ranges() {
        let altitude = HideOptions {
            altitude: true,
            ..HideOptions::NOTHING
        };
        let no_srt = SrtItems::NONE;
        let ranges = [
            OsdRange {
                hide: Some(altitude),
                srt: Some(no_srt),
                ..range(10.0, 130.0)
            },
            range(150.0, 197.0),
        ];
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::WholeVideo);
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(
            plan.jobs[0].windows,
            vec![
                window(0.0, Some(10.0)),
                RenderWindow {
                    hide: Some(altitude),
                    srt: Some(no_srt),
                    ..window(10.0, Some(130.0))
                },
                window(130.0, Some(150.0)),
                window(150.0, Some(197.0)),
                window(197.0, None),
            ]
        );
        assert_eq!(plan.total_frames(DURATION, 60.0), (217.0_f32 * 60.0) as u32);
    }

    #[test]
    fn whole_video_without_gaps_at_the_start_and_end() {
        let ranges = [range(0.0, 100.0), range(100.0, 217.0)];
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::WholeVideo);
        assert_eq!(
            plan.jobs[0].windows,
            vec![window(0.0, Some(100.0)), window(100.0, Some(217.0))]
        );
    }

    #[test]
    fn joined_ranges_are_one_file_without_the_gaps() {
        let ranges = [range(10.0, 20.0), range(50.0, 80.0)];
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::RangesJoined);
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(
            plan.jobs[0].windows,
            vec![window(10.0, Some(20.0)), window(50.0, Some(80.0))]
        );
        assert_eq!(plan.total_frames(DURATION, 60.0), 2400);
    }

    #[test]
    fn separate_clips_are_numbered() {
        let ranges = [range(50.0, 80.0), range(10.0, 20.0)]; // entered out of order
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::RangesSeparate);
        assert_eq!(plan.jobs.len(), 2);
        assert_eq!(
            plan.jobs[0].output,
            PathBuf::from("/videos/AvatarG0001_with_osd_01.mp4")
        );
        assert_eq!(
            plan.jobs[1].output,
            PathBuf::from("/videos/AvatarG0001_with_osd_02.mp4")
        );
        assert_eq!(plan.jobs[0].windows, vec![window(10.0, Some(20.0))]);
        assert_eq!(plan.jobs[1].windows, vec![window(50.0, Some(80.0))]);
    }

    #[test]
    fn one_range_as_separate_clip_keeps_the_plain_name() {
        let plan = RenderPlan::new(
            Path::new(OUT),
            DURATION,
            &[range(10.0, 20.0)],
            RangeRenderMode::RangesSeparate,
        );
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.jobs[0].output, PathBuf::from(OUT));
    }

    #[test]
    fn every_range_keeps_its_own_hide_options_and_srt_items() {
        let altitude = HideOptions {
            altitude: true,
            ..HideOptions::NOTHING
        };
        let gps = HideOptions {
            gps: true,
            ..HideOptions::NOTHING
        };
        let latency = SrtItems {
            latency: true,
            ..SrtItems::NONE
        };
        let ranges = [
            OsdRange {
                hide: Some(HideOptions::NOTHING),
                srt: Some(SrtItems::ALL),
                ..range(10.0, 20.0)
            },
            OsdRange {
                hide: Some(altitude),
                srt: Some(SrtItems::NONE),
                ..range(30.0, 40.0)
            },
            OsdRange {
                hide: Some(gps),
                srt: Some(latency),
                ..range(50.0, 60.0)
            },
            range(70.0, 80.0), // follows the options for the whole video
        ];
        let settings_of = |plan: &RenderPlan| -> Vec<(Option<HideOptions>, Option<SrtItems>)> {
            plan.jobs
                .iter()
                .flat_map(|job| &job.windows)
                .filter(|window| {
                    window.hide.is_some() || window.srt.is_some() || (70.0..80.0).contains(&window.start_secs)
                })
                .map(|window| (window.hide, window.srt))
                .collect()
        };
        let expected = vec![
            (Some(HideOptions::NOTHING), Some(SrtItems::ALL)),
            (Some(altitude), Some(SrtItems::NONE)),
            (Some(gps), Some(latency)),
            (None, None),
        ];
        for mode in [
            RangeRenderMode::WholeVideo,
            RangeRenderMode::RangesJoined,
            RangeRenderMode::RangesSeparate,
        ] {
            let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, mode);
            assert_eq!(settings_of(&plan), expected, "{mode:?}");
        }
        // the parts between the ranges follow the options for the whole video
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::WholeVideo);
        let gaps: Vec<_> = plan.jobs[0]
            .windows
            .iter()
            .filter(|w| ![10.0, 30.0, 50.0, 70.0].contains(&w.start_secs))
            .collect();
        assert_eq!(gaps.len(), 5);
        assert!(gaps.iter().all(|w| w.hide.is_none() && w.srt.is_none()));
    }

    #[test]
    fn validation_catches_bad_ranges() {
        assert!(validate_ranges(&[range(10.0, 20.0), range(20.0, 30.0)], DURATION).is_ok());
        assert!(validate_ranges(&[range(20.0, 10.0)], DURATION).is_err());
        assert!(validate_ranges(&[range(10.0, 10.0)], DURATION).is_err());
        assert!(validate_ranges(&[range(200.0, 300.0)], DURATION).is_err());
        let overlap = validate_ranges(&[range(50.0, 80.0), range(10.0, 60.0)], DURATION).unwrap_err();
        assert_eq!(overlap, "Ranges 2 and 1 overlap");
    }

    #[test]
    fn time_formatting_and_parsing() {
        assert_eq!(format_time(0.0, false), "0:00");
        assert_eq!(format_time(130.4, false), "2:10");
        assert_eq!(format_time(3725.0, true), "1:02:05");
        assert_eq!(parse_time("45"), Some(45.0));
        assert_eq!(parse_time("2:10"), Some(130.0));
        assert_eq!(parse_time("1:02:05"), Some(3725.0));
        assert_eq!(parse_time(" 2 : 10 "), Some(130.0));
        assert_eq!(parse_time(""), None);
        assert_eq!(parse_time("a:10"), None);
        assert_eq!(parse_time("1:2:3:4"), None);
        assert_eq!(parse_time("-5"), None);
    }
}
