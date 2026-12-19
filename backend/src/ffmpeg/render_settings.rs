use serde::{Deserialize, Serialize};

use crate::ffmpeg::{Codec, Encoder, VideoInfo};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RenderSettings {
    pub encoder: Encoder,
    pub selected_encoder_idx: usize,
    pub show_undetected_encoders: bool,
    pub bitrate_mbps: u32,
    pub upscale: bool,
    pub use_chroma_key: bool,
    pub chroma_key: [f32; 3],
    /// Render with the codec, resolution, frame rate and bitrate of the input video.
    #[serde(default)]
    pub match_source: bool,
}

impl RenderSettings {
    /// Target video bitrate in kbit/s for rendering `video_info`.
    pub fn bitrate_kbps(&self, video_info: &VideoInfo) -> u32 {
        if self.match_source {
            (video_info.bitrate / 1000).max(1)
        } else {
            self.bitrate_mbps * 1000
        }
    }

    /// Whether the output is scaled up to 1440p. Never the case when matching the source.
    pub fn upscale_enabled(&self) -> bool {
        self.upscale && !self.match_source
    }

    /// The settings to actually render `video_info` with. When matching the source this swaps in an
    /// encoder with the codec of the input video if the selected one has a different codec.
    pub fn for_video(&self, video_info: &VideoInfo, encoders: &[Encoder]) -> Self {
        let mut settings = self.clone();
        if self.match_source {
            if let Some(codec) = &video_info.codec {
                if let Some(encoder) = Encoder::matching_codec(&self.encoder, codec, encoders) {
                    settings.encoder = encoder;
                }
            }
        }
        settings
    }
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            encoder: Encoder {
                name: "libx264".to_string(),
                codec: Codec::H264,
                hardware: false,
                detected: false,
                extra_args: Vec::new(),
            },
            selected_encoder_idx: 0,
            show_undetected_encoders: false,
            bitrate_mbps: 40,
            upscale: false,
            use_chroma_key: false,
            chroma_key: [1.0 / 255.0, 177.0 / 255.0, 64.0 / 255.0],
            match_source: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn enc(name: &str, codec: Codec, hardware: bool, detected: bool) -> Encoder {
        Encoder {
            name: name.to_string(),
            codec,
            hardware,
            detected,
            extra_args: Vec::new(),
        }
    }

    fn all_encoders() -> Vec<Encoder> {
        vec![
            enc("libx264", Codec::H264, false, true),
            enc("libx265", Codec::H265, false, true),
            enc("h264_amf", Codec::H264, true, false),
            enc("h264_nvenc", Codec::H264, true, true),
            enc("hevc_amf", Codec::H265, true, false),
            enc("hevc_nvenc", Codec::H265, true, true),
            enc("hevc_qsv", Codec::H265, true, true),
        ]
    }

    fn video(codec: Option<Codec>, bitrate: u32) -> VideoInfo {
        VideoInfo {
            width: 1280,
            height: 720,
            frame_rate: 59.88,
            bitrate,
            duration: Duration::from_secs(217),
            total_frames: 12994,
            codec,
        }
    }

    #[test]
    fn bitrate_follows_source_only_when_matching() {
        let mut settings = RenderSettings::default();
        let info = video(Some(Codec::H264), 40_680_123);
        assert_eq!(settings.bitrate_kbps(&info), 40_000);
        settings.match_source = true;
        assert_eq!(settings.bitrate_kbps(&info), 40_680);
    }

    #[test]
    fn upscale_is_ignored_when_matching_source() {
        let mut settings = RenderSettings {
            upscale: true,
            ..Default::default()
        };
        assert!(settings.upscale_enabled());
        settings.match_source = true;
        assert!(!settings.upscale_enabled());
    }

    #[test]
    fn encoder_unchanged_without_match_source() {
        let settings = RenderSettings {
            encoder: enc("hevc_nvenc", Codec::H265, true, true),
            ..Default::default()
        };
        let resolved = settings.for_video(&video(Some(Codec::H264), 40_000_000), &all_encoders());
        assert_eq!(resolved.encoder.name, "hevc_nvenc");
    }

    #[test]
    fn keeps_selected_encoder_when_codec_already_matches() {
        let settings = RenderSettings {
            match_source: true,
            encoder: enc("h264_nvenc", Codec::H264, true, true),
            ..Default::default()
        };
        let resolved = settings.for_video(&video(Some(Codec::H264), 40_000_000), &all_encoders());
        assert_eq!(resolved.encoder.name, "h264_nvenc");
    }

    #[test]
    fn switches_to_same_hardware_backend_with_right_codec() {
        let settings = RenderSettings {
            match_source: true,
            encoder: enc("hevc_nvenc", Codec::H265, true, true),
            ..Default::default()
        };
        let resolved = settings.for_video(&video(Some(Codec::H264), 40_000_000), &all_encoders());
        assert_eq!(resolved.encoder.name, "h264_nvenc");
    }

    #[test]
    fn falls_back_to_any_hardware_then_software() {
        // qsv has no H.264 encoder available -> any detected hardware H.264 encoder
        let settings = RenderSettings {
            match_source: true,
            encoder: enc("hevc_qsv", Codec::H265, true, true),
            ..Default::default()
        };
        let resolved = settings.for_video(&video(Some(Codec::H264), 1), &all_encoders());
        assert_eq!(resolved.encoder.name, "h264_nvenc");

        // software encoder selected -> software encoder of the other codec
        let settings = RenderSettings {
            match_source: true,
            encoder: enc("libx264", Codec::H264, false, true),
            ..Default::default()
        };
        let resolved = settings.for_video(&video(Some(Codec::H265), 1), &all_encoders());
        assert_eq!(resolved.encoder.name, "libx265");
    }

    #[test]
    fn unknown_source_codec_or_no_candidate_keeps_selection() {
        let settings = RenderSettings {
            match_source: true,
            encoder: enc("hevc_nvenc", Codec::H265, true, true),
            ..Default::default()
        };
        assert_eq!(
            settings.for_video(&video(None, 1), &all_encoders()).encoder.name,
            "hevc_nvenc"
        );
        let only_h265 = vec![enc("libx265", Codec::H265, false, true)];
        assert_eq!(
            settings
                .for_video(&video(Some(Codec::H264), 1), &only_h265)
                .encoder
                .name,
            "hevc_nvenc"
        );
    }
}
