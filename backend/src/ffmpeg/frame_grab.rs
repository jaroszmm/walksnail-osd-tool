//! Reads single frames of the input video for the preview.

use std::{
    path::Path,
    process::{Command, Stdio},
};

use image::RgbaImage;

/// Where FFmpeg has to seek to so that its first frame is the one shown at `video_time_secs`.
/// Times past the end give the last frames of the video.
pub fn seek_time_secs(video_time_secs: f32, frame_rate: f32, duration_secs: f32) -> f32 {
    let last_frame = (duration_secs * frame_rate - 2.0).max(0.0).floor();
    let frame = (video_time_secs * frame_rate + 0.001).floor().clamp(0.0, last_frame);
    // FFmpeg returns the first frame at or after this time, so aim between two frames
    ((frame - 0.5) / frame_rate).max(0.0)
}

/// One frame of the video, scaled to `width` x `height`.
pub fn grab_frame(
    ffmpeg_path: &Path,
    video: &Path,
    seek_secs: f32,
    width: u32,
    height: u32,
) -> Result<RgbaImage, String> {
    let mut command = Command::new(ffmpeg_path);
    command
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(["-ss", &format!("{seek_secs:.4}")])
        .arg("-i")
        .arg(video)
        .args(["-an", "-sn", "-frames:v", "1"])
        .args(["-vf", &format!("scale={width}:{height}")])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null());

    #[cfg(target_os = "windows")]
    std::os::windows::process::CommandExt::creation_flags(&mut command, crate::util::CREATE_NO_WINDOW);

    let output = command.output().map_err(|e| format!("Could not run FFmpeg: {e}"))?;
    let error = String::from_utf8_lossy(&output.stderr);
    let expected = width as usize * height as usize * 4;
    if output.stdout.len() != expected {
        return Err(format!("FFmpeg returned no video frame. {}", error.trim()));
    }
    RgbaImage::from_raw(width, height, output.stdout).ok_or_else(|| "Invalid video frame".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_time_aims_just_before_the_frame() {
        assert_eq!(seek_time_secs(0.0, 60.0, 10.0), 0.0);
        // Anywhere inside video frame 60 gives the same frame
        let start = seek_time_secs(1.0, 60.0, 10.0);
        assert_eq!(start, seek_time_secs(1.0 + 0.5 / 60.0, 60.0, 10.0));
        assert!((start - 59.5 / 60.0).abs() < 1e-5);
    }

    #[test]
    fn seek_time_stays_inside_the_video() {
        assert!(seek_time_secs(99.0, 60.0, 10.0) < 10.0 - 1.0 / 60.0);
        assert_eq!(seek_time_secs(-1.0, 60.0, 10.0), 0.0);
    }
}
