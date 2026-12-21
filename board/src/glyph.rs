//! The board's few icons, drawn from the same SVG paths the web board uses, in the same stroke.
//! Painted here rather than loaded as files so they take the colour of whatever they sit in and
//! need no assets from the window that hosts the board.

use gpui_kit::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glyph {
    Edit,
    Delete,
    Plus,
    Minus,
    Fold,
    Knife,
    Globe,
    Dep,
    Tie,
    TieIn,
    TieBoth,
    Flag,
    Keep,
    KeepOn,
    Dirty,
    Push,
    Ok,
    Files,
    Fit,
    Close,
    Sleep,
    Away,
    Nerd,
    Driving,
    Bug,
    Feature,
    Change,
    Question,
    Chore,
    Tag,
}

impl Glyph {
    /// The icon of a story's type: the only table of them. A type a project added has the tag.
    pub fn of_type(kind: &str) -> Glyph {
        match kind {
            "Bug" => Glyph::Bug,
            "Feature" => Glyph::Feature,
            "Change" => Glyph::Change,
            "Question" => Glyph::Question,
            "Chore" => Glyph::Chore,
            _ => Glyph::Tag,
        }
    }
}

/// `(svg path, filled)` pieces in a 24×24 box, and the stroke width.
fn shape(g: Glyph) -> (&'static [(&'static str, bool)], f32) {
    use Glyph::*;
    match g {
        Edit => (&[("M12 20h9", false), ("M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z", false)], 2.0),
        Delete => (&[("M3 6h18", false), ("M8 6V4h8v2", false), ("M19 6l-1 14H6L5 6", false)], 2.0),
        Plus => (&[("M12 5v14M5 12h14", false)], 2.0),
        Minus => (&[("M5 12h14", false)], 2.0),
        Fold => (&[("M8 6l6 6-6 6", false), ("M19 5v14", false)], 2.0),
        Knife => (&[("M10 6h12c-1 5.5-5.5 10-12 10z", false), ("M10 8H4a2 2 0 0 0 0 4h6", false)], 2.0),
        Globe => (
            &[
                ("M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0", false),
                ("M3 12h18", false),
                ("M16 12a4 9 0 1 1-8 0a4 9 0 1 1 8 0", false),
            ],
            2.0,
        ),
        Dep => (
            &[("M10 14l4-4", false), ("M13.5 7.5l1-1a3.5 3.5 0 1 1 5 5l-1 1", false), ("M10.5 16.5l-1 1a3.5 3.5 0 1 1-5-5l1-1", false)],
            2.0,
        ),
        Tie => (
            &[("M7.5 18.5a2 2 0 1 1-4 0a2 2 0 1 1 4 0", true), ("M8 16C11 13 13 11 18 6.5", false), ("M12.5 6h6v6", false)],
            2.0,
        ),
        TieIn => (
            &[("M20.5 18.5a2 2 0 1 1-4 0a2 2 0 1 1 4 0", true), ("M5 5C9 9 11 11 15 15", false), ("M9.5 15.5h6v-6", false)],
            2.0,
        ),
        TieBoth => (&[("M6 18L18 6", false), ("M12 6h6v6", false), ("M12 18H6v-6", false)], 2.0),
        Flag => (&[("M6 21V4", false), ("M6 4.5h11.5l-2.4 3.8 2.4 3.7H6Z", true)], 2.0),
        Keep | KeepOn => (
            &[
                ("M16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0", false),
                ("M12 2.5v2.2M12 19.3v2.2M2.5 12h2.2M19.3 12h2.2M5.3 5.3l1.6 1.6M17.1 17.1l1.6 1.6M5.3 18.7l1.6-1.6M17.1 6.9l1.6-1.6", false),
            ],
            2.0,
        ),
        Dirty => (&[("M17.5 12a5.5 5.5 0 1 1-11 0a5.5 5.5 0 1 1 11 0", true)], 2.0),
        Push => (&[("M12 19V6M6 12l6-6 6 6", false)], 2.4),
        Ok => (&[("M4 12.5l5.5 5.5L20 7", false)], 2.6),
        Files => (&[("M18 11a7 7 0 1 1-14 0a7 7 0 1 1 14 0", false), ("M20 20l-4.2-4.2", false)], 2.0),
        Fit => (&[("M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5", false)], 2.0),
        Close => (&[("M6 6l12 12M18 6L6 18", false)], 2.0),
        Sleep => (&[("M14 4h5l-5 6h5", false), ("M4 12h8l-8 8h8", false)], 2.0),
        Away => (
            &[
                ("M11.6 21.5c0-4.6.8-8.2 2.1-11.2", false),
                ("M13.7 10.3c-2.5-1.7-5.4-1.5-7.5.4", false),
                ("M13.7 10.3c-1.4-2.7-3.8-4.1-6.4-3.9", false),
                ("M13.7 10.3c.4-3 2.3-5.2 4.9-5.8", false),
                ("M13.7 10.3c2.6-1.2 5.4-.6 7.2 1.4", false),
            ],
            2.0,
        ),
        Nerd => (
            &[
                ("M21.5 12a9.5 9.5 0 1 1-19 0a9.5 9.5 0 1 1 19 0", false),
                ("M11 10.4a2.8 2.8 0 1 1-5.6 0a2.8 2.8 0 1 1 5.6 0", false),
                ("M18.6 10.4a2.8 2.8 0 1 1-5.6 0a2.8 2.8 0 1 1 5.6 0", false),
                ("M11 10.4h2", false),
                ("M8.6 16.4q3.4 2 6.8 0", false),
            ],
            2.0,
        ),
        Driving => (
            &[
                ("M5 17h14", false),
                ("M4 17v-4.2a2 2 0 0 1 .2-.9l1.9-3.8A2 2 0 0 1 7.9 7h8.2a2 2 0 0 1 1.8 1.1l1.9 3.8a2 2 0 0 1 .2.9V17", false),
                ("M4 17v2h2v-2", false),
                ("M18 17v2h2v-2", false),
                ("M8.5 13.5a1 1 0 1 1-2 0a1 1 0 1 1 2 0", true),
                ("M17.5 13.5a1 1 0 1 1-2 0a1 1 0 1 1 2 0", true),
            ],
            2.0,
        ),
        Bug => (
            &[
                ("M16.5 14a4.5 6 0 1 1-9 0a4.5 6 0 1 1 9 0", false),
                ("M12 11v9", false),
                ("M9.8 6L8 3.5M14.2 6L16 3.5", false),
                ("M7.5 12L4 10M16.5 12L20 10M7.5 15H3.5M16.5 15H20.5M8.2 17.5L5 20M15.8 17.5L19 20", false),
            ],
            2.0,
        ),
        Feature => (&[("M12 3Q12.8 11.2 21 12Q12.8 12.8 12 21Q11.2 12.8 3 12Q11.2 11.2 12 3Z", false)], 2.0),
        Change => (&[("M4 8h16M16 4l4 4-4 4", false), ("M20 16H4M8 12l-4 4 4 4", false)], 2.0),
        Question => (
            &[
                ("M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0", false),
                ("M9.3 9.5C9.3 6.2 14.7 6.2 14.7 9.5C14.7 11.6 12 11.8 12 13.8", false),
                ("M12.6 17a0.6 0.6 0 1 1-1.2 0a0.6 0.6 0 1 1 1.2 0", true),
            ],
            2.0,
        ),
        Chore => (
            &[(
                "M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76Z",
                false,
            )],
            2.0,
        ),
        Tag => (&[("M4 4h7.5L20 12.5L12.5 20L4 11.5Z", false), ("M9.2 8a1.2 1.2 0 1 1-2.4 0a1.2 1.2 0 1 1 2.4 0", true)], 2.0),
    }
}

