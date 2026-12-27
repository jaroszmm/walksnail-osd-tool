//! The video picture behind the OSD in the preview. FFmpeg takes a moment to decode a frame, so it
//! runs on its own thread and only the most recently requested frame is fetched.

use std::path::PathBuf;

use backend::ffmpeg::grab_frame;
use crossbeam_channel::{Receiver, Sender};
use egui::TextureHandle;
use image::RgbaImage;

/// Height of the video picture in the preview. Smaller videos keep their size.
const PREVIEW_HEIGHT: u32 = 720;

/// Which frame of which video, at what size.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameRequest {
    pub ffmpeg_path: PathBuf,
    pub video: PathBuf,
    pub seek_secs: f32,
    pub width: u32,
    pub height: u32,
}

/// The preview size for a video, with even numbers as FFmpeg needs them.
pub fn preview_size(video_width: u32, video_height: u32) -> (u32, u32) {
    let height = video_height.clamp(2, PREVIEW_HEIGHT) & !1;
    let width = (video_width as f32 * height as f32 / video_height.max(1) as f32).round() as u32;
    (width.max(2) & !1, height)
}

type FrameResult = (FrameRequest, Result<RgbaImage, String>);

struct Worker {
    requests: Sender<FrameRequest>,
    frames: Receiver<FrameResult>,
}

impl Worker {
    fn start(ctx: egui::Context) -> Self {
        let (requests, request_receiver) = crossbeam_channel::unbounded::<FrameRequest>();
        let (frame_sender, frames) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            while let Ok(mut request) = request_receiver.recv() {
                // Positions that were already passed are skipped
                while let Ok(newer) = request_receiver.try_recv() {
                    request = newer;
                }
                let frame = grab_frame(
                    &request.ffmpeg_path,
                    &request.video,
                    request.seek_secs,
                    request.width,
                    request.height,
                );
                if frame_sender.send((request, frame)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { requests, frames }
    }
}

#[derive(Default)]
pub struct VideoPreview {
    worker: Option<Worker>,
    requested: Option<FrameRequest>,
    received: Option<FrameRequest>,
    texture: Option<TextureHandle>,
    error: Option<String>,
}

impl VideoPreview {
    /// Ask for a frame, unless it is the one that was asked for last.
    pub fn request(&mut self, request: FrameRequest, ctx: &egui::Context) {
        if self.requested.as_ref() == Some(&request) {
            return;
        }
        // Never show the picture of another video
        if self.requested.as_ref().is_some_and(|last| last.video != request.video) {
            self.texture = None;
            self.error = None;
        }
        self.requested = Some(request.clone());
        self.worker
            .get_or_insert_with(|| Worker::start(ctx.clone()))
            .requests
            .send(request)
            .ok();
    }

    /// Take over the frames that have arrived.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(worker) = &self.worker else {
            return;
        };
        while let Ok((request, frame)) = worker.frames.try_recv() {
            if self.requested.as_ref().map(|last| &last.video) != Some(&request.video) {
                continue;
            }
            match frame {
                Ok(frame) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [frame.width() as usize, frame.height() as usize],
                        frame.as_raw(),
                    );
                    self.texture = Some(ctx.load_texture("Video preview", image, egui::TextureOptions::LINEAR));
                    self.error = None;
                }
                Err(error) => {
                    tracing::warn!("Could not read the video frame for the preview: {error}");
                    self.texture = None;
                    self.error = Some(error);
                }
            }
            self.received = Some(request);
        }
    }

    pub fn texture(&self) -> Option<&TextureHandle> {
        self.texture.as_ref()
    }

    /// The picture does not belong to the selected position yet.
    pub fn is_loading(&self) -> bool {
        self.requested != self.received
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
