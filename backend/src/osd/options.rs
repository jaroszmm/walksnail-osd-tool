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
    /// Hide the GPS coordinates (latitude and longitude) during the flight.
    #[derivative(Default(value = "true"))]
    #[serde(default = "default_true")]
    pub auto_mask_gps: bool,
    /// Hide the altitude during the flight.
    #[derivative(Default(value = "true"))]
    #[serde(default = "default_true")]
    pub auto_mask_altitude: bool,
    /// Hide the distance to home during the flight.
    #[derivative(Default(value = "true"))]
    #[serde(default = "default_true")]
    pub auto_mask_home_distance: bool,
    /// Replace the max altitude on the stats screen.
    #[derivative(Default(value = "true"))]
    #[serde(default = "default_true")]
    pub stats_mask_altitude: bool,
    /// Replace the max distance from home on the stats screen.
    #[derivative(Default(value = "true"))]
    #[serde(default = "default_true")]
    pub stats_mask_home_distance: bool,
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

    /// FAA mode is a shortcut for ticking all the hide options. It counts as on when all of them are.
    pub fn faa_mode(&self) -> bool {
        self.auto_mask_gps
            && self.auto_mask_altitude
            && self.auto_mask_home_distance
            && self.stats_mask_altitude
            && self.stats_mask_home_distance
    }

    pub fn set_faa_mode(&mut self, enabled: bool) {
        self.auto_mask_gps = enabled;
        self.auto_mask_altitude = enabled;
        self.auto_mask_home_distance = enabled;
        self.stats_mask_altitude = enabled;
        self.stats_mask_home_distance = enabled;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faa_mode_is_on_by_default_and_follows_the_individual_options() {
        let mut options = OsdOptions::default();
        assert!(options.faa_mode());

        options.stats_mask_home_distance = false;
        assert!(!options.faa_mode());

        options.set_faa_mode(true);
        assert!(options.auto_mask_gps && options.stats_mask_home_distance);

        options.set_faa_mode(false);
        assert!(!options.auto_mask_gps);
        assert!(!options.auto_mask_altitude);
        assert!(!options.auto_mask_home_distance);
        assert!(!options.stats_mask_altitude);
        assert!(!options.stats_mask_home_distance);
        assert!(!options.faa_mode());
    }
}
