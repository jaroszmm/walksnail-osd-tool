use std::{fs, path::PathBuf, time::Duration};

use derivative::Derivative;

use super::{auto_mask, error::OsdFileError, fc_firmware::FcFirmware};
use crate::osd::frame::Frame;

const HEADER_BYTES: usize = 40;
const FC_TYPE_BYTES: usize = 4;
const FRAME_BYTES: usize = 2124;

#[derive(Derivative)]
#[derivative(Debug)]
pub struct OsdFile {
    pub file_path: PathBuf,
    pub fc_firmware: FcFirmware,
    pub frame_count: u32,
    pub duration: Duration,
    #[derivative(Debug = "ignore")]
    pub frames: Vec<Frame>,
}

impl OsdFile {
    /// Index of the OSD frame that is shown at this time of the video (the first frame before the first one starts).
    pub fn frame_index_at(&self, video_time_secs: f32, speed_factor: f32) -> usize {
        self.frames
            .partition_point(|frame| frame.time_millis as f32 / 1000.0 * speed_factor <= video_time_secs)
            .saturating_sub(1)
    }

    /// The part of the video (start and end in seconds) in which the OSD frame with this index is shown.
    /// `speed_factor` converts the time of the OSD file to the time of the video. The last OSD frame is
    /// shown until the end of the video, which is for example the stats screen after landing.
    pub fn frame_interval_secs(&self, index: usize, speed_factor: f32, video_duration_secs: f32) -> Option<(f32, f32)> {
        let start = self.frames.get(index)?.time_millis as f32 / 1000.0 * speed_factor;
        let end = match self.frames.get(index + 1) {
            Some(next) => next.time_millis as f32 / 1000.0 * speed_factor,
            None => video_duration_secs.max(start),
        };
        Some((start, end))
    }

    #[tracing::instrument(ret, err)]
    pub fn open(path: PathBuf) -> Result<Self, OsdFileError> {
        let mut bytes = fs::read(&path)?;
        let header_bytes = bytes.drain(0..HEADER_BYTES).collect::<Vec<u8>>();
        let fc_firmware = FcFirmware::try_from(&header_bytes[..FC_TYPE_BYTES])?;

        let mut frames = bytes
            .chunks(FRAME_BYTES)
            .map(|frame_bytes| frame_bytes.try_into().unwrap())
            .collect::<Vec<Frame>>();

        // Find the GPS coordinates, altitude and home distance in every frame so they can be hidden
        let symbols = auto_mask::symbols_for(frames.iter().map(|frame| frame.glyphs.as_slice()), &fc_firmware);
        if let Some(symbols) = symbols {
            for frame in &mut frames {
                frame.auto_masks = auto_mask::detect_with(&frame.glyphs, symbols);
            }
        }

        let frame_interval = (frames.last().unwrap().time_millis - frames.first().unwrap().time_millis) as f32
            / (frames.len() - 1) as f32;

        let duration = Duration::from_millis(frames.last().unwrap().time_millis.into())
            + Duration::from_secs_f32(frame_interval / 1000.0);

        Ok(Self {
            file_path: path,
            fc_firmware,
            frame_count: frames.len() as u32,
            duration,
            frames,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::util::Coordinates;

    /// Write a minimal INAV .osd file with two frames that contain a latitude and an altitude.
    fn synthetic_inav_file() -> PathBuf {
        let mut bytes = vec![0u8; HEADER_BYTES];
        bytes[..4].copy_from_slice(b"INAV");
        for frame_idx in 0..2u32 {
            let mut frame = vec![0u8; FRAME_BYTES];
            frame[..4].copy_from_slice(&(frame_idx * 16).to_le_bytes());
            let mut put = |x: usize, y: usize, index: u16| {
                let offset = 4 + (y * 53 + x) * 2;
                frame[offset..offset + 2].copy_from_slice(&index.to_le_bytes());
            };
            // latitude on row 3: LAT symbol + "52.123"
            for (i, g) in [0x03u16, 0x35, 0xA3, 0xB2, 0x32, 0x33].iter().enumerate() {
                put(4 + i, 3, *g);
            }
            // altitude on row 10: "85" + ALT_M
            for (i, g) in [0x38u16, 0x35, 0x76].iter().enumerate() {
                put(20 + i, 10, *g);
            }
            // something that must stay visible (battery voltage "16.8")
            for (i, g) in [0x31u16, 0x36, 0x2E, 0x38].iter().enumerate() {
                put(30 + i, 15, *g);
            }
            bytes.extend(frame);
        }
        // Tests run at the same time, so every call needs its own file
        static FILE_NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = FILE_NUMBER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("wsosd-test-{}-{number}.osd", std::process::id()));
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn frame_interval_runs_to_the_next_frame_and_the_last_one_to_the_end_of_the_video() {
        let path = synthetic_inav_file();
        let osd = OsdFile::open(path.clone()).unwrap();
        fs::remove_file(path).ok();

        // frames at 0 ms and 16 ms of the OSD file, which is played at double speed
        assert_eq!(osd.frame_interval_secs(0, 2.0, 5.0), Some((0.0, 0.032)));
        assert_eq!(osd.frame_interval_secs(1, 2.0, 5.0), Some((0.032, 5.0)));
        assert_eq!(osd.frame_interval_secs(2, 2.0, 5.0), None);
    }

    #[test]
    fn frame_index_at_finds_the_frame_that_is_shown() {
        let path = synthetic_inav_file();
        let osd = OsdFile::open(path.clone()).unwrap();
        fs::remove_file(path).ok();

        // frames start at 0 ms and 16 ms, the file is played at double speed: the second starts at 0.032 s
        assert_eq!(osd.frame_index_at(0.0, 2.0), 0);
        assert_eq!(osd.frame_index_at(0.031, 2.0), 0);
        assert_eq!(osd.frame_index_at(0.032, 2.0), 1);
        assert_eq!(osd.frame_index_at(100.0, 2.0), 1);
        assert_eq!(osd.frame_index_at(-1.0, 2.0), 0);
    }

    #[test]
    fn open_detects_gps_and_altitude() {
        let path = synthetic_inav_file();
        let osd = OsdFile::open(path.clone()).unwrap();
        fs::remove_file(path).ok();

        assert_eq!(osd.frame_count, 2);
        for frame in &osd.frames {
            let masks = &frame.auto_masks;
            assert_eq!(masks.gps.len(), 6);
            assert_eq!(masks.altitude.len(), 3);
            assert!(masks.gps.contains(&Coordinates { x: 4, y: 3 }));
            assert!(masks.altitude.contains(&Coordinates { x: 22, y: 10 }));
            // battery voltage is untouched
            assert!(!masks.gps.contains(&Coordinates { x: 30, y: 15 }));
            assert!(!masks.altitude.contains(&Coordinates { x: 30, y: 15 }));
        }
    }
}
