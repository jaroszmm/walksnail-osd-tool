//! Automatic detection of privacy sensitive OSD elements: GPS coordinates, altitude and the
//! distance to home, both in the flight OSD and on the stats screen shown at the end of the flight.
//!
//! The `.osd` file only contains glyph indices (a 53x20 grid), not the text that
//! was drawn. Every flight controller firmware prints these elements with a
//! dedicated symbol glyph (for example the "LAT" icon in front of the latitude),
//! so we can find them by looking for that symbol and then also hiding the number
//! glyphs that belong to it. The stats screen is plain text so its rows are found by their label.
//!
//! Symbol codes were taken from the firmware sources:
//! - INAV:      `src/main/drivers/osd_symbols.h`
//! - Betaflight:`src/main/osd/osd_symbols.h`
//! - ArduPilot: `AP_OSD_Backend.h` and `AP_OSD_MSP_DisplayPort.cpp`

use std::collections::HashSet;

use super::{
    fc_firmware::FcFirmware,
    frame::{GRID_HEIGHT, GRID_WIDTH},
    glyph::{Glyph, GridPosition},
    options::{sanitize_replacement_text, OsdOptions},
};

/// A value on the stats screen that is replaced by the text of the user. The label stays.
#[derive(Debug, Default, Clone)]
pub struct StatsValue {
    /// The cells of the original value.
    pub hidden: HashSet<GridPosition>,
    /// The first cell of each original value, where the replacement text starts.
    pub starts: Vec<GridPosition>,
}

/// Everything that can be hidden in one OSD frame.
#[derive(Debug, Default, Clone)]
pub struct AutoMasks {
    /// GPS coordinates in the flight OSD.
    pub gps: HashSet<GridPosition>,
    /// The symbol cell of each latitude, where the replacement text can be drawn.
    pub gps_starts: Vec<GridPosition>,
    /// Altitude in the flight OSD.
    pub altitude: HashSet<GridPosition>,
    /// Distance to home in the flight OSD.
    pub home_distance: HashSet<GridPosition>,
    /// "MAX ALTITUDE" on the stats screen.
    pub stats_altitude: StatsValue,
    /// "MAX DISTANCE FROM HOME" on the stats screen.
    pub stats_home_distance: StatsValue,
}

impl AutoMasks {
    pub fn is_empty(&self) -> bool {
        self.gps.is_empty()
            && self.altitude.is_empty()
            && self.home_distance.is_empty()
            && self.stats_altitude.hidden.is_empty()
            && self.stats_home_distance.hidden.is_empty()
    }

    /// Whether the glyph at `position` is hidden with the selected options.
    pub fn is_hidden(&self, position: &GridPosition, options: &OsdOptions) -> bool {
        (options.auto_mask_gps && self.gps.contains(position))
            || (options.auto_mask_altitude && self.altitude.contains(position))
            || (options.auto_mask_home_distance && self.home_distance.contains(position))
            || (options.stats_mask_altitude && self.stats_altitude.hidden.contains(position))
            || (options.stats_mask_home_distance && self.stats_home_distance.hidden.contains(position))
    }

    /// The glyphs of the text to draw in place of hidden values with the selected options.
    pub fn replacements(&self, options: &OsdOptions) -> Vec<Glyph> {
        let text = sanitize_replacement_text(&options.replacement_text);
        let gps = (options.auto_mask_gps && options.gps_show_text).then_some(&self.gps_starts);
        let altitude = options.stats_mask_altitude.then_some(&self.stats_altitude.starts);
        let home_distance = options
            .stats_mask_home_distance
            .then_some(&self.stats_home_distance.starts);

        let mut glyphs = Vec::new();
        for start in gps.into_iter().chain(altitude).chain(home_distance).flatten() {
            for (i, byte) in text.bytes().enumerate() {
                let x = start.x as i32 + i as i32;
                if x >= GRID_WIDTH as i32 {
                    break;
                }
                glyphs.push(Glyph {
                    index: byte as u16,
                    grid_position: pos(x, start.y as usize),
                });
            }
        }
        glyphs
    }
}

pub struct SymbolSet {
    lat: &'static [u16],
    lon: &'static [u16],
    /// Glyph printed *before* the altitude number (Betaflight). When empty the
    /// altitude is found through its unit glyph that follows the number.
    altitude_prefix: &'static [u16],
    /// Unit glyph printed *after* the altitude number.
    altitude_unit: &'static [u16],
    /// Home icon printed before the distance to home. Empty when the firmware has no such element.
    home_symbol: &'static [u16],
    /// Unit glyph printed after the distance to home.
    home_unit: &'static [u16],
    /// Maximum number of empty cells between the home icon and its number (INAV right-aligns the
    /// distance, so a short distance is padded with spaces).
    home_gap: usize,
    /// Inclusive glyph range of the direction arrow between the home icon and the distance.
    home_arrow: Option<(u16, u16)>,
    /// Inclusive glyph ranges that are part of a number besides ASCII digits, '-' and '.'
    extra_number_glyphs: &'static [(u16, u16)],
    /// Maximum number of empty cells between a coordinate symbol and its number
    /// (ArduPilot right-aligns the integer part with spaces).
    coordinate_gap: usize,
    /// Look for PLUS CODE coordinates, which have no symbol of their own.
    plus_codes: bool,
    /// Label of the "maximum altitude" row on the post-flight stats screen, which is plain text.
    /// The row position is not fixed (it depends on the enabled stats and the stats page) so the
    /// row is found by its label.
    stats_altitude_label: Option<&'static str>,
    /// Labels of the "maximum distance from home" row on the stats screen. The wording differs
    /// between firmware versions, so every known one is listed. Empty when there is no such row.
    stats_home_distance_labels: &'static [&'static str],
}

