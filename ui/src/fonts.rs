//! Which OSD font is used. INAV and ArduPilot recordings have a built-in font, and a font that the
//! user loads replaces it for that firmware only.

use std::path::PathBuf;

use backend::{font::FontFile, osd::FcFirmware};

use crate::WalksnailOsdTool;

const INAV_FONT: &[u8] = include_bytes!("../../resources/fonts/osd/INAV_36.png");
const ARDUPILOT_FONT: &[u8] = include_bytes!("../../resources/fonts/osd/WS_ardu_36.png");

/// The fonts that the user has chosen.
#[derive(Debug, Default, Clone)]
pub struct UserFonts {
    pub inav: Option<PathBuf>,
    pub ardupilot: Option<PathBuf>,
    /// For firmware without a built-in font
    pub other: Option<PathBuf>,
    /// Loaded before there was an OSD file, so it is not known yet which firmware it is for
    pub unassigned: Option<PathBuf>,
}

/// The built-in font of a firmware and the name it is shown with.
fn built_in(firmware: &FcFirmware) -> Option<(&'static str, &'static [u8])> {
    match firmware {
        FcFirmware::Inav => Some(("built-in INAV", INAV_FONT)),
        FcFirmware::ArduPilot => Some(("built-in ArduPilot", ARDUPILOT_FONT)),
        _ => None,
    }
}

impl UserFonts {
    fn for_firmware(&mut self, firmware: &FcFirmware) -> &mut Option<PathBuf> {
        match firmware {
            FcFirmware::Inav => &mut self.inav,
            FcFirmware::ArduPilot => &mut self.ardupilot,
            _ => &mut self.other,
        }
    }

    /// Remember a font the user loaded, for the firmware of the loaded OSD file if there is one.
    pub fn choose(&mut self, path: PathBuf, firmware: Option<&FcFirmware>) {
        match firmware {
            Some(firmware) => *self.for_firmware(firmware) = Some(path),
            None => {
                self.other = Some(path.clone());
                self.unassigned = Some(path);
            }
        }
    }

    /// The font for a recording: the user's choice, else the built-in one.
    pub fn font_for(&mut self, firmware: Option<&FcFirmware>) -> Option<FontFile> {
        let Some(firmware) = firmware else {
            return self.other.clone().and_then(|path| FontFile::open(path).ok());
        };
        if let Some(path) = self.unassigned.take() {
            *self.for_firmware(firmware) = Some(path);
        }
        // A chosen file that has been moved or deleted falls back to the built-in font
        self.for_firmware(firmware)
            .clone()
            .and_then(|path| FontFile::open(path).ok())
            .or_else(|| built_in(firmware).and_then(|(name, data)| FontFile::from_bytes(name, data).ok()))
    }
}

impl WalksnailOsdTool {
    /// Select the font that belongs to the loaded OSD file.
    pub fn apply_font(&mut self) {
        let firmware = self.osd_file.as_ref().map(|osd| &osd.fc_firmware);
        self.font_file = self.user_fonts.font_for(firmware);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_fonts_are_valid_and_used_by_default() {
        for firmware in [FcFirmware::Inav, FcFirmware::ArduPilot] {
            let font = UserFonts::default().font_for(Some(&firmware)).unwrap();
            assert_eq!(font.character_count, 512);
        }
        assert!(UserFonts::default().font_for(Some(&FcFirmware::Betaflight)).is_none());
    }

    #[test]
    fn a_chosen_font_only_applies_to_its_firmware() {
        let mut fonts = UserFonts::default();
        fonts.choose("a.png".into(), Some(&FcFirmware::Inav));
        assert_eq!(fonts.inav, Some("a.png".into()));
        assert_eq!(fonts.ardupilot, None);

        fonts.choose("b.png".into(), None);
        fonts.font_for(Some(&FcFirmware::ArduPilot));
        assert_eq!(fonts.ardupilot, Some("b.png".into()));
        assert_eq!(fonts.inav, Some("a.png".into()));
    }
}
