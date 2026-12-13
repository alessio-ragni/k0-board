//! The board's colours: k0's paper and ink, one colour per status, the two signals. Light is the
//! web board's own; dark keeps the notes as paper on a dark desk, a shade quieter.

use gpui_kit::component::{ActiveTheme as _, ThemeMode};
use gpui_kit::*;

/// A size written in the web board's pixels, at its 17px base: it scales with the zoom.
pub fn u(px: f32) -> Rems {
    rems(px / 17.0)
}

/// The app's text size at which the board is drawn at its own sizes: ⌘+ and ⌘− scale it from here.
pub const BASE_TEXT: f32 = 16.0;

/// The column names and the Old and Others lists, in the hand. Noteworthy is a good deal larger
/// than the web board's Caveat at the same size, so these are smaller numbers for the same look.
pub const HAND_COLUMN: f32 = 18.0;
pub const HAND_ROW: f32 = 15.5;

#[derive(Clone, Debug)]
pub struct Look {
    pub dark: bool,
    /// How much bigger than at its own sizes the board's text is, as the app's text size says.
    pub scale: f32,
    /// The face the app writes in; the hand and the monospace stay where k0 puts them.
    pub sans: SharedString,
    pub bg: Hsla,
    pub paper: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub line: Hsla,
    pub hover: Hsla,
    pub alert: Hsla,
    pub calm: Hsla,
    pub warn: Hsla,
    pub keep: Hsla,
    pub heading: Hsla,
    /// Text on a note, which is always paper-coloured.
    pub note_ink: Hsla,
    pub note_soft: Hsla,
    pub shadow: Hsla,
}

impl Look {
    pub fn of(cx: &App) -> Look {
        let dark = cx.theme().mode == ThemeMode::Dark;
        let scale = text_scale(f32::from(cx.theme().font_size));
        let sans = cx.theme().font_family.clone();
        let c = |hex: u32| -> Hsla { rgb(hex).into() };
        if dark {
            Look {
                dark,
                scale,
                sans,
                bg: c(0x1d1c19),
                paper: c(0x26241f),
                ink: c(0xece8dc),
                muted: c(0xa59f8e),
                line: c(0x3a372f),
                hover: c(0x302d27),
                alert: c(0xf08a8a),
                calm: c(0x6fcf8f),
                warn: c(0xf0b062),
                keep: c(0x8fb4f5),
                heading: c(0xc9c2b0),
                note_ink: c(0x2b2b2b),
                note_soft: hsla(0., 0., 0., 0.55),
                shadow: hsla(0., 0., 0., 0.55),
            }
        } else {
            Look {
                dark,
                scale,
                sans,
                bg: c(0xf3f1ea),
                paper: c(0xfffdf7),
                ink: c(0x2b2b2b),
                muted: c(0x7d7869),
                line: c(0xddd8cb),
                hover: c(0xf0ede3),
                alert: c(0xb91c1c),
                calm: c(0x15803d),
                warn: c(0xb45309),
                keep: c(0x1d4ed8),
                heading: c(0x5f5a4e),
                note_ink: c(0x2b2b2b),
                note_soft: hsla(0., 0., 0., 0.5),
                shadow: hsla(0., 0., 0., 0.17),
            }
        }
    }

    /// The signals as they read on paper: a note is always paper, whatever the theme.
    pub fn on_paper(&self) -> Look {
        let c = |hex: u32| -> Hsla { rgb(hex).into() };
        Look { alert: c(0xb91c1c), calm: c(0x15803d), warn: c(0xb45309), keep: c(0x1d4ed8), ink: c(0x2b2b2b), ..self.clone() }
    }

    /// The colour of a note in this status.
    pub fn status(&self, status: &str) -> Hsla {
        let hex = match status {
            "ASK" => 0xfbb4b4,
            "PLANNED" => 0xfdd0a2,
            "IDLE" => 0xfde68a,
            "WORKING" => 0xa9c9f5,
            "PLANNING" => 0xc9dbfb,
            "COMPLETED" => 0xb7e8c4,
            "OUT" => 0xdcd3ee,
            _ => 0xe2dfd6,
        };
        let c: Hsla = rgb(hex).into();
        if self.dark { Hsla { l: c.l * 0.9, s: c.s * 0.85, ..c } } else { c }
    }

    /// A story's state as a pill: the board's own colours.
    pub fn state(&self, state: &str) -> Hsla {
        if state == "Postponed" || state == "Discarded" {
            let c: Hsla = rgb(if state == "Postponed" { 0xd9cdf2 } else { 0xcfcac0 }).into();
            return if self.dark { Hsla { l: c.l * 0.55, ..c } } else { c };
        }
        self.status(match state {
            "Discussed" => "IDLE",
            "Planned" => "PLANNED",
            "Working" => "WORKING",
            "Review" => "ASK",
            "Done" => "COMPLETED",
            _ => "BACKLOG",
        })
    }

    /// The epic's own colours: the chip, its text, the bar.
    pub fn epic(&self, hue: f32) -> (Hsla, Hsla, Hsla, Hsla) {
        let h = hue / 360.0;
        if self.dark {
            (hsla(h, 0.30, 0.26, 1.), hsla(h, 0.55, 0.82, 1.), hsla(h, 0.20, 0.30, 1.), hsla(h, 0.52, 0.60, 1.))
        } else {
            (hsla(h, 0.58, 0.88, 1.), hsla(h, 0.55, 0.26, 1.), hsla(h, 0.28, 0.87, 1.), hsla(h, 0.52, 0.46, 1.))
        }
    }

    /// A text size of the board's bars and panels, at the app's text size.
    pub fn t(&self, size: f32) -> Pixels {
        px(size * self.scale)
    }

    pub fn mono(&self) -> SharedString {
        "Menlo".into()
    }

    /// The hand the column names are written in. Caveat on the web; the closest the Mac carries.
    pub fn hand(&self) -> SharedString {
        "Noteworthy".into()
    }
}

/// The board's text against the app's: 1 at the app's default size, larger with ⌘+.
pub fn text_scale(app_font_size: f32) -> f32 {
    (app_font_size / BASE_TEXT).clamp(0.6, 1.8)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_board_follows_the_text_size() {
        assert_eq!(super::text_scale(16.), 1.0);
        assert_eq!(super::text_scale(20.), 1.25);
        assert_eq!(super::text_scale(4.), 0.6);
        assert!(super::HAND_COLUMN < 23. && super::HAND_ROW < 22., "smaller than they were");
    }
}