const INAV: SymbolSet = SymbolSet {
    lat: &[0x03],
    lon: &[0x04],
    altitude_prefix: &[],
    // SYM_ALT_M, SYM_ALT_KM, SYM_ALT_FT, SYM_ALT_KFT
    altitude_unit: &[0x76, 0x77, 0x78, 0x79],
    // SYM_HOME and SYM_DIST_M, SYM_DIST_KM, SYM_DIST_FT, SYM_DIST_MI, SYM_DIST_NM
    home_symbol: &[0x10],
    home_unit: &[0x7A, 0x7E, 0x7F, 0x80, 0x81],
    home_gap: 3,
    home_arrow: None,
    // SYM_ZERO_HALF_TRAILING_DOT / SYM_ZERO_HALF_LEADING_DOT: digits with the decimal point embedded
    extra_number_glyphs: &[(0xA1, 0xAA), (0xB1, 0xBA)],
    coordinate_gap: 0,
    plus_codes: false,
    stats_altitude_label: Some(STATS_ALTITUDE_LABEL),
    // "MAX DISTANCE" is INAV 7 and also matches "MAX DISTANCE FROM <home>" of INAV 8 and 9.
    // "DISTANCE FROM <home>" is what INAV 8 and 9 draw on non-HD screens.
    // The flown distance ("TRAVELED DISTANCE" / "FLIGHT DISTANCE") matches neither.
    stats_home_distance_labels: &["MAX DISTANCE", "DISTANCE FROM"],
};

// ArduPilot can send three different symbol sets and the `.osd` header does not say which one was
// used, so `symbols_for` picks the one that fits the recording.

/// ArduPilot's own symbols.
const ARDUPILOT_NATIVE: SymbolSet = SymbolSet {
    lat: &[0xA6],
    lon: &[0xA7],
    altitude_prefix: &[],
    // SYM_ALT_M, SYM_ALT_FT
    altitude_unit: &[0xB1, 0xB3],
    // SYM_HOME, a direction arrow, then the distance in SYM_M, SYM_KM, SYM_FT, SYM_MI or SYM_NM
    home_symbol: &[0xBF],
    home_arrow: Some((0x60, 0x6F)),
    home_unit: &[0xB9, 0xBA, 0x0F, 0xBB, 0xF1],
    home_gap: 3,
    // Digits with the decimal point embedded
    extra_number_glyphs: &[(0xC0, 0xC9), (0xD0, 0xD9)],
    coordinate_gap: 3,
    plus_codes: true,
    stats_altitude_label: Some("MAX ALT"),
    stats_home_distance_labels: &["MAX \u{BF}DIST"],
};

/// ArduPilot sending INAV symbols.
const ARDUPILOT_INAV: SymbolSet = SymbolSet {
    altitude_unit: &[0x76, 0x78],
    home_symbol: &[0x10],
    // The arrows are on the second page of the font
    home_arrow: Some((0x13C, 0x14B)),
    home_unit: &[0x82, 0x83, 0x74, 0x84, 0x85],
    extra_number_glyphs: &[(0xA1, 0xAA), (0xB1, 0xBA)],
    lat: &[0x03],
    lon: &[0x04],
    stats_home_distance_labels: &["MAX \u{10}DIST"],
    ..ARDUPILOT_NATIVE
};

/// ArduPilot sending Betaflight symbols.
const ARDUPILOT_BETAFLIGHT: SymbolSet = SymbolSet {
    lat: &[0x89],
    lon: &[0x98],
    altitude_unit: &[0x0C, 0x0F],
    home_symbol: &[0x11],
    home_unit: &[0x0C, 0x7D, 0x0F, 0x7E, 0xF1],
    extra_number_glyphs: &[],
    stats_home_distance_labels: &["MAX \u{11}DIST"],
    ..ARDUPILOT_NATIVE
};

const BETAFLIGHT: SymbolSet = SymbolSet {
    lat: &[0x89],
    lon: &[0x98],
    // SYM_ALTITUDE
    altitude_prefix: &[0x7F],
    // SYM_M, SYM_FT
    altitude_unit: &[0x0C, 0x0F],
    // SYM_HOMEFLAG and SYM_M, SYM_KM, SYM_FT, SYM_MILES
    home_symbol: &[0x11],
    home_unit: &[0x0C, 0x7D, 0x0F, 0x7E],
    home_gap: 0,
    home_arrow: None,
    extra_number_glyphs: &[],
    coordinate_gap: 0,
    plus_codes: false,
    stats_altitude_label: Some(STATS_ALTITUDE_LABEL),
    stats_home_distance_labels: &["MAX DISTANCE"],
};

/// Printed by both INAV and Betaflight on the stats screen.
const STATS_ALTITUDE_LABEL: &str = "MAX ALTITUDE";

const MAX_COORDINATE_GLYPHS: usize = 14;
const MAX_ALTITUDE_GLYPHS: usize = 8;

