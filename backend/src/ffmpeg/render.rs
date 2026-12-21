use std::{
    io::{self, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
};

use crossbeam_channel::{Receiver, Sender};
use ffmpeg_sidecar::{
    child::FfmpegChild,
    command::FfmpegCommand,
    event::{FfmpegEvent, LogLevel},
};

use super::{
    render_plan::RenderPlan, render_settings::RenderSettings, Encoder, FromFfmpegMessage, ToFfmpegMessage, VideoInfo,
};
use crate::{
    font,
    osd::{self, OsdOptions},
    overlay::{FrameOverlayIter, WindowSettings},
    srt::{self, SrtOptions},
};

/// Everything that stays the same during a render.
struct RenderContext {
    ffmpeg_path: PathBuf,
    input_video: PathBuf,
    osd_frames: Vec<osd::Frame>,
    srt_frames: Vec<srt::SrtFrame>,
    font_file: font::FontFile,
    srt_font: rusttype::Font<'static>,
    osd_options: OsdOptions,
    srt_options: SrtOptions,
    width: u32,
    height: u32,
    frame_rate: f32,
    bitrate_kbps: u32,
    encoder: Encoder,
    upscale: bool,
    chroma_key: Option<[f32; 3]>,
}

#[tracing::instrument(skip(osd_frames, srt_frames, font_file), err)]
pub fn start_video_render(
    ffmpeg_path: &PathBuf,
    input_video: &PathBuf,
    plan: RenderPlan,
    osd_frames: Vec<osd::Frame>,
    srt_frames: Vec<srt::SrtFrame>,
    font_file: font::FontFile,
    srt_font: rusttype::Font<'static>,
    osd_options: &OsdOptions,
    srt_options: &SrtOptions,
    video_info: &VideoInfo,
    render_settings: &RenderSettings,
) -> Result<(Sender<ToFfmpegMessage>, Receiver<FromFfmpegMessage>), io::Error> {
    // Channels to communicate with the render thread
    let (from_ffmpeg_tx, from_ffmpeg_rx) = crossbeam_channel::unbounded();
    let (to_ffmpeg_tx, to_ffmpeg_rx) = crossbeam_channel::unbounded();

    let context = RenderContext {
        ffmpeg_path: ffmpeg_path.clone(),
        input_video: input_video.clone(),
        osd_frames,
        srt_frames,
        font_file,
        srt_font,
        osd_options: osd_options.clone(),
        srt_options: srt_options.clone(),
        width: video_info.width,
        height: video_info.height,
        frame_rate: video_info.frame_rate,
        bitrate_kbps: render_settings.bitrate_kbps(video_info),
        encoder: render_settings.encoder.clone(),
        upscale: render_settings.upscale_enabled(),
        chroma_key: if render_settings.use_chroma_key {
            Some(render_settings.chroma_key)
        } else {
            None
        },
    };

    thread::Builder::new().name("Render".into()).spawn(move || {
        tracing::info_span!("Render thread").in_scope(|| {
            run_render_plan(&plan, &context, from_ffmpeg_tx, to_ffmpeg_rx);
        });
    })?;

    Ok((to_ffmpeg_tx, from_ffmpeg_rx))
}

/// Render the jobs of the plan one after another. Every job is one output file with its own encoder.
/// Within a job the windows are decoded one after another and fed to the same encoder.
fn run_render_plan(
    plan: &RenderPlan,
    context: &RenderContext,
    from_ffmpeg_tx: Sender<FromFfmpegMessage>,
    to_ffmpeg_rx: Receiver<ToFfmpegMessage>,
) {
    let abort = Arc::new(AtomicBool::new(false));
    let mut frames_done: u32 = 0;
    let job_count = plan.jobs.len();

    for (job_index, job) in plan.jobs.iter().enumerate() {
        let is_last_job = job_index + 1 == job_count;

        let mut encoder_process = match spawn_encoder(
            &context.ffmpeg_path,
            context.width,
            context.height,
            context.frame_rate,
            context.bitrate_kbps,
            &context.encoder,
            &job.output,
            context.upscale,
        ) {
            Ok(process) => process,
            Err(e) => {
                from_ffmpeg_tx
                    .send(FromFfmpegMessage::EncoderFatalError(format!(
                        "Failed to start the encoder: {e}"
                    )))
                    .ok();
                return;
            }
        };
        let Some(mut encoder_stdin) = encoder_process.take_stdin() else {
            from_ffmpeg_tx
                .send(FromFfmpegMessage::EncoderFatalError(
                    "Failed to get `stdin` for encoder".into(),
                ))
                .ok();
            return;
        };

        // On another thread run the encoder to completion. The end of an encoder that is not the last one is
        // not reported because that would stop the whole render.
        let encoder_events_tx = from_ffmpeg_tx.clone();
        let encoder_thread = thread::Builder::new()
            .name("Encoder handler".into())
            .spawn(move || {
                tracing::info_span!("Encoder handler thread").in_scope(|| {
                    encoder_process
                        .iter()
                        .expect("Failed to create encoder iterator")
                        .for_each(|event| handle_encoder_events(event, &encoder_events_tx, is_last_job));
                });
            })
            .expect("Failed to spawn encoder handler thread");

        let window_count = job.windows.len();
        for (window_index, window) in job.windows.iter().enumerate() {
            if abort.load(Ordering::SeqCst) {
                break;
            }
            let is_last_window = is_last_job && window_index + 1 == window_count;

            let mut decoder_process = match spawn_decoder(
                &context.ffmpeg_path,
                &context.input_video,
                window.start_secs,
                window.end_secs.map(|end| end - window.start_secs),
            ) {
                Ok(process) => process,
                Err(e) => {
                    from_ffmpeg_tx
                        .send(FromFfmpegMessage::DecoderFatalError(format!(
                            "Failed to start the decoder: {e}"
                        )))
                        .ok();
                    abort.store(true, Ordering::SeqCst);
                    break;
                }
            };
            let decoder_iter = match decoder_process.iter() {
                Ok(iter) => iter,
                Err(e) => {
                    from_ffmpeg_tx
                        .send(FromFfmpegMessage::DecoderFatalError(format!(
                            "Failed to read the decoder output: {e}"
                        )))
                        .ok();
                    abort.store(true, Ordering::SeqCst);
                    break;
                }
            };

            // What is hidden and which SRT data is shown can be different for every range
            let window_osd_options = match window.hide {
                Some(hide) => context.osd_options.with_hide_options(hide),
                None => context.osd_options.clone(),
            };
            let window_srt_options = match window.srt {
                Some(items) => context.srt_options.with_items(items),
                None => context.srt_options.clone(),
            };

            // Iterator over decoded video and OSD frames
            let frame_overlay_iter = FrameOverlayIter::new(
                decoder_iter,
                decoder_process,
                context.osd_frames.clone(),
                context.srt_frames.clone(),
                context.font_file.clone(),
                context.srt_font.clone(),
                &window_osd_options,
                &window_srt_options,
                from_ffmpeg_tx.clone(),
                to_ffmpeg_rx.clone(),
                context.chroma_key,
                WindowSettings {
                    time_offset_secs: window.start_secs,
                    osd_enabled: true,
                    srt_enabled: window_srt_options.items().any(),
                    progress_offset: frames_done,
                    report_finished: is_last_window,
                },
                abort.clone(),
            );

            for frame in frame_overlay_iter {
                if encoder_stdin.write_all(&frame.data).is_err() {
                    // The encoder is gone. When the render was not stopped by the user that is an error.
                    if !abort.swap(true, Ordering::SeqCst) {
                        from_ffmpeg_tx
                            .send(FromFfmpegMessage::EncoderFatalError(
                                "The encoder stopped unexpectedly".into(),
                            ))
                            .ok();
                    }
                    break;
                }
                frames_done += 1;
            }
        }

        // Closing `stdin` tells the encoder that there are no more frames so it can finish the file
        drop(encoder_stdin);
        encoder_thread.join().ok();

        if abort.load(Ordering::SeqCst) {
            break;
        }
    }
}

#[tracing::instrument(skip(ffmpeg_path))]
pub fn spawn_decoder(
    ffmpeg_path: &PathBuf,
    input_video: &PathBuf,
    start_secs: f32,
    duration_secs: Option<f32>,
) -> Result<FfmpegChild, io::Error> {
    let mut decoder_command = FfmpegCommand::new_with_path(ffmpeg_path);
    decoder_command.create_no_window();

    // Seeking before the input is fast and, because the video is re-encoded, accurate to the frame
    if start_secs > 0.0 {
        decoder_command.args(["-ss", &format!("{start_secs:.3}")]);
    }
    if let Some(duration_secs) = duration_secs {
        decoder_command.args(["-t", &format!("{duration_secs:.3}")]);
    }

    let decoder = decoder_command
        .input(input_video.to_str().unwrap())
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .spawn()?;
    Ok(decoder)
}

#[tracing::instrument(skip(ffmpeg_path))]
pub fn spawn_encoder(
    ffmpeg_path: &PathBuf,
    width: u32,
    height: u32,
    frame_rate: f32,
    bitrate_kbps: u32,
    video_encoder: &Encoder,
    output_video: &PathBuf,
    upscale: bool,
) -> Result<FfmpegChild, io::Error> {
    let mut encoder_command = FfmpegCommand::new_with_path(ffmpeg_path);

    encoder_command
        .create_no_window()
        .format("rawvideo")
        .pix_fmt("rgba")
        .size(width, height)
        .rate(frame_rate)
        .input("-");

    if upscale {
        encoder_command.args(["-vf", "scale=2560x1440:flags=bicubic"]);
    }

    encoder_command
        .pix_fmt("yuv420p")
        .codec_video(&video_encoder.name)
        .args(["-b:v", &format!("{}k", bitrate_kbps)])
        .args(&video_encoder.extra_args)
        .overwrite()
        .output(output_video.to_str().unwrap());

    let encoder = encoder_command.spawn()?;
    Ok(encoder)
}

fn handle_encoder_events(ffmpeg_event: FfmpegEvent, ffmpeg_sender: &Sender<FromFfmpegMessage>, report_finished: bool) {
    match ffmpeg_event {
        FfmpegEvent::Log(level, e) => {
            if level == LogLevel::Fatal
            // there are some fatal errors that ffmpeg considers normal errors
            || e.contains("Error initializing output stream")
            || e.contains("[error] Cannot load")
            {
                tracing::error!("ffmpeg fatal error: {}", &e);
                ffmpeg_sender.send(FromFfmpegMessage::EncoderFatalError(e)).unwrap();
            }
        }
        FfmpegEvent::LogEOF => {
            tracing::info!("ffmpeg encoder EOF reached");
            if report_finished {
                ffmpeg_sender.send(FromFfmpegMessage::EncoderFinished).ok();
            }
        }
        _ => {}
    }
}

pub fn handle_decoder_events(ffmpeg_event: FfmpegEvent, ffmpeg_sender: &Sender<FromFfmpegMessage>) {
    match ffmpeg_event {
        FfmpegEvent::Progress(p) => {
            ffmpeg_sender.send(FromFfmpegMessage::Progress(p)).unwrap();
        }
        FfmpegEvent::Done | FfmpegEvent::LogEOF => {
            ffmpeg_sender.send(FromFfmpegMessage::DecoderFinished).unwrap();
        }
        FfmpegEvent::Log(LogLevel::Fatal, e) => {
            tracing::error!("ffmpeg fatal error: {}", &e);
            ffmpeg_sender.send(FromFfmpegMessage::DecoderFatalError(e)).unwrap();
        }
        FfmpegEvent::Log(LogLevel::Warning | LogLevel::Error, e) => {
            tracing::warn!("ffmpeg log: {}", e);
        }
        _ => {}
    }
}
