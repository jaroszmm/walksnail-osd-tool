//! Automatic detection of privacy sensitive OSD elements (GPS coordinates and altitude).
//!
//! The `.osd` file only contains glyph indices (a 53x20 grid), not the text that
//! was drawn. Every flight controller firmware prints these elements with a
//! dedicated symbol glyph (for example the "LAT" icon in front of the latitude),
//! so we can find them by looking for that symbol and then also hiding the number
//! glyphs that belong to it.
//!
//! Symbol codes were taken from the firmware sources:
//! - INAV:      `src/main/drivers/osd_symbols.h`
//! - Betaflight:`src/main/osd/osd_symbols.h`
//! - ArduPilot: `AP_OSD_MSP_DisplayPort.cpp` (translates to the INAV font layout)

use std::collections::HashSet;

use super::{
    fc_firmware::FcFirmware,
    frame::{GRID_HEIGHT, GRID_WIDTH},
    glyph::{Glyph, GridPosition},
};

/// Grid positions that should be hidden for one OSD frame.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AutoMasks {
    pub gps: HashSet<GridPosition>,
    pub altitude: HashSet<GridPosition>,
}

struct SymbolSet {
    lat: &'static [u16],
    lon: &'static [u16],
    /// Glyph printed *before* the altitude number (Betaflight). When empty the
    /// altitude is found through its unit glyph that follows the number.
    altitude_prefix: &'static [u16],
    /// Unit glyph printed *after* the altitude number.
    altitude_unit: &'static [u16],
    /// Inclusive glyph ranges that are part of a number besides ASCII digits, '-' and '.'
    extra_number_glyphs: &'static [(u16, u16)],
    /// Maximum number of empty cells between a coordinate symbol and its number
    /// (ArduPilot right-aligns the integer part with spaces).
    coordinate_gap: usize,
}

const INAV: SymbolSet = SymbolSet {
    lat: &[0x03],
    lon: &[0x04],
    altitude_prefix: &[],
    // SYM_ALT_M, SYM_ALT_KM, SYM_ALT_FT, SYM_ALT_KFT
    altitude_unit: &[0x76, 0x77, 0x78, 0x79],
    // SYM_ZERO_HALF_TRAILING_DOT / SYM_ZERO_HALF_LEADING_DOT: digits with the decimal point embedded
    extra_number_glyphs: &[(0xA1, 0xAA), (0xB1, 0xBA)],
    coordinate_gap: 0,
};

const ARDUPILOT: SymbolSet = SymbolSet {
    lat: &[0x03],
    lon: &[0x04],
    altitude_prefix: &[],
    altitude_unit: &[0x76, 0x77, 0x78, 0x79],
    extra_number_glyphs: &[],
    coordinate_gap: 3,
};

const BETAFLIGHT: SymbolSet = SymbolSet {
    lat: &[0x89],
    lon: &[0x98],
    // SYM_ALTITUDE
    altitude_prefix: &[0x7F],
    // SYM_M, SYM_FT
    altitude_unit: &[0x0C, 0x0F],
    extra_number_glyphs: &[],
    coordinate_gap: 0,
};

const MAX_COORDINATE_GLYPHS: usize = 14;
const MAX_ALTITUDE_GLYPHS: usize = 8;

fn symbol_set(firmware: &FcFirmware) -> Option<&'static SymbolSet> {
    match firmware {
        FcFirmware::Inav => Some(&INAV),
        FcFirmware::ArduPilot => Some(&ARDUPILOT),
        FcFirmware::Betaflight => Some(&BETAFLIGHT),
        _ => None,
    }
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

/// Hide a coordinate symbol and the number to the right of it.
fn mask_coordinate(set: &SymbolSet, grid: &Grid, x: i32, y: usize, out: &mut HashSet<GridPosition>) {
    out.insert(pos(x, y));

    // Skip the (optional) padding between the symbol and the number, but only
    // commit to it when a number actually follows.
    let mut cursor = x + 1;
    let mut gap = 0;
    while grid.get(cursor, y) == 0 && gap < set.coordinate_gap {
        cursor += 1;
        gap += 1;
    }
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

/// Find the GPS coordinate and altitude glyphs in one OSD frame.
pub fn detect(glyphs: &[Glyph], firmware: &FcFirmware) -> AutoMasks {
    let mut masks = AutoMasks::default();
    let Some(set) = symbol_set(firmware) else {
        return masks;
    };
    let grid = Grid::new(glyphs);

    for glyph in glyphs {
        let (x, y) = (glyph.grid_position.x as i32, glyph.grid_position.y as usize);
        let index = glyph.index;
        if set.lat.contains(&index) || set.lon.contains(&index) {
            mask_coordinate(set, &grid, x, y, &mut masks.gps);
        } else if !set.altitude_prefix.is_empty() {
            if set.altitude_prefix.contains(&index) {
                mask_altitude_by_prefix(set, &grid, x, y, &mut masks.altitude);
            }
        } else if set.altitude_unit.contains(&index) {
            mask_altitude_by_unit(set, &grid, x, y, &mut masks.altitude);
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

    fn masked(set: &HashSet<GridPosition>, y: u32, xs: std::ops::Range<u32>) -> bool {
        xs.into_iter().all(|x| set.contains(&GridPosition { x, y }))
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
        assert!(!m.altitude.contains(&GridPosition { x: 8, y: 1 }));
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
        assert!(m.gps.contains(&GridPosition { x: 3, y: 6 })); // the symbol
        assert!(masked(&m.gps, 6, 6..16)); // "52.1234567" after the 2 padding cells
        assert_eq!(m.gps.len(), 11);
        assert!(!m.gps.contains(&GridPosition { x: 17, y: 6 }));
    }

    #[test]
    fn ardupilot_symbol_without_number_only_hides_symbol() {
        let m = detect(&row(0, 0, &[Some(0x04), None, None, None, None, Some(b'8' as u16)]), &FcFirmware::ArduPilot);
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
    fn unsupported_firmware_masks_nothing() {
        let m = detect(&row(0, 0, &[Some(0x03), Some(b'5' as u16)]), &FcFirmware::Kiss);
        assert_eq!(m, AutoMasks::default());
    }
}
