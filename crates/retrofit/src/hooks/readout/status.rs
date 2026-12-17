//! Whether a readout number shows the game keeping up, coloured like the game's own HUD bars (sampled from its 1080p
//! skin): the food bar's yellow for a warning, the damage bar's red for worse. The text and the strips use the same
//! thresholds.

/// The game's tick rate; below it the world runs slow.
const GAME_TICKS_PER_SECOND: u64 = 40;
/// Three quarters of the game's rate.
const SERIOUS_TICKS_PER_SECOND: u64 = 30;
/// A frame longer than this means fewer than 30 frames a second, which players notice. A warning at 16.7 ms would
/// colour every window of a game held at 60 by vsync.
const SLOW_FRAME_MS: f64 = 1000.0 / 30.0;
/// A frame this long or longer is a hitch; the frame strip's scale tops out here.
pub const HITCH_MS: f64 = 50.0;

/// The colours of the game's food bar and damage bar.
const WARNING: [u8; 3] = [0xfe, 0xc7, 0x2e];
const CRITICAL: [u8; 3] = [0xe5, 0x2c, 0x2c];
/// Alpha for a fine bar or dot: the box's white, slightly faded, so the coloured ones stand out.
const FINE_ALPHA: f32 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Fine,
    Warning,
    Critical,
}

/// MyGUI colour tag that switches back to the box's white after a coloured part.
pub const INK_TAG: &str = "#ffffff";

impl Status {
    /// The tick rate's status, judged by the whole number the line shows: 39.6 reads as 40 and is fine.
    pub fn of_ticks(whole: u64) -> Self {
        if whole < SERIOUS_TICKS_PER_SECOND {
            Self::Critical
        } else if whole < GAME_TICKS_PER_SECOND {
            Self::Warning
        } else {
            Self::Fine
        }
    }

    /// The status of a window whose longest frame took `ms`.
    pub fn of_frame(ms: f64) -> Self {
        if ms >= HITCH_MS {
            Self::Critical
        } else if ms > SLOW_FRAME_MS {
            Self::Warning
        } else {
            Self::Fine
        }
    }

    /// MyGUI's colour tag for text of this status (`#RRGGBB` starts a colour in a caption); `None` for fine text, which
    /// keeps the box's white.
    pub fn tag(self) -> Option<&'static str> {
        match self {
            Self::Fine => None,
            Self::Warning => Some("#fec72e"),
            Self::Critical => Some("#e52c2c"),
        }
    }

    /// The RGBA colour a strip draws a bar or dot of this status in.
    pub fn colour(self) -> [f32; 4] {
        let [red, green, blue] = match self {
            Self::Fine => return [1.0, 1.0, 1.0, FINE_ALPHA],
            Self::Warning => WARNING,
            Self::Critical => CRITICAL,
        };
        let channel = |byte: u8| f32::from(byte) / 255.0;
        [channel(red), channel(green), channel(blue), 1.0]
    }
}

/// A rate rounded to a whole number, as players read a counter: 39.6 ticks a second is 40.
pub fn whole(rate: f64) -> u64 {
    rate.round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_warns_past_30_a_second_and_is_critical_from_a_hitch() {
        assert_eq!(Status::of_frame(16.7), Status::Fine);
        assert_eq!(Status::of_frame(SLOW_FRAME_MS), Status::Fine);
        assert_eq!(Status::of_frame(33.4), Status::Warning);
        assert_eq!(Status::of_frame(49.9), Status::Warning);
        assert_eq!(Status::of_frame(HITCH_MS), Status::Critical);
        assert_eq!(Status::of_frame(f64::NAN), Status::Fine);
    }

    #[test]
    fn the_strips_colours_are_the_text_tags_with_a_fine_white_faded() {
        assert_eq!(Status::Fine.colour(), [1.0, 1.0, 1.0, FINE_ALPHA]);
        for status in [Status::Warning, Status::Critical] {
            let [red, green, blue, alpha] = status.colour();
            let byte = |channel: f32| (channel * 255.0).round() as u8;
            let tag = format!("#{:02x}{:02x}{:02x}", byte(red), byte(green), byte(blue));
            assert_eq!(status.tag(), Some(tag.as_str()));
            assert_eq!(alpha, 1.0);
        }
        assert_eq!(Status::Fine.tag(), None);
    }
}