/// The symbol sets a firmware can use.
fn symbol_sets(firmware: &FcFirmware) -> &'static [&'static SymbolSet] {
    match firmware {
        FcFirmware::Inav => &[&INAV],
        FcFirmware::ArduPilot => &[&ARDUPILOT_NATIVE, &ARDUPILOT_INAV, &ARDUPILOT_BETAFLIGHT],
        FcFirmware::Betaflight => &[&BETAFLIGHT],
        _ => &[],
    }
}

/// The symbol set of a recording. When the firmware has several, this is the one that finds the
/// most: coordinates and home distance count first, altitude units alone are a weaker hint.
pub fn symbols_for<'a>(
    frames: impl Iterator<Item = &'a [Glyph]> + Clone,
    firmware: &FcFirmware,
) -> Option<&'static SymbolSet> {
    let sets = symbol_sets(firmware);
    if sets.len() < 2 {
        return sets.first().copied();
    }
    let score = |set: &SymbolSet| {
        frames.clone().fold((0usize, 0usize), |(strong, weak), glyphs| {
            let masks = detect_with(glyphs, set);
            let found = usize::from(!masks.gps.is_empty()) + usize::from(!masks.home_distance.is_empty());
            (strong + found, weak + usize::from(!masks.altitude.is_empty()))
        })
    };
    // `rev` so that the first set wins a tie
    sets.iter().rev().copied().max_by_key(|set| score(set))
}

struct Grid {
    cells: Vec<u16>,
}

impl Grid {
    fn new(glyphs: &[Glyph]) -> Self {
        let mut cells = vec![0u16; GRID_WIDTH * GRID_HEIGHT];
        for glyph in glyphs {
            let (x, y) = (glyph.grid_position.x as usize, glyph.grid_position.y as usize);
            if x < GRID_WIDTH && y < GRID_HEIGHT {
                cells[y * GRID_WIDTH + x] = glyph.index;
            }
        }
        Self { cells }
    }

    /// Glyph at (x, y); 0 for empty cells and anything outside the grid.
    fn get(&self, x: i32, y: usize) -> u16 {
        if x < 0 || x as usize >= GRID_WIDTH || y >= GRID_HEIGHT {
            0
        } else {
            self.cells[y * GRID_WIDTH + x as usize]
        }
    }
}

fn is_number_glyph(set: &SymbolSet, index: u16) -> bool {
    matches!(index, 0x30..=0x39 | 0x2D | 0x2E)
        || set
            .extra_number_glyphs
            .iter()
            .any(|(start, end)| (*start..=*end).contains(&index))
}

fn pos(x: i32, y: usize) -> GridPosition {
    GridPosition {
        x: x as u32,
        y: y as u32,
    }
}

/// Skip up to `max_gap` empty cells to the right of `x` and return the position of the next cell.
fn skip_padding(grid: &Grid, x: i32, y: usize, max_gap: usize) -> i32 {
    let mut cursor = x + 1;
    let mut gap = 0;
    while grid.get(cursor, y) == 0 && gap < max_gap {
        cursor += 1;
        gap += 1;
    }
    cursor
}

/// Hide a coordinate symbol and the number to the right of it.
fn mask_coordinate(set: &SymbolSet, grid: &Grid, x: i32, y: usize, out: &mut HashSet<GridPosition>) {
    out.insert(pos(x, y));

    // Skip the (optional) padding between the symbol and the number, but only
    // commit to it when a number actually follows.
    let mut cursor = skip_padding(grid, x, y, set.coordinate_gap);
    if !is_number_glyph(set, grid.get(cursor, y)) {
        return;
    }
    let mut count = 0;
    while is_number_glyph(set, grid.get(cursor, y)) && count < MAX_COORDINATE_GLYPHS {
        out.insert(pos(cursor, y));
        cursor += 1;
        count += 1;
    }
}

/// INAV / ArduPilot: `<number><unit>`. Hide the unit and the number to the left of it.
fn mask_altitude_by_unit(set: &SymbolSet, grid: &Grid, x: i32, y: usize, out: &mut HashSet<GridPosition>) {
    out.insert(pos(x, y));
    let mut cursor = x - 1;
    let mut count = 0;
    while is_number_glyph(set, grid.get(cursor, y)) && count < MAX_ALTITUDE_GLYPHS {
        out.insert(pos(cursor, y));
        cursor -= 1;
        count += 1;
    }
}

/// Betaflight: `<altitude symbol><number><unit>`.
fn mask_altitude_by_prefix(set: &SymbolSet, grid: &Grid, x: i32, y: usize, out: &mut HashSet<GridPosition>) {
    out.insert(pos(x, y));
    let mut cursor = x + 1;
    let mut count = 0;
    while is_number_glyph(set, grid.get(cursor, y)) && count < MAX_ALTITUDE_GLYPHS {
        out.insert(pos(cursor, y));
        cursor += 1;
        count += 1;
    }
    if set.altitude_unit.contains(&grid.get(cursor, y)) {
        out.insert(pos(cursor, y));
    }
}

