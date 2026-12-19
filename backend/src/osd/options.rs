use std::collections::HashSet;

use derivative::Derivative;
use serde::{Deserialize, Serialize};

use crate::util::Coordinates;

#[derive(Clone, Serialize, Deserialize, Derivative)]
#[derivative(Default, Debug)]
pub struct OsdOptions {
    pub position: Coordinates<i32>,
    #[derivative(Default(value = "true"))]
    pub adjust_playback_speed: bool,
    #[derivative(Default(value = "1.0"))]
    #[serde(skip)]
    pub osd_playback_speed_factor: f32,
    pub masked_grid_positions: HashSet<Coordinates<u32>>,
    /// Automatically hide the GPS coordinates (latitude and longitude) in the OSD.
    #[derivative(Default(value = "true"))]
    #[serde(default = "default_true")]
    pub auto_mask_gps: bool,
    /// Automatically hide the altitude in the OSD.
    #[derivative(Default(value = "true"))]
    #[serde(default = "default_true")]
    pub auto_mask_altitude: bool,
}

fn default_true() -> bool {
    true
}

impl OsdOptions {
    pub fn get_mask(&self, position: &Coordinates<u32>) -> bool {
        self.masked_grid_positions.contains(position)
    }

    pub fn toggle_mask(&mut self, position: Coordinates<u32>) {
        if self.masked_grid_positions.contains(&position) {
            self.masked_grid_positions.remove(&position);
        } else {
            self.masked_grid_positions.insert(position);
        }
    }

    pub fn reset_mask(&mut self) {
        self.masked_grid_positions.clear();
    }
}
