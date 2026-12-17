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

/// The names of the repositories — over a column, and in the Old and Others lists — and a note's
/// title, all in the app's own face.
pub const COLUMN_NAME: f32 = 14.5;
pub const REPO_ROW: f32 = 14.0;
pub const NOTE_TITLE: f32 = 15.0;

#[derive(Clone, Debug)]
pub struct Look {
    pub dark: bool,
    /// How much bigger than at its own sizes the board's text is, as the app's text size says.
    pub scale: f32,
    /// The face the app writes in, and the board with it: monospace is only for keys and figures.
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
                bg: c(0x11151e),
                paper: c(0x161b26),
                ink: c(0xd6dbe5),
                muted: c(0x8c96aa),
                line: c(0x2c3445),
                hover: c(0x262e3e),
                alert: c(0xf08a8a),
                calm: c(0x6fcf8f),
                warn: c(0xf0b062),
                keep: c(0x8fb4f5),
                heading: c(0xaeb7c8),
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
        status_colour(status, self.dark)
    }

    /// The colour of an epic's state, as a pill.
    pub fn state(&self, state: &str) -> Hsla {
        self.status(match state {
            "Discussed" => "IDLE",
            "Planned" => "PLANNED",
            "Working" => "WORKING",
            "Review" => "ASK",
            "Done" => "COMPLETED",
            "Postponed" => "POSTPONED",
            "Discarded" => "DISCARDED",
            _ => "BACKLOG",
        })
    }

    /// The epic's own colours: the chip, its text, the bar.
    pub fn epic(&self, hue: f32) -> (Hsla, Hsla, Hsla, Hsla) {
        let h = hue / 360.0;
        let strong = epic_colour(hue, self.dark);
        if self.dark {
            (hsla(h, 0.30, 0.26, 1.), hsla(h, 0.55, 0.82, 1.), hsla(h, 0.20, 0.30, 1.), strong)
        } else {
            (hsla(h, 0.58, 0.88, 1.), hsla(h, 0.55, 0.26, 1.), hsla(h, 0.28, 0.87, 1.), strong)
        }
    }

    /// A text size of the board's bars and panels, at the app's text size.
    pub fn t(&self, size: f32) -> Pixels {
        px(size * self.scale)
    }

    pub fn mono(&self) -> SharedString {
        "Menlo".into()
    }
}

/// The one table of the states' colours: a note's, and the dot, the tab, the bar and the pill of the
/// same story anywhere in the window. A shade quieter in the dark.
pub fn status_colour(status: &str, dark: bool) -> Hsla {
    let hex = match status {
        "STOPPED" => 0xf47c7c,
        "ASK" => 0xfbb4b4,
        "PLANNED" => 0xfdd0a2,
        "IDLE" => 0xfde68a,
        "WORKING" => 0xa9c9f5,
        "PLANNING" => 0xc9dbfb,
        "COMPLETED" => 0xb7e8c4,
        "POSTPONED" | "OUT" => 0xc4a7f0,
        "DISCARDED" => 0x1c1c1c,
        _ => 0xe2dfd6,
    };
    let c: Hsla = rgb(hex).into();
    if dark { Hsla { l: c.l * 0.9, s: c.s * 0.85, ..c } } else { c }
}

/// An epic's own colour, the one of its bar on the board, and of its dot wherever it is named.
pub fn epic_colour(hue: f32, dark: bool) -> Hsla {
    hsla(hue / 360.0, 0.52, if dark { 0.60 } else { 0.46 }, 1.)
}

/// What is written on a state's colour: dark ink, but light on the black of what is not to be done.
pub fn ink_on(colour: Hsla) -> Hsla {
    if colour.l < 0.4 { rgb(0xf3f1ea).into() } else { rgb(0x2b2b2b).into() }
}

/// The edge that keeps a black dot in sight on dark paper. None where the colour is enough.
pub fn rim(status: &str, dark: bool) -> Option<Hsla> {
    (dark && status == "DISCARDED").then(|| rgb(0x8c96aa).into())
}

/// A story's dot.
pub fn dot(status: &str, size: f32, dark: bool) -> Div {
    let d = div().size(px(size)).flex_none().rounded_full().bg(status_colour(status, dark));
    match rim(status, dark) {
        Some(rim) => d.border_1().border_color(rim),
        None => d,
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
    }
}