/// `<home icon><number><unit>`.
fn mask_home_distance(set: &SymbolSet, grid: &Grid, x: i32, y: usize, out: &mut HashSet<GridPosition>) {
    // The home icon is also part of the "MAX DISTANCE FROM <home>" label on the stats screen, so it
    // only counts as the distance to home when a number follows it, after at most a few padding cells.
    let mut number_after = x;
    if let Some((first, last)) = set.home_arrow {
        if !(first..=last).contains(&grid.get(x + 1, y)) {
            return;
        }
        number_after += 1;
    }
    let mut cursor = skip_padding(grid, number_after, y, set.home_gap);
    if !is_number_glyph(set, grid.get(cursor, y)) {
        return;
    }
    out.insert(pos(x, y));
    if set.home_arrow.is_some() {
        out.insert(pos(x + 1, y));
    }
    let mut count = 0;
    while is_number_glyph(set, grid.get(cursor, y)) && count < MAX_ALTITUDE_GLYPHS {
        out.insert(pos(cursor, y));
        cursor += 1;
        count += 1;
    }
    if set.home_unit.contains(&grid.get(cursor, y)) {
        out.insert(pos(cursor, y));
    }
}

/// Find the x position of `label` (one character per glyph, spaces are empty cells) in row `y`.
fn find_label(grid: &Grid, y: usize, label: &str) -> Option<i32> {
    (0..GRID_WIDTH as i32).find(|&x0| {
        label.chars().enumerate().all(|(i, character)| {
            let glyph = grid.get(x0 + i as i32, y);
            if character == ' ' {
                glyph == 0
            } else {
                glyph as u32 == character as u32
            }
        })
    })
}

/// Find the value of the stats row with one of `labels`: the cells after the ':' that follows the label.
fn find_stats_value(grid: &Grid, labels: &[&str]) -> StatsValue {
    let mut value = StatsValue::default();
    for y in 0..GRID_HEIGHT {
        // Only the first matching label counts, so that a row is never replaced twice
        let Some((label_x, label)) = labels
            .iter()
            .find_map(|label| find_label(grid, y, label).map(|x| (x, label)))
        else {
            continue;
        };
        let label_end = label_x + label.chars().count() as i32;
        let start = (label_end..GRID_WIDTH as i32)
            .find(|&x| grid.get(x, y) == b':' as u16)
            .map_or(label_end, |separator| separator + 1);
        let Some(first) = (start..GRID_WIDTH as i32).find(|&x| grid.get(x, y) != 0) else {
            continue;
        };
        for x in first..GRID_WIDTH as i32 {
            if grid.get(x, y) != 0 {
                value.hidden.insert(pos(x, y));
            }
        }
        value.starts.push(pos(first, y));
    }
    value
}

/// The cells of PLUS CODE coordinates, such as "9F2P4Q7X+8H", one list per code.
fn find_plus_codes(grid: &Grid) -> Vec<Vec<GridPosition>> {
    let is_code_glyph = |glyph: u16| matches!(glyph, 0x30..=0x39 | 0x41..=0x5A);
    let mut codes = Vec::new();
    for y in 0..GRID_HEIGHT {
        for plus in 0..GRID_WIDTH as i32 {
            if grid.get(plus, y) != b'+' as u16 {
                continue;
            }
            let mut start = plus;
            while is_code_glyph(grid.get(start - 1, y)) {
                start -= 1;
            }
            let mut end = plus + 1;
            while is_code_glyph(grid.get(end, y)) {
                end += 1;
            }
            // Short codes have 4 characters before the '+', full codes 8
            if plus - start >= 4 && end - plus > 2 {
                codes.push((start..end).map(|x| pos(x, y)).collect());
            }
        }
    }
    codes
}

/// Find everything that can be hidden in one OSD frame.
#[cfg(test)]
pub fn detect(glyphs: &[Glyph], firmware: &FcFirmware) -> AutoMasks {
    symbols_for(std::iter::once(glyphs), firmware)
        .map(|set| detect_with(glyphs, set))
        .unwrap_or_default()
}