/// The glyph, `size` wide and tall, in `color`.
pub fn glyph(g: Glyph, size: impl Into<AbsoluteLength>, color: Hsla) -> impl IntoElement {
    let size = size.into();
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(g, bounds, color, window))
        .flex_none()
        .w(size)
        .h(size)
}

fn paint(g: Glyph, bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let (pieces, width) = shape(g);
    let k = f32::from(bounds.size.width) / 24.0;
    for (d, filled) in pieces {
        // A filled piece of a glyph that is otherwise stroked (the dot, the flag) is stroked too,
        // so its edge matches the rest.
        let fill_too = *filled || (g == Glyph::KeepOn && d.starts_with("M16 12"));
        if fill_too {
            let mut b = PathBuilder::fill();
            trace(&mut b, d, bounds.origin, k);
            if let Ok(p) = b.build() {
                window.paint_path(p, color);
            }
        }
        let mut b = PathBuilder::stroke(px(width * k)).with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width * k,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            miter_limit: 4.0,
        }));
        trace(&mut b, d, bounds.origin, k);
        if let Ok(p) = b.build() {
            window.paint_path(p, color);
        }
    }
}

/// The SVG path mini-language, the part of it the icons use: M L H V C Q A Z, absolute and relative.
fn trace(b: &mut PathBuilder, d: &str, origin: Point<Pixels>, k: f32) {
    let at = |x: f32, y: f32| point(origin.x + px(x * k), origin.y + px(y * k));
    let mut tokens = Tokens::new(d);
    let (mut cx, mut cy) = (0.0f32, 0.0f32);
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    let mut cmd = 'M';
    let mut open = false;
    while let Some(next) = tokens.peek_command() {
        if let Some(c) = next {
            cmd = c;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                let (Some(x), Some(y)) = (tokens.num(), tokens.num()) else { break };
                if open {
                    // A move inside one piece starts a new stroke of the same path.
                }
                (cx, cy) = (ox + x, oy + y);
                (sx, sy) = (cx, cy);
                b.move_to(at(cx, cy));
                open = true;
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                let (Some(x), Some(y)) = (tokens.num(), tokens.num()) else { break };
                (cx, cy) = (ox + x, oy + y);
                b.line_to(at(cx, cy));
            }
            'H' => {
                let Some(x) = tokens.num() else { break };
                cx = ox + x;
                b.line_to(at(cx, cy));
            }
            'V' => {
                let Some(y) = tokens.num() else { break };
                cy = oy + y;
                b.line_to(at(cx, cy));
            }
            'C' => {
                let v: Vec<f32> = (0..6).filter_map(|_| tokens.num()).collect();
                if v.len() < 6 {
                    break;
                }
                let (c1, c2) = (at(ox + v[0], oy + v[1]), at(ox + v[2], oy + v[3]));
                (cx, cy) = (ox + v[4], oy + v[5]);
                b.cubic_bezier_to(at(cx, cy), c1, c2);
            }
            'Q' => {
                let v: Vec<f32> = (0..4).filter_map(|_| tokens.num()).collect();
                if v.len() < 4 {
                    break;
                }
                let c = at(ox + v[0], oy + v[1]);
                (cx, cy) = (ox + v[2], oy + v[3]);
                b.curve_to(at(cx, cy), c);
            }
            'A' => {
                let v: Vec<f32> = (0..7).filter_map(|_| tokens.num()).collect();
                if v.len() < 7 {
                    break;
                }
                (cx, cy) = (ox + v[5], oy + v[6]);
                b.arc_to(point(px(v[0] * k), px(v[1] * k)), px(v[2]), v[3] != 0.0, v[4] != 0.0, at(cx, cy));
            }
            'Z' => {
                b.close();
                (cx, cy) = (sx, sy);
                tokens.skip_command();
            }
            _ => break,
        }
    }
}

struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Tokens<'a> {
    fn new(s: &'a str) -> Self {
        Tokens { s: s.as_bytes(), i: 0 }
    }

    fn skip_space(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b',' | b'\n') {
            self.i += 1;
        }
    }

    /// `None` at the end; `Some(None)` when the next thing is a number (the command repeats).
    fn peek_command(&mut self) -> Option<Option<char>> {
        self.skip_space();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() {
            self.i += 1;
            if c == b'Z' || c == b'z' {
                self.i -= 1;
            }
            Some(Some(c as char))
        } else {
            Some(None)
        }
    }

    fn skip_command(&mut self) {
        self.i += 1;
    }

    fn num(&mut self) -> Option<f32> {
        self.skip_space();
        let start = self.i;
        let mut dot = false;
        if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        if self.i == start {
            return None;
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()
    }
}
