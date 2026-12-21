use serde::{Deserialize, Serialize};

use crate::util::Coordinates;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SrtOptions {
    pub position: Coordinates<f32>,
    pub scale: f32,
    pub show_time: bool,
    pub show_sbat: bool,
    pub show_gbat: bool,
    pub show_signal: bool,
    pub show_latency: bool,
    pub show_bitrate: bool,
    pub show_distance: bool,
}

/// Which of the SRT data is shown. Every range of a render can have its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SrtItems {
    pub time: bool,
    pub sbat: bool,
    pub gbat: bool,
    pub signal: bool,
    pub latency: bool,
    pub bitrate: bool,
    pub distance: bool,
}

impl SrtItems {
    pub const NONE: Self = Self {
        time: false,
        sbat: false,
        gbat: false,
        signal: false,
        latency: false,
        bitrate: false,
        distance: false,
    };

    pub const ALL: Self = Self {
        time: true,
        sbat: true,
        gbat: true,
        signal: true,
        latency: true,
        bitrate: true,
        distance: true,
    };

    /// Whether anything is shown.
    pub fn any(&self) -> bool {
        *self != Self::NONE
    }
}

impl SrtOptions {
    pub fn items(&self) -> SrtItems {
        SrtItems {
            time: self.show_time,
            sbat: self.show_sbat,
            gbat: self.show_gbat,
            signal: self.show_signal,
            latency: self.show_latency,
            bitrate: self.show_bitrate,
            distance: self.show_distance,
        }
    }

    /// These options with the shown items replaced, for example for one range of a render.
    pub fn with_items(&self, items: SrtItems) -> Self {
        let mut options = self.clone();
        options.show_time = items.time;
        options.show_sbat = items.sbat;
        options.show_gbat = items.gbat;
        options.show_signal = items.signal;
        options.show_latency = items.latency;
        options.show_bitrate = items.bitrate;
        options.show_distance = items.distance;
        options
    }
}

impl Default for SrtOptions {
    fn default() -> Self {
        Self {
            position: Coordinates::new(1.5, 95.0),
            scale: 35.0,
            show_time: false,
            show_sbat: false,
            show_gbat: false,
            show_signal: true,
            show_latency: true,
            show_bitrate: true,
            show_distance: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_can_be_replaced_without_touching_the_rest() {
        let options = SrtOptions::default();
        assert!(options.items().any());

        let replaced = options.with_items(SrtItems {
            latency: true,
            ..SrtItems::NONE
        });
        assert!(replaced.show_latency);
        assert!(!replaced.show_signal && !replaced.show_bitrate && !replaced.show_distance);
        assert_eq!(replaced.scale, options.scale);
        assert_eq!(replaced.position, options.position);

        assert!(!options.with_items(SrtItems::NONE).items().any());
        assert_eq!(options.with_items(SrtItems::ALL).items(), SrtItems::ALL);
        // the original is unchanged
        assert!(options.show_signal);
    }
}
