//! Which parts of the video are rendered, with or without OSD, and into which output files.
//!
//! A render is split into *jobs* (one output file each) that consist of *windows*: a part of the
//! input video that is decoded and either gets the OSD (and SRT data) drawn on it or is just copied.

use std::path::{Path, PathBuf};

use crate::osd::HideOptions;

const TOLERANCE_SECS: f32 = 0.001;

/// A part of the video where the OSD is rendered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OsdRange {
    pub start_secs: f32,
    pub end_secs: f32,
    /// Draw the SRT data in this range too (when it is enabled in the SRT options).
    pub include_srt: bool,
    /// What is hidden in this range. `None` is what is selected in the OSD options.
    pub hide: Option<HideOptions>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeRenderMode {
    /// The whole video is rendered, the OSD is only drawn inside the ranges.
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
    pub osd: bool,
    pub srt: bool,
    /// What is hidden in the OSD. `None` is what is selected in the OSD options.
    pub hide: Option<HideOptions>,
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

        if ranges.is_empty() {
            return Self {
                jobs: vec![RenderJob {
                    output: output.to_path_buf(),
                    windows: vec![RenderWindow {
                        start_secs: 0.0,
                        end_secs: None,
                        osd: true,
                        srt: true,
                        hide: None,
                    }],
                }],
            };
        }

        let range_window = |range: &OsdRange| RenderWindow {
            start_secs: range.start_secs,
            end_secs: Some(range.end_secs),
            osd: true,
            srt: range.include_srt,
            hide: range.hide,
        };

        match mode {
            RangeRenderMode::WholeVideo => {
                let mut windows = Vec::new();
                let mut cursor = 0.0;
                for range in &ranges {
                    if range.start_secs > cursor + TOLERANCE_SECS {
                        windows.push(RenderWindow {
                            start_secs: cursor,
                            end_secs: Some(range.start_secs),
                            osd: false,
                            srt: false,
                            hide: None,
                        });
                    }
                    windows.push(range_window(range));
                    cursor = range.end_secs;
                }
                if cursor < video_duration_secs - TOLERANCE_SECS {
                    windows.push(RenderWindow {
                        start_secs: cursor,
                        end_secs: None,
                        osd: false,
                        srt: false,
                        hide: None,
                    });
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

    fn range(start: f32, end: f32, srt: bool) -> OsdRange {
        OsdRange {
            start_secs: start,
            end_secs: end,
            include_srt: srt,
            hide: None,
        }
    }

    fn window(start: f32, end: Option<f32>, osd: bool, srt: bool) -> RenderWindow {
        RenderWindow {
            start_secs: start,
            end_secs: end,
            osd,
            srt,
            hide: None,
        }
    }

    const OUT: &str = "/videos/AvatarG0001_with_osd.mp4";
    const DURATION: f32 = 217.0;

    #[test]
    fn no_ranges_renders_the_whole_video_with_osd() {
        for mode in [
            RangeRenderMode::WholeVideo,
            RangeRenderMode::RangesJoined,
            RangeRenderMode::RangesSeparate,
        ] {
            let plan = RenderPlan::new(Path::new(OUT), DURATION, &[], mode);
            assert_eq!(plan.jobs.len(), 1);
            assert_eq!(plan.jobs[0].output, PathBuf::from(OUT));
            assert_eq!(plan.jobs[0].windows, vec![window(0.0, None, true, true)]);
        }
    }

    #[test]
    fn whole_video_has_osd_only_inside_the_ranges() {
        // first 10 s without OSD, then 2 min with OSD, then a gap and another range, then 20 s without
        let ranges = [range(10.0, 130.0, true), range(150.0, 197.0, false)];
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::WholeVideo);
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(
            plan.jobs[0].windows,
            vec![
                window(0.0, Some(10.0), false, false),
                window(10.0, Some(130.0), true, true),
                window(130.0, Some(150.0), false, false),
                window(150.0, Some(197.0), true, false),
                window(197.0, None, false, false),
            ]
        );
        assert_eq!(plan.total_frames(DURATION, 60.0), (217.0_f32 * 60.0) as u32);
    }

    #[test]
    fn whole_video_without_gaps_at_the_start_and_end() {
        let ranges = [range(0.0, 100.0, true), range(100.0, 217.0, true)];
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::WholeVideo);
        assert_eq!(
            plan.jobs[0].windows,
            vec![
                window(0.0, Some(100.0), true, true),
                window(100.0, Some(217.0), true, true)
            ]
        );
    }

    #[test]
    fn joined_ranges_are_one_file_without_the_gaps() {
        let ranges = [range(10.0, 20.0, true), range(50.0, 80.0, false)];
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::RangesJoined);
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(
            plan.jobs[0].windows,
            vec![
                window(10.0, Some(20.0), true, true),
                window(50.0, Some(80.0), true, false)
            ]
        );
        assert_eq!(plan.total_frames(DURATION, 60.0), 2400);
    }

    #[test]
    fn separate_clips_are_numbered() {
        let ranges = [range(50.0, 80.0, true), range(10.0, 20.0, true)]; // entered out of order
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
        assert_eq!(plan.jobs[0].windows, vec![window(10.0, Some(20.0), true, true)]);
        assert_eq!(plan.jobs[1].windows, vec![window(50.0, Some(80.0), true, true)]);
    }

    #[test]
    fn one_range_as_separate_clip_keeps_the_plain_name() {
        let plan = RenderPlan::new(
            Path::new(OUT),
            DURATION,
            &[range(10.0, 20.0, true)],
            RangeRenderMode::RangesSeparate,
        );
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.jobs[0].output, PathBuf::from(OUT));
    }

    #[test]
    fn every_range_keeps_its_own_hide_options() {
        let altitude = HideOptions {
            altitude: true,
            ..HideOptions::NOTHING
        };
        let gps = HideOptions {
            gps: true,
            ..HideOptions::NOTHING
        };
        let ranges = [
            OsdRange {
                hide: Some(HideOptions::NOTHING),
                ..range(10.0, 20.0, true)
            },
            OsdRange {
                hide: Some(altitude),
                ..range(30.0, 40.0, true)
            },
            OsdRange {
                hide: Some(gps),
                ..range(50.0, 60.0, true)
            },
            range(70.0, 80.0, true), // follows the OSD options
        ];
        let hide_of = |plan: &RenderPlan| -> Vec<Option<HideOptions>> {
            plan.jobs
                .iter()
                .flat_map(|job| &job.windows)
                .filter(|window| window.osd)
                .map(|window| window.hide)
                .collect()
        };
        let expected = vec![Some(HideOptions::NOTHING), Some(altitude), Some(gps), None];
        for mode in [
            RangeRenderMode::WholeVideo,
            RangeRenderMode::RangesJoined,
            RangeRenderMode::RangesSeparate,
        ] {
            let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, mode);
            assert_eq!(hide_of(&plan), expected, "{mode:?}");
        }
        // the gaps never have the OSD, so there is nothing to hide
        let plan = RenderPlan::new(Path::new(OUT), DURATION, &ranges, RangeRenderMode::WholeVideo);
        assert!(plan.jobs[0].windows.iter().filter(|w| !w.osd).all(|w| w.hide.is_none()));
    }

    #[test]
    fn validation_catches_bad_ranges() {
        assert!(validate_ranges(&[range(10.0, 20.0, true), range(20.0, 30.0, true)], DURATION).is_ok());
        assert!(validate_ranges(&[range(20.0, 10.0, true)], DURATION).is_err());
        assert!(validate_ranges(&[range(10.0, 10.0, true)], DURATION).is_err());
        assert!(validate_ranges(&[range(200.0, 300.0, true)], DURATION).is_err());
        let overlap = validate_ranges(&[range(50.0, 80.0, true), range(10.0, 60.0, true)], DURATION).unwrap_err();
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