/// Find everything that can be hidden in one OSD frame that uses the symbols of `set`.
pub fn detect_with(glyphs: &[Glyph], set: &SymbolSet) -> AutoMasks {
    let mut masks = AutoMasks::default();
    let grid = Grid::new(glyphs);

    // The stats rows come first: their values are replaced, so the flight rules must not also
    // blank them when they end in an altitude unit
    if let Some(label) = set.stats_altitude_label {
        masks.stats_altitude = find_stats_value(&grid, &[label]);
    }
    masks.stats_home_distance = find_stats_value(&grid, set.stats_home_distance_labels);
    let stats_rows: HashSet<u32> = masks
        .stats_altitude
        .starts
        .iter()
        .chain(&masks.stats_home_distance.starts)
        .map(|start| start.y)
        .collect();

    for glyph in glyphs {
        let (x, y) = (glyph.grid_position.x as i32, glyph.grid_position.y as usize);
        let index = glyph.index;
        if set.lat.contains(&index) || set.lon.contains(&index) {
            mask_coordinate(set, &grid, x, y, &mut masks.gps);
            // The text is shown once, so only the latitude gets it and the longitude stays blank
            if set.lat.contains(&index) {
                masks.gps_starts.push(glyph.grid_position);
            }
        } else if stats_rows.contains(&glyph.grid_position.y) {
            continue;
        } else if !set.altitude_prefix.is_empty() {
            if set.altitude_prefix.contains(&index) {
                mask_altitude_by_prefix(set, &grid, x, y, &mut masks.altitude);
            }
        } else if set.altitude_unit.contains(&index) {
            mask_altitude_by_unit(set, &grid, x, y, &mut masks.altitude);
        }
        if set.home_symbol.contains(&index) {
            mask_home_distance(set, &grid, x, y, &mut masks.home_distance);
        }
    }
    if set.plus_codes {
        // The text is shown once: by the latitude if there is one, else by the PLUS CODE
        let has_latitude = !masks.gps_starts.is_empty();
        for code in find_plus_codes(&grid) {
            if !has_latitude {
                masks.gps_starts.extend(code.first().copied());
            }
            masks.gps.extend(code);
        }
    }
    masks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build glyphs for one row. `None` is an empty cell.
    fn row(y: u32, x0: u32, cells: &[Option<u16>]) -> Vec<Glyph> {
        cells
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                c.map(|index| Glyph {
                    index,
                    grid_position: pos((x0 + i as u32) as i32, y as usize),
                })
            })
            .collect()
    }

    fn s(text: &str) -> Vec<Option<u16>> {
        text.chars()
            .map(|c| if c == ' ' { None } else { Some(c as u16) })
            .collect()
    }

    fn at(x: u32, y: u32) -> GridPosition {
        GridPosition { x, y }
    }

    fn masked(set: &HashSet<GridPosition>, y: u32, xs: std::ops::Range<u32>) -> bool {
        xs.into_iter().all(|x| set.contains(&at(x, y)))
    }

    #[test]
    fn inav_coordinates_with_embedded_dot_glyphs() {
        // LAT symbol, "52" (the 2 has the trailing dot glyph), ".1234567" (the 1 has the leading dot glyph)
        let mut cells = vec![Some(0x03), Some(b'5' as u16), Some(0xA1 + 2), Some(0xB1 + 1)];
        cells.extend(s("234567"));
        let mut glyphs = row(2, 5, &cells);
        // Unrelated text right below and to the right after a gap must stay visible
        glyphs.extend(row(3, 5, &s("1234567")));
        glyphs.extend(row(2, 5 + 11, &s("99")));

        let m = detect(&glyphs, &FcFirmware::Inav);
        assert!(masked(&m.gps, 2, 5..15), "whole coordinate masked: {:?}", m.gps);
        assert_eq!(m.gps.len(), 10);
        assert!(m.altitude.is_empty());
    }

    #[test]
    fn inav_lon_symbol_negative_number() {
        let mut cells = vec![Some(0x04), Some(b'-' as u16)];
        cells.extend(s("12.3456789"));
        let m = detect(&row(4, 0, &cells), &FcFirmware::Inav);
        assert!(masked(&m.gps, 4, 0..12));
    }

    #[test]
    fn inav_altitude_number_then_unit() {
        // " 12.3" + ALT_M, with an unrelated "7" separated by a blank cell
        let mut cells = s("7 12.3");
        cells.push(Some(0x76));
        let m = detect(&row(1, 8, &cells), &FcFirmware::Inav);
        assert!(masked(&m.altitude, 1, 10..15)); // "12.3" at x=10..13, unit at x=14
        assert!(!m.altitude.contains(&at(8, 1)));
        assert!(m.gps.is_empty());
    }

    #[test]
    fn inav_ignores_betaflight_units() {
        // 0x0C is "m" in Betaflight but something else in INAV, must not trigger
        let mut cells = s("12");
        cells.push(Some(0x0C));
        let m = detect(&row(1, 0, &cells), &FcFirmware::Inav);
        assert!(m.altitude.is_empty() && m.gps.is_empty());
    }

    #[test]
    fn ardupilot_padded_coordinate() {
        // "%c%4ld.%07ld" for latitude 52 -> symbol, 2 spaces, "52.1234567"
        let mut cells = vec![Some(0x03), None, None];
        cells.extend(s("52.1234567"));
        let mut glyphs = row(6, 3, &cells);
        glyphs.extend(row(6, 3 + 14, &s("42"))); // another element, must stay
        let m = detect(&glyphs, &FcFirmware::ArduPilot);
        assert!(m.gps.contains(&at(3, 6))); // the symbol
        assert!(masked(&m.gps, 6, 6..16)); // "52.1234567" after the 2 padding cells
        assert_eq!(m.gps.len(), 11);
        assert!(!m.gps.contains(&at(17, 6)));
    }

    #[test]
    fn ardupilot_symbol_without_number_only_hides_symbol() {
        let m = detect(
            &row(0, 0, &[Some(0x04), None, None, None, None, Some(b'8' as u16)]),
            &FcFirmware::ArduPilot,
        );
        assert_eq!(m.gps.len(), 1);
    }

    #[test]
    fn betaflight_all_elements() {
        let mut alt = vec![Some(0x7F)];
        alt.extend(s("120"));
        alt.push(Some(0x0C));
        let mut lat = vec![Some(0x89)];
        lat.extend(s("52.1234567"));
        let mut lon = vec![Some(0x98)];
        lon.extend(s("18.7654321"));

        let mut glyphs = row(1, 2, &alt);
        glyphs.extend(row(2, 2, &lat));
        glyphs.extend(row(3, 2, &lon));
        let m = detect(&glyphs, &FcFirmware::Betaflight);
        assert!(masked(&m.altitude, 1, 2..7));
        assert!(masked(&m.gps, 2, 2..13));
        assert!(masked(&m.gps, 3, 2..13));
    }

    #[test]
    fn betaflight_altitude_without_fix() {
        // SYM_ALTITUDE followed by hyphen
        let m = detect(&row(0, 0, &[Some(0x7F), Some(0x2D)]), &FcFirmware::Betaflight);
        assert_eq!(m.altitude.len(), 2);
    }

    #[test]
    fn inav_home_distance_icon_number_unit() {
        // Real layout from an INAV recording: home icon, "123", SYM_DIST_M
        let mut cells = vec![Some(0x10)];
        cells.extend(s("123"));
        cells.push(Some(0x7A));
        let mut glyphs = row(1, 24, &cells);
        glyphs.extend(row(1, 31, &s("77"))); // other element after a gap, must stay
        let m = detect(&glyphs, &FcFirmware::Inav);
        assert!(masked(&m.home_distance, 1, 24..29));
        assert_eq!(m.home_distance.len(), 5);
        assert!(m.gps.is_empty() && m.altitude.is_empty());
    }

    #[test]
    fn inav_home_distance_padded_with_spaces() {
        // INAV right-aligns the distance: "0 m" is stored as icon, 2 blanks, "0", SYM_DIST_M
        // (taken from a real recording)
        let m = detect(
            &row(1, 24, &[Some(0x10), None, None, Some(b'0' as u16), Some(0x7A)]),
            &FcFirmware::Inav,
        );
        assert_eq!(m.home_distance.len(), 3);
        assert!(m.home_distance.contains(&at(24, 1)));
        assert!(m.home_distance.contains(&at(27, 1)));
        assert!(m.home_distance.contains(&at(28, 1)));
        // one padding cell: " 42 m"
        let m = detect(
            &row(
                1,
                24,
                &[Some(0x10), None, Some(b'4' as u16), Some(b'2' as u16), Some(0x7A)],
            ),
            &FcFirmware::Inav,
        );
        assert_eq!(m.home_distance.len(), 4);
    }

    #[test]
    fn inav_home_icon_without_number_is_not_the_home_distance() {
        // The home icon in the label of the stats screen row must not be treated as the home distance
        let m = detect(
            &row(4, 22, &[Some(0x10), None, None, Some(b':' as u16)]),
            &FcFirmware::Inav,
        );
        assert!(m.home_distance.is_empty());
    }

    #[test]
    fn betaflight_home_distance() {
        let mut cells = vec![Some(0x11)];
        cells.extend(s("1.25"));
        cells.push(Some(0x7D)); // SYM_KM
        let m = detect(&row(1, 10, &cells), &FcFirmware::Betaflight);
        assert!(masked(&m.home_distance, 1, 10..16));
    }

    #[test]
    fn ardupilot_has_no_home_distance() {
        let mut cells = vec![Some(0x10)];
        cells.extend(s("123"));
        cells.push(Some(0x7A));
        let m = detect(&row(1, 24, &cells), &FcFirmware::ArduPilot);
        assert!(m.home_distance.is_empty());
    }

    /// One row of the stats screen: label at `label_x`, ':' at `sep_x`, value glyphs two cells after it.
    fn stats_row(y: u32, label: &str, label_x: u32, sep_x: u32, value: &[Option<u16>]) -> Vec<Glyph> {
        let mut glyphs = row(y, label_x, &s(label));
        glyphs.extend(row(y, sep_x, &[Some(b':' as u16)]));
        glyphs.extend(row(y, sep_x + 2, value));
        glyphs
    }

    fn replacement_text(value: &StatsValue) -> String {
        let masks = AutoMasks {
            stats_altitude: value.clone(),
            ..Default::default()
        };
        let options = OsdOptions {
            stats_mask_altitude: true,
            ..Default::default()
        };
        masks
            .replacements(&options)
            .iter()
            .map(|g| g.index as u8 as char)
            .collect()
    }

    #[test]
    fn inav_stats_max_altitude_value_replaced_wherever_the_row_is() {
        // Layout of a real INAV stats screen: value is "69" followed by the SYM_M glyph (0x82)
        for altitude_row in [6, 9] {
            let mut glyphs = stats_row(5, "MAX/AVG SPEED", 6, 32, &s("90/58"));
            glyphs.extend(stats_row(
                altitude_row,
                "MAX ALTITUDE",
                6,
                32,
                &[Some(b'6' as u16), Some(b'9' as u16), Some(0x82)],
            ));
            glyphs.extend(stats_row(
                altitude_row + 1,
                "MIN VOLTS PACK/CELL",
                6,
                32,
                &s("13.2/3.30"),
            ));
            let m = detect(&glyphs, &FcFirmware::Inav);
            let value = &m.stats_altitude;
            // only the three value cells are hidden, the label and the ':' stay
            assert_eq!(value.hidden.len(), 3, "row {altitude_row}: {:?}", value.hidden);
            assert!(masked(&value.hidden, altitude_row, 34..37));
            assert_eq!(replacement_text(value), "FCKFAA");
            assert_eq!(value.starts, vec![at(34, altitude_row)]);

            assert!(m.altitude.is_empty(), "not part of the live altitude");
            assert!(m.stats_home_distance.hidden.is_empty());
        }
    }

    #[test]
    fn inav_stats_max_distance_from_home_value_replaced() {
        // label, blank, home icon (part of the label), ':' and the value "477" + SYM_M
        let mut glyphs = row(4, 6, &s("MAX DISTANCE FROM"));
        glyphs.extend(row(4, 24, &[Some(0x10)]));
        glyphs.extend(row(4, 32, &[Some(b':' as u16)]));
        glyphs.extend(row(
            4,
            34,
            &[Some(b'4' as u16), Some(b'7' as u16), Some(b'7' as u16), Some(0x82)],
        ));
        glyphs.extend(stats_row(3, "FLIGHT DISTANCE", 6, 32, &s("3.39")));
        let m = detect(&glyphs, &FcFirmware::Inav);
        assert!(masked(&m.stats_home_distance.hidden, 4, 34..38));
        assert_eq!(m.stats_home_distance.hidden.len(), 4);
        assert_eq!(replacement_text(&m.stats_home_distance), "FCKFAA");
        assert!(
            m.home_distance.is_empty(),
            "the icon in the label is not the live home distance"
        );
        assert!(m.stats_altitude.hidden.is_empty());
    }

    #[test]
    fn inav7_stats_max_distance_replaced_and_traveled_distance_kept() {
        // Layout of a real INAV 7 stats screen: the value is followed by a unit glyph
        let mut glyphs = stats_row(
            3,
            "MAX DISTANCE",
            7,
            24,
            &[Some(b'7' as u16), Some(b'5' as u16), Some(b'3' as u16), Some(0x82)],
        );
        glyphs.extend(stats_row(4, "TRAVELED DISTANCE", 7, 24, &s("11.62")));
        glyphs.extend(stats_row(5, "MAX ALTITUDE", 7, 24, &s("431")));
        let m = detect(&glyphs, &FcFirmware::Inav);

        assert!(masked(&m.stats_home_distance.hidden, 3, 26..30));
        assert_eq!(m.stats_home_distance.hidden.len(), 4, "only the max distance row");
        assert_eq!(replacement_text(&m.stats_home_distance), "FCKFAA");
        assert_eq!(m.stats_altitude.hidden.len(), 3);
    }

    #[test]
    fn inav9_stats_non_hd_distance_from_home_replaced() {
        let mut glyphs = row(4, 6, &s("DISTANCE FROM"));
        glyphs.extend(row(4, 20, &[Some(0x10)]));
        glyphs.extend(row(4, 24, &[Some(b':' as u16), None, Some(b'4' as u16), Some(0x82)]));
        glyphs.extend(stats_row(3, "FLIGHT DISTANCE", 6, 24, &s("3.39")));
        let m = detect(&glyphs, &FcFirmware::Inav);

        assert!(masked(&m.stats_home_distance.hidden, 4, 26..28));
        assert_eq!(m.stats_home_distance.hidden.len(), 2);
        assert_eq!(replacement_text(&m.stats_home_distance), "FCKFAA");
    }

    #[test]
    fn gps_text_is_drawn_once_on_the_latitude_row() {
        let mut lat = vec![Some(0x03)];
        lat.extend(s("52.1234567"));
        let mut lon = vec![Some(0x04)];
        lon.extend(s("18.1234567"));
        let mut glyphs = row(2, 4, &lat);
        glyphs.extend(row(3, 4, &lon));
        let m = detect(&glyphs, &FcFirmware::Inav);
        let options = OsdOptions {
            auto_mask_gps: true,
            gps_show_text: true,
            ..Default::default()
        };

        assert!(masked(&m.gps, 3, 4..15), "longitude is still hidden");
        assert!(m.replacements(&options).iter().all(|g| g.grid_position.y == 2));
        assert_eq!(m.replacements(&options).len(), 6);
    }

    #[allow(clippy::field_reassign_with_default)]
    #[test]
    fn custom_text_replaces_gps_coordinates_only_when_selected() {
        let mut cells = vec![Some(0x03)];
        cells.extend(s("52.1234567"));
        let m = detect(&row(2, 4, &cells), &FcFirmware::Inav);
        let mut options = OsdOptions::default();
        options.replacement_text = "my text".to_string();

        options.auto_mask_gps = true;
        assert!(m.replacements(&options).is_empty(), "blank unless selected");
        options.gps_show_text = true;
        let glyphs = m.replacements(&options);
        assert_eq!(
            glyphs.iter().map(|g| g.index as u8 as char).collect::<String>(),
            "MY TEXT"
        );
        assert_eq!(glyphs[0].grid_position, at(4, 2), "starts where the symbol was");
        options.auto_mask_gps = false;
        assert!(m.replacements(&options).is_empty(), "nothing when GPS is shown");
    }

    /// A frame laid out like a real ArduPilot recording with its own symbols. All values are made up.
    fn ardupilot_frame() -> Vec<Glyph> {
        let mut lat = vec![Some(0xA6), None, None];
        lat.extend(s("1"));
        lat.extend([Some(0xC4), Some(0xD1)]);
        lat.extend(s("234567"));
        let mut glyphs = row(16, 38, &lat);
        let mut lon = vec![Some(0xA7), None];
        lon.extend(s("12345+AB67"));
        glyphs.extend(row(17, 38, &lon));
        // Home icon, arrow and 656 m
        let mut home = vec![Some(0xBF), Some(0x68), None];
        home.extend(s("656"));
        home.push(Some(0xB9));
        glyphs.extend(row(1, 23, &home));
        // Altitude 146 m
        let mut altitude = s("146");
        altitude.push(Some(0xB1));
        glyphs.extend(row(10, 40, &altitude));
        glyphs
    }

    #[test]
    fn ardupilot_native_flight_elements() {
        let m = detect(&ardupilot_frame(), &FcFirmware::ArduPilot);
        assert!(masked(&m.gps, 16, 41..50), "latitude");
        assert!(masked(&m.gps, 17, 40..50), "longitude row with PLUS CODE");
        assert!(masked(&m.home_distance, 1, 23..25) && masked(&m.home_distance, 1, 26..30));
        assert!(masked(&m.altitude, 10, 40..44));
        assert_eq!(m.gps_starts, vec![at(38, 16)], "text only on the latitude");
    }

    #[test]
    fn ardupilot_native_stats_replaced_and_travelled_distance_kept() {
        let text_row = |y, text: &str, unit: u16| {
            let mut cells = s(text);
            cells.push(Some(unit));
            row(y, 4, &cells)
        };
        let mut glyphs = text_row(9, "MAX  DIST  1023", 0xB9);
        glyphs.push(Glyph {
            index: 0xBF,
            grid_position: at(8, 9),
        });
        glyphs.extend(text_row(10, "MAX ALT     206", 0xB1));
        glyphs.extend(text_row(8, "TRV A/G     176", 0xBA));
        let m = detect(&glyphs, &FcFirmware::ArduPilot);

        assert_eq!(m.stats_home_distance.hidden.len(), 5);
        assert_eq!(m.stats_altitude.hidden.len(), 4);
        assert!(m.altitude.is_empty(), "the flight rules leave stats rows alone");
        assert!(m.home_distance.is_empty() && m.gps.is_empty());
        assert!(m.stats_altitude.hidden.iter().all(|p| p.y == 10));
    }

    #[test]
    fn ardupilot_plus_code_alone_gets_the_text() {
        let m = detect(&row(5, 10, &s("9F2P4Q7X+8H")), &FcFirmware::ArduPilot);
        assert!(masked(&m.gps, 5, 10..21));
        assert_eq!(m.gps_starts, vec![at(10, 5)]);
        // Too short to be a code
        assert!(detect(&row(5, 10, &s("AB+CD")), &FcFirmware::ArduPilot).gps.is_empty());
    }

    #[test]
    fn ardupilot_symbol_set_is_chosen_from_the_recording() {
        let mut inav_home = vec![Some(0x10), Some(0x13D), None];
        inav_home.extend(s("42"));
        inav_home.push(Some(0x82));
        let m = detect(&row(2, 3, &inav_home), &FcFirmware::ArduPilot);
        assert!(masked(&m.home_distance, 2, 3..5) && masked(&m.home_distance, 2, 6..9));

        let mut betaflight = vec![Some(0x89), None];
        betaflight.extend(s("52.1234567"));
        let m = detect(&row(2, 3, &betaflight), &FcFirmware::ArduPilot);
        assert!(masked(&m.gps, 2, 5..15));
    }

    #[test]
    fn betaflight_stats_rows_replaced() {
        let mut glyphs = stats_row(3, "MAX ALTITUDE", 8, 26, &s("69.0"));
        glyphs.extend(row(3, 32, &[Some(0x0C)])); // SYM_M right after "69.0" (x=28..31)
        glyphs.extend(stats_row(4, "MAX DISTANCE", 8, 26, &s("477")));
        glyphs.extend(stats_row(5, "TOTAL DISTANCE", 8, 26, &s("3.39")));
        let m = detect(&glyphs, &FcFirmware::Betaflight);
        assert!(masked(&m.stats_altitude.hidden, 3, 28..33));
        assert_eq!(m.stats_altitude.hidden.len(), 5);
        assert!(masked(&m.stats_home_distance.hidden, 4, 28..31));
        assert_eq!(m.stats_home_distance.hidden.len(), 3);
    }

    #[test]
    fn partial_stats_label_is_not_matched() {
        // "MAX ALTITUDE" must match completely, e.g. not "MAX ALT" or another label
        let glyphs = stats_row(6, "MAX ALT", 6, 32, &s("69"));
        assert!(detect(&glyphs, &FcFirmware::Inav).is_empty());
    }

    #[test]
    fn options_decide_what_is_hidden_and_replaced() {
        let mut glyphs = stats_row(6, "MAX ALTITUDE", 6, 32, &s("69"));
        let mut cells = vec![Some(0x03)];
        cells.extend(s("52.1"));
        glyphs.extend(row(2, 5, &cells));
        let m = detect(&glyphs, &FcFirmware::Inav);

        let mut options = OsdOptions::default();
        assert!(!m.is_hidden(&at(5, 2), &options), "nothing is hidden by default");
        assert_eq!(m.replacements(&options).len(), 0);

        options.set_faa_mode(true);
        assert!(m.is_hidden(&at(5, 2), &options));
        assert!(m.is_hidden(&at(34, 6), &options));
        assert!(!m.is_hidden(&at(6, 6), &options), "the label is never hidden");
        assert_eq!(m.replacements(&options).len(), 6);

        options.auto_mask_gps = false;
        options.stats_mask_altitude = false;
        assert!(!m.is_hidden(&at(5, 2), &options));
        assert!(!m.is_hidden(&at(34, 6), &options));
        assert_eq!(m.replacements(&options).len(), 0);
    }

    #[test]
    fn unsupported_firmware_masks_nothing() {
        let m = detect(&row(0, 0, &[Some(0x03), Some(b'5' as u16)]), &FcFirmware::Kiss);
        assert!(m.is_empty());
    }
}
