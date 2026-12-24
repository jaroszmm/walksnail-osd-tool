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
    #[serde(default)]
    pub auto_mask_gps: bool,
    /// Hide the altitude during the flight.
    #[serde(default)]
    pub auto_mask_altitude: bool,
    /// Hide the distance to home during the flight.
    #[serde(default)]
    pub auto_mask_home_distance: bool,
    /// Replace the max altitude on the stats screen.
    #[serde(default)]
    pub stats_mask_altitude: bool,
    /// Replace the max distance from home on the stats screen.
    #[serde(default)]
    pub stats_mask_home_distance: bool,
    /// Do not render the flight controller OSD at all. The SRT data is not affected.
    #[serde(default)]
    pub no_osd: bool,
    /// Drawn in place of hidden stats values, and of GPS coordinates with `gps_show_text`.
    #[serde(default = "default_replacement_text")]
    #[derivative(Default(value = "default_replacement_text()"))]
    pub replacement_text: String,
    /// Draw `replacement_text` where hidden GPS coordinates were, instead of leaving them blank.
    #[serde(default)]
    pub gps_show_text: bool,
}

/// Longest replacement text, about the width of a GPS coordinate.
pub const MAX_REPLACEMENT_TEXT_LENGTH: usize = 10;

fn default_replacement_text() -> String {
    "FCKFAA".to_string()
}

/// Keep only what the OSD fonts can draw. Their other character slots hold icons.
pub fn sanitize_replacement_text(text: &str) -> String {
    text.chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || " .,-_:/!#+=()".contains(*c))
        .take(MAX_REPLACEMENT_TEXT_LENGTH)
        .collect()
}

/// What is hidden in the OSD. Every range of a render can have its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HideOptions {
    /// GPS coordinates during the flight
    pub gps: bool,
    /// Altitude during the flight
    pub altitude: bool,
    /// Distance to home during the flight
    pub home_distance: bool,
    /// Max altitude on the stats screen
    pub stats_altitude: bool,
    /// Max distance from home on the stats screen
    pub stats_home_distance: bool,
    /// The whole OSD
    pub no_osd: bool,
}

impl HideOptions {
    /// Everything is visible.
    pub const NOTHING: Self = Self {
        gps: false,
        altitude: false,
        home_distance: false,
        stats_altitude: false,
        stats_home_distance: false,
        no_osd: false,
    };

    /// Everything is hidden (FAA mode).
    pub const ALL: Self = Self {
        gps: true,
        altitude: true,
        home_distance: true,
        stats_altitude: true,
        stats_home_distance: true,
        no_osd: false,
    };

    /// No OSD at all.
    pub const NO_OSD: Self = Self {
        no_osd: true,
        ..Self::NOTHING
    };
}

impl OsdOptions {
    pub fn hide_options(&self) -> HideOptions {
        HideOptions {
            gps: self.auto_mask_gps,
            altitude: self.auto_mask_altitude,
            home_distance: self.auto_mask_home_distance,
            stats_altitude: self.stats_mask_altitude,
            stats_home_distance: self.stats_mask_home_distance,
            no_osd: self.no_osd,
        }
    }

    /// These options with the hide options replaced, for example for one range of a render.
    pub fn with_hide_options(&self, hide: HideOptions) -> Self {
        let mut options = self.clone();
        options.auto_mask_gps = hide.gps;
        options.auto_mask_altitude = hide.altitude;
        options.auto_mask_home_distance = hide.home_distance;
        options.stats_mask_altitude = hide.stats_altitude;
        options.stats_mask_home_distance = hide.stats_home_distance;
        options.no_osd = hide.no_osd;
        options
    }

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
        self.hide_options() == HideOptions::ALL
    }

    pub fn set_faa_mode(&mut self, enabled: bool) {
        let hide = if enabled {
            HideOptions::ALL
        } else {
            HideOptions::NOTHING
        };
        *self = self.with_hide_options(hide);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_hidden_by_default() {
        let options = OsdOptions::default();
        assert_eq!(options.hide_options(), HideOptions::NOTHING);
        assert!(!options.faa_mode());
    }

    #[test]
    fn faa_mode_follows_the_individual_options() {
        let mut options = OsdOptions::default();
        options.set_faa_mode(true);
        assert!(options.faa_mode());
        assert_eq!(options.hide_options(), HideOptions::ALL);

        options.stats_mask_home_distance = false;
        assert!(!options.faa_mode());

        options.set_faa_mode(true);
        assert!(options.auto_mask_gps && options.stats_mask_home_distance);

        options.set_faa_mode(false);
        assert_eq!(options.hide_options(), HideOptions::NOTHING);
        assert!(!options.faa_mode());
    }

    #[test]
    fn no_osd_keeps_the_hide_selection_and_ranges_can_override_it() {
        let mut options = OsdOptions::default();
        options.set_faa_mode(true);
        options.no_osd = true;
        assert!(!options.faa_mode());
        assert!(options.auto_mask_gps && options.stats_mask_home_distance);

        assert!(!options.with_hide_options(HideOptions::NOTHING).no_osd);
        assert!(!options.with_hide_options(HideOptions::ALL).no_osd);
        assert!(OsdOptions::default().with_hide_options(HideOptions::NO_OSD).no_osd);

        options.no_osd = false;
        assert!(options.faa_mode());
    }

    #[test]
    fn replacement_text_is_limited_to_what_the_font_can_draw() {
        assert_eq!(OsdOptions::default().replacement_text, "FCKFAA");
        assert_eq!(sanitize_replacement_text("Marcin fpv"), "MARCIN FPV");
        assert_eq!(sanitize_replacement_text("a\"b$c'd?e\u{105}f"), "ABCDEF");
        assert_eq!(sanitize_replacement_text("123456789012"), "1234567890");
    }

    #[test]
    fn hide_options_can_be_replaced_without_touching_the_rest() {
        let mut options = OsdOptions::default();
        options.position.x = 42;
        options.toggle_mask(Coordinates { x: 1, y: 2 });
        let hide = HideOptions {
            altitude: true,
            ..HideOptions::NOTHING
        };
        let replaced = options.with_hide_options(hide);
        assert_eq!(replaced.hide_options(), hide);
        assert_eq!(replaced.position.x, 42);
        assert!(replaced.get_mask(&Coordinates { x: 1, y: 2 }));
        // the original is unchanged
        assert_eq!(options.hide_options(), HideOptions::NOTHING);
    }
}
