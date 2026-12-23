//! Drawing on the pictures of a message: marks made by hand, each with a number and, when the person
//! wants one, a note. The conversation gives its place to the picture; the box stays under it, so
//! what is said while pointing is written there. Claude gets the picture with the marks on it, and a
//! line on each in the text.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use k0_engine::wire;

use crate::desk;

/// The colours of the pen, red first.
const COLOURS: [(&str, u32); 5] = [("Red", 0xe03131), ("Blue", 0x1c7ed6), ("Green", 0x2f9e44), ("Yellow", 0xf5c400), ("Black", 0x1f1f1f)];

/// Strokes begun this soon after the one before, and beside it, are the same mark: the head of an
/// arrow, the second line of a cross.
const SAME_MARK_MS: i64 = 1500;

/// How long the pen rests before the note opens by itself: a mark is often more than one stroke.
const REST: Duration = Duration::from_millis(800);

/// Moved less than this on the screen, it was a click and not a line.
const STILL: f32 = 4.;

type At = (f32, f32);

/// One mark, in the picture's own pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub n: usize,
    /// The number of the picture it is on, as the box knows it.
    pub picture: usize,
    colour: usize,
    /// What the pen drew. Nothing for a point.
    strokes: Vec<Vec<At>>,
    /// Where it begins, or what it points at.
    at: At,
    pub note: String,
    /// When its last stroke ended.
    ended: i64,
}

impl Mark {
    /// Left, top, right, bottom.
    fn edges(&self) -> (f32, f32, f32, f32) {
        self.strokes.iter().flatten().fold((self.at.0, self.at.1, self.at.0, self.at.1), |(l, t, r, b), (x, y)| {
            (l.min(*x), t.min(*y), r.max(*x), b.max(*y))
        })
    }
}

/// The marks of one message. The numbers go on from one picture to the next, and one taken away is
/// not given again: somebody may already have said it.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub all: Vec<Mark>,
    given: usize,
}

impl Marks {
    fn next(&mut self) -> usize {
        self.given += 1;
        self.given
    }

    /// Something pointed at.
    pub fn point(&mut self, picture: usize, colour: usize, at: At, now: i64) -> usize {
        let n = self.next();
        self.all.push(Mark { n, picture, colour, strokes: Vec::new(), at, note: String::new(), ended: now });
        n
    }

    /// A line drawn, from `began` to `now`. True when it is a mark of its own, false when it went on
    /// with the last one.
    pub fn stroke(&mut self, picture: usize, colour: usize, line: Vec<At>, size: (u32, u32), began: i64, now: i64) -> (usize, bool) {
        let air = size.0.max(size.1) as f32 * 0.04;
        if let Some(last) = self.all.last_mut()
            && last.picture == picture
            && last.colour == colour
            && !last.strokes.is_empty()
            && last.note.is_empty()
            && began - last.ended <= SAME_MARK_MS
        {
            let (l, t, r, b) = last.edges();
            if line.iter().any(|(x, y)| *x >= l - air && *x <= r + air && *y >= t - air && *y <= b + air) {
                last.strokes.push(line);
                last.ended = now;
                return (last.n, false);
            }
        }
        let n = self.next();
        let at = line.first().copied().unwrap_or_default();
        self.all.push(Mark { n, picture, colour, strokes: vec![line], at, note: String::new(), ended: now });
        (n, true)
    }

    fn of(&self, picture: usize) -> impl Iterator<Item = &Mark> {
        self.all.iter().filter(move |m| m.picture == picture)
    }
}

/// What is painted for a mark: the same on the screen and in the picture Claude gets.
enum Paint {
    Line { through: Vec<At>, wide: f32, colour: u32, smooth: bool },
    Disc { centre: At, radius: f32, colour: u32 },
}

/// How large the dot with the number is, on a picture of this size.
fn radius(size: (u32, u32)) -> f32 {
    (size.0.max(size.1) as f32 / 110.).max(9.)
}

/// Where the dot with the number goes: at the beginning of a line, and beside what is pointed at,
/// which it must not cover. Always whole inside the picture.
fn dot(mark: &Mark, size: (u32, u32)) -> At {
    let r = radius(size);
    let place = |at: f32, room: f32| {
        let at = if !mark.strokes.is_empty() {
            at
        } else if at - 2.6 * r < 0. {
            at + 1.5 * r
        } else {
            at - 1.5 * r
        };
        at.min(room - r).max(r)
    };
    (place(mark.at.0, size.0 as f32), place(mark.at.1, size.1 as f32))
}

fn painted(mark: &Mark, size: (u32, u32)) -> Vec<Paint> {
    let (r, colour) = (radius(size), COLOURS[mark.colour].1);
    let wide = r * 0.36;
    let centre = dot(mark, size);
    let mut all: Vec<Paint> = mark
        .strokes
        .iter()
        .map(|line| Paint::Line { through: line.clone(), wide, colour, smooth: true })
        .collect();
    if mark.strokes.is_empty() {
        all.push(Paint::Line { through: vec![centre, mark.at], wide, colour, smooth: false });
        all.push(Paint::Disc { centre: mark.at, radius: r * 0.42, colour: 0xffffff });
        all.push(Paint::Disc { centre: mark.at, radius: r * 0.3, colour });
    }
    all.push(Paint::Disc { centre, radius: r, colour: 0xffffff });
    all.push(Paint::Disc { centre, radius: r * 0.88, colour });
    let ink = if COLOURS[mark.colour].0 == "Yellow" { 0x1f1f1f } else { 0xffffff };
    let digits: Vec<u32> = mark.n.to_string().chars().filter_map(|c| c.to_digit(10)).collect();
    let count = digits.len() as f32;
    let tall = r * if digits.len() > 1 { 0.8 } else { 1. };
    let (across, gap) = (tall * 0.6, tall * 0.28);
    let left = centre.0 - (across * count + gap * (count - 1.)) / 2.;
    for (i, digit) in digits.into_iter().enumerate() {
        let from = left + i as f32 * (across + gap);
        all.push(Paint::Line {
            through: shape(digit).into_iter().map(|(x, y)| (from + x * tall, centre.1 + (y - 0.5) * tall)).collect(),
            wide: tall * 0.17,
            colour: ink,
            smooth: false,
        });
    }
    all
}

/// A digit in one line, 0.6 wide and 1 tall: no font is needed to put it in a picture.
fn shape(digit: u32) -> Vec<At> {
    let line: &[At] = match digit {
        0 => &[(0.3, 0.), (0.52, 0.12), (0.6, 0.35), (0.6, 0.65), (0.52, 0.88), (0.3, 1.), (0.08, 0.88), (0., 0.65), (0., 0.35), (0.08, 0.12), (0.3, 0.)],
        1 => &[(0.08, 0.2), (0.36, 0.), (0.36, 1.)],
        2 => &[(0.02, 0.24), (0.1, 0.07), (0.3, 0.), (0.5, 0.07), (0.58, 0.26), (0.5, 0.45), (0., 1.), (0.6, 1.)],
        3 => &[(0.03, 0.1), (0.28, 0.), (0.5, 0.07), (0.57, 0.24), (0.48, 0.41), (0.24, 0.47), (0.5, 0.55), (0.6, 0.74), (0.5, 0.93), (0.27, 1.), (0., 0.9)],
        4 => &[(0.44, 1.), (0.44, 0.), (0., 0.68), (0.62, 0.68)],
        5 => &[(0.54, 0.), (0.1, 0.), (0.05, 0.45), (0.3, 0.38), (0.52, 0.48), (0.6, 0.68), (0.5, 0.9), (0.27, 1.), (0., 0.9)],
        7 => &[(0., 0.), (0.6, 0.), (0.22, 1.)],
        8 => &[
            (0.3, 0.46), (0.1, 0.37), (0.05, 0.22), (0.12, 0.06), (0.3, 0.), (0.48, 0.06), (0.55, 0.22), (0.5, 0.37), (0.3, 0.46),
            (0.08, 0.57), (0., 0.74), (0.09, 0.93), (0.3, 1.), (0.51, 0.93), (0.6, 0.74), (0.52, 0.57), (0.3, 0.46),
        ],
        _ => &[
            (0.5, 0.03), (0.26, 0.12), (0.08, 0.35), (0., 0.65), (0.08, 0.9), (0.3, 1.), (0.52, 0.9), (0.6, 0.68), (0.5, 0.48), (0.3, 0.42),
            (0.1, 0.5), (0.01, 0.65),
        ],
    };
    // A nine is a six upside down.
    line.iter().map(|(x, y)| if digit == 9 { (0.6 - x, 1. - y) } else { (*x, *y) }).collect()
}

/// A picture as it is seen: turned the way a camera says it was held.
fn decoded(bytes: &[u8]) -> Option<image::DynamicImage> {
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let held = decoder.orientation().ok()?;
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(held);
    Some(picture)
}

/// How large a picture is as it is seen. Nothing for one that cannot be read.
fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    use image::ImageDecoder as _;
    use image::metadata::Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    let mut decoder = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (wide, tall) = decoder.dimensions();
    let lying = matches!(decoder.orientation().ok()?, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH);
    (wide > 0 && tall > 0).then_some(if lying { (tall, wide) } else { (wide, tall) })
}

/// The picture with the marks on it, as a PNG as large as it was.
pub fn burn(bytes: &[u8], marks: &[Mark]) -> Option<Vec<u8>> {
    use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};
    let picture = decoded(bytes)?.into_rgba8();
    let size = picture.dimensions();
    let mut data = picture.into_raw();
    for p in data.chunks_exact_mut(4).filter(|p| p[3] != 255) {
        let seen = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * seen + 127) / 255) as u8;
        }
    }
    let mut map = Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(size.0, size.1)?)?;
    let paint = |colour: u32| {
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        paint.set_color_rgba8((colour >> 16) as u8, (colour >> 8) as u8, colour as u8, 255);
        paint
    };
    for one in marks.iter().flat_map(|m| painted(m, size)) {
        match one {
            Paint::Disc { centre, radius, colour } => {
                if let Some(path) = PathBuilder::from_circle(centre.0, centre.1, radius) {
                    map.fill_path(&path, &paint(colour), FillRule::Winding, Transform::identity(), None);
                }
            }
            Paint::Line { through, wide, colour, smooth } => {
                let mut path = PathBuilder::new();
                for step in steps(&through, smooth) {
                    match step {
                        Step::To(p) if path.is_empty() => path.move_to(p.0, p.1),
                        Step::To(p) => path.line_to(p.0, p.1),
                        Step::Round(by, p) => path.quad_to(by.0, by.1, p.0, p.1),
                    }
                }
                if let Some(path) = path.finish() {
                    let stroke = Stroke { width: wide, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                    map.stroke_path(&path, &paint(colour), &stroke, Transform::identity(), None);
                }
            }
        }
    }
    let mut data = map.take();
    for p in data.chunks_exact_mut(4).filter(|p| p[3] != 255 && p[3] != 0) {
        let seen = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * 255 + seen / 2) / seen).min(255) as u8;
        }
    }
    let mut out = Cursor::new(Vec::new());
    image::RgbaImage::from_raw(size.0, size.1, data)?.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// A line, one piece after the other: the first is where it starts.
enum Step {
    To(At),
    /// A curve pulled by the first point, to the second.
    Round(At, At),
}

/// What the hand drew goes through the middle of its points, so that it has no corners.
fn steps(through: &[At], smooth: bool) -> Vec<Step> {
    if !smooth || through.len() < 3 {
        return through.iter().map(|p| Step::To(*p)).collect();
    }
    let mut all = vec![Step::To(through[0])];
    for pair in through[1..].windows(2) {
        all.push(Step::Round(pair[0], ((pair[0].0 + pair[1].0) / 2., (pair[0].1 + pair[1].1) / 2.)));
    }
    all.push(Step::To(through[through.len() - 1]));
    all
}

/// What the text says of the marks: which number is on which picture, where, and its note. `pictures`
/// are those that go, in order, each with the number the box knows it by and its size; the first of
/// them is `[Image first]` in the text.
pub fn legend(marks: &Marks, pictures: &[(usize, Option<(u32, u32)>)], first: usize) -> String {
    let mut lines = Vec::new();
    for mark in &marks.all {
        let Some(place) = pictures.iter().position(|(n, _)| *n == mark.picture) else { continue };
        let Some(size) = pictures[place].1 else { continue };
        let part = |at: f32, of: u32| (at / of as f32 * 100.).round().clamp(0., 100.) as u32;
        let (l, t, r, b) = mark.edges();
        let (l, r, t, b) = (part(l, size.0), part(r, size.0), part(t, size.1), part(b, size.1));
        let span = |from: u32, to: u32| if from == to { format!("{from}%") } else { format!("{from}–{to}%") };
        let what = if mark.strokes.is_empty() { "a point" } else { "drawn" };
        let mut line = format!("({}) {what} on {}, {} across, {} down", mark.n, wire::picture_mark(place + first), span(l, r), span(t, b));
        let note = mark.note.split_whitespace().collect::<Vec<_>>().join(" ");
        if !note.is_empty() {
            line.push_str(&format!(": {note}"));
        }
        lines.push(line);
    }
    if lines.is_empty() { String::new() } else { format!("The numbers on the pictures:\n{}", lines.join("\n")) }
}

/// What is done here that the session has to see to.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawingEvent {
    /// Put away: everything drawn stays.
    Close,
    /// The keyboard goes back to the box.
    ToBox,
}

struct OnIt {
    n: usize,
    picture: Arc<Image>,
    /// Nothing for a kind of picture that cannot be read: it is not drawn on.
    size: Option<(u32, u32)>,
}

/// The pen is down.
struct Live {
    line: Vec<At>,
    /// Where it went down on the screen, and whether it has gone anywhere since.
    from: Point<Pixels>,
    moved: bool,
    began: i64,
}

struct Note {
    n: usize,
    words: Entity<TextareaState>,
    _said: Subscription,
}

pub struct DrawingView {
    pictures: Vec<OnIt>,
    shown: usize,
    marks: Marks,
    colour: usize,
    live: Option<Live>,
    note: Option<Note>,
    /// Where the picture has its room, as last drawn.
    room: Rc<Cell<Bounds<Pixels>>>,
    /// Each picture with its marks on it, made while the person goes on, and how many changes it
    /// had seen.
    burned: HashMap<usize, (u64, Vec<u8>)>,
    changes: u64,
    making: Option<Task<()>>,
    opening: Option<Task<()>>,
}

impl EventEmitter<DrawingEvent> for DrawingView {}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl DrawingView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.notify();
        DrawingView {
            pictures: Vec::new(),
            shown: 0,
            marks: Marks::default(),
            colour: 0,
            live: None,
            note: None,
            room: Rc::default(),
            burned: HashMap::new(),
            changes: 0,
            making: None,
            opening: None,
        }
    }

    /// The pictures the box has now. The marks on one that went away go with it.
    pub fn follow(&mut self, pictures: &[(usize, Arc<Image>)], cx: &mut Context<Self>) {
        let mut before = std::mem::take(&mut self.pictures);
        self.pictures = pictures
            .iter()
            .map(|(n, picture)| match before.iter().position(|p| p.n == *n) {
                Some(at) => before.swap_remove(at),
                None => OnIt { n: *n, picture: picture.clone(), size: size_of(&picture.bytes) },
            })
            .collect();
        let there = |n: usize| pictures.iter().any(|(p, _)| *p == n);
        self.marks.all.retain(|m| there(m.picture));
        if self.note.as_ref().is_some_and(|note| !self.marks.all.iter().any(|m| m.n == note.n)) {
            self.note = None;
        }
        if !there(self.shown) {
            self.live = None;
            self.shown = self.pictures.last().map_or(0, |p| p.n);
        }
        cx.notify();
    }

    pub fn show(&mut self, n: usize, cx: &mut Context<Self>) {
        if self.shown != n {
            self.put_note_away(cx);
            self.live = None;
            self.shown = n;
            cx.notify();
        }
    }

    pub fn shown(&self) -> usize {
        self.shown
    }

    pub fn marks(&self) -> &Marks {
        &self.marks
    }

    pub fn count(&self, picture: usize) -> usize {
        self.marks.of(picture).count()
    }

    /// The number whose note is open.
    pub fn noting(&self) -> Option<usize> {
        self.note.as_ref().map(|n| n.n)
    }

    pub fn note_focused(&self, window: &Window, cx: &App) -> bool {
        self.note.as_ref().is_some_and(|n| n.words.read(cx).focus_handle(cx).is_focused(window))
    }

    /// The picture as it goes to Claude, when there is something on it.
    pub fn finished(&self, n: usize) -> Option<Vec<u8>> {
        let picture = self.pictures.iter().find(|p| p.n == n)?;
        let marks: Vec<Mark> = self.marks.of(n).cloned().collect();
        if marks.is_empty() {
            return None;
        }
        match self.burned.get(&n) {
            Some((seen, made)) if *seen == self.changes => Some(made.clone()),
            _ => burn(&picture.picture.bytes, &marks),
        }
    }

    pub fn legend(&self, going: &[usize], first: usize) -> String {
        let sizes: Vec<_> = going.iter().map(|n| (*n, self.pictures.iter().find(|p| p.n == *n).and_then(|p| p.size))).collect();
        legend(&self.marks, &sizes, first)
    }

    /// Something is on the pictures, or no longer is: they are made again once the pen rests, so
    /// that sending waits for nothing.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.changes += 1;
        let seen = self.changes;
        self.making = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let Ok(work) = this.update(cx, |this, _| {
                this.pictures
                    .iter()
                    .map(|p| (p.n, p.picture.clone(), this.marks.of(p.n).cloned().collect::<Vec<_>>()))
                    .filter(|(_, _, marks)| !marks.is_empty())
                    .collect::<Vec<_>>()
            }) else {
                return;
            };
            let made = cx
                .background_executor()
                .spawn(async move { work.into_iter().filter_map(|(n, p, marks)| Some((n, burn(&p.bytes, &marks)?))).collect::<Vec<_>>() })
                .await;
            let _ = this.update(cx, |this, _| {
                if this.changes == seen {
                    this.burned = made.into_iter().map(|(n, bytes)| (n, (seen, bytes))).collect();
                }
            });
        }));
        cx.notify();
    }

    /// Where the picture in front is on the screen, and how many of its pixels make one of these.
    fn placed(&self) -> Option<(Bounds<Pixels>, (u32, u32), f32)> {
        let size = self.pictures.iter().find(|p| p.n == self.shown)?.size?;
        let there = crate::uat_view::fitted(size, self.room.get());
        let wide = f32::from(there.size.width);
        (wide > 0.).then(|| (there, size, size.0 as f32 / wide))
    }

    fn down(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // The box keeps the keyboard: what is being said goes there.
        window.prevent_default();
        let Some((there, _, scale)) = self.placed() else { return };
        if !there.contains(&at) {
            return;
        }
        self.opening = None;
        self.put_note_away(cx);
        let p = at - there.origin;
        self.live = Some(Live { line: vec![(f32::from(p.x) * scale, f32::from(p.y) * scale)], from: at, moved: false, began: now_ms() });
        cx.notify();
    }

    fn drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((there, size, scale)) = self.placed() else { return };
        let Some(live) = &mut self.live else { return };
        let gone = at - live.from;
        if !live.moved && f32::from(gone.x).hypot(f32::from(gone.y)) < STILL {
            return;
        }
        live.moved = true;
        let p = at - there.origin;
        live.line.push(((f32::from(p.x) * scale).clamp(0., size.0 as f32), (f32::from(p.y) * scale).clamp(0., size.1 as f32)));
        cx.notify();
    }

    fn up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.live.take() else { return };
        let Some((_, size, _)) = self.placed() else { return };
        let at = live.line[0];
        let (n, fresh) = if live.moved {
            self.marks.stroke(self.shown, self.colour, live.line, size, live.began, now_ms())
        } else {
            let near = radius(size) * 1.3;
            let on = self.marks.of(self.shown).find(|m| {
                let d = dot(m, size);
                (d.0 - at.0).hypot(d.1 - at.1) <= near
            });
            // A number pressed: its note.
            if let Some(n) = on.map(|m| m.n) {
                return self.open_note(n, window, cx);
            }
            (self.marks.point(self.shown, self.colour, at, now_ms()), true)
        };
        self.changed(cx);
        cx.emit(DrawingEvent::ToBox);
        let (began, wait) = (live.began, if live.moved { REST } else { Duration::ZERO });
        self.opening = Some(cx.spawn_in(window, async move |this, cx| {
            // k0 is told when it was made: said out loud meanwhile, the number goes among the
            // words, and the note stays shut so that they go in the box.
            let told = cx.background_executor().spawn(async move { desk::board().pointed(n, began, fresh).unwrap_or(false) });
            let listening = told.await;
            cx.background_executor().timer(wait).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !listening && this.live.is_none() {
                    this.open_note(n, window, cx);
                }
            });
        }));
    }

    fn open_note(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mark) = self.marks.all.iter().find(|m| m.n == n) else { return };
        let said = mark.note.clone();
        let words = cx.new(|cx| {
            let mut words = TextareaState::new(window, cx).auto_grow(1, 5).placeholder("A note, then Enter");
            words.set_submit_on_enter(true, cx);
            words
        });
        words.update(cx, |w, cx| {
            if !said.is_empty() {
                w.set_value(said, window, cx);
            }
            w.focus(window, cx);
        });
        let _said = cx.subscribe_in(&words, window, move |this, words, event, _, cx| match event {
            InputEvent::Change => {
                let said = words.read(cx).value().to_string();
                if let Some(mark) = this.marks.all.iter_mut().find(|m| m.n == n) {
                    mark.note = said;
                }
            }
            InputEvent::PressEnter { shift: false, .. } => this.close_note(cx),
            _ => {}
        });
        self.note = Some(Note { n, words, _said });
        cx.notify();
    }

    fn put_note_away(&mut self, cx: &mut Context<Self>) {
        if self.note.take().is_some() {
            cx.notify();
        }
    }

    /// The note is done: the keyboard goes back to the box.
    pub fn close_note(&mut self, cx: &mut Context<Self>) {
        self.put_note_away(cx);
        cx.emit(DrawingEvent::ToBox);
    }

    fn remove(&mut self, n: usize, cx: &mut Context<Self>) {
        self.marks.all.retain(|m| m.n != n);
        self.opening = None;
        cx.background_executor().spawn(async move { drop(desk::board().not_pointed(n)) }).detach();
        self.changed(cx);
        self.close_note(cx);
    }

    /// The last thing drawn goes: a stroke of a mark, or the mark.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(last) = self.marks.all.last_mut() else { return };
        if last.strokes.len() > 1 {
            last.strokes.pop();
            return self.changed(cx);
        }
        let (n, picture) = (last.n, last.picture);
        self.show(picture, cx);
        self.remove(n, cx);
    }

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let edge = cx.theme().foreground;
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_6()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(wire::picture_mark(self.shown)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Draw, or click on a thing to point at it"),
            )
            .children(COLOURS.iter().enumerate().map(|(i, (name, colour))| {
                div()
                    .id(("pen", i))
                    .role(Role::Button)
                    .aria_label(*name)
                    .test_support()
                    .flex_none()
                    .size(px(22.))
                    .rounded_full()
                    .border_2()
                    .border_color(if self.colour == i { edge } else { transparent_black() })
                    .p(px(2.))
                    .cursor_pointer()
                    .child(div().size_full().rounded_full().bg(rgb(*colour)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.colour = i;
                        cx.notify();
                    }))
            }))
            .child(
                Button::new("drawing-undo")
                    .label("Undo")
                    .small()
                    .ghost()
                    .disabled(self.marks.all.is_empty())
                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
            )
            .child(Button::new("drawing-close").label("Close").small().ghost().on_click(cx.listener(|this, _, _, cx| {
                this.put_note_away(cx);
                cx.emit(DrawingEvent::Close);
            })))
    }

    /// The note of a number, beside it and inside the picture's room.
    fn note_box(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        const WIDE: f32 = 300.;
        const TALL: f32 = 60.;
        let note = self.note.as_ref()?;
        let n = note.n;
        let (there, size, scale) = self.placed()?;
        let mark = self.marks.all.iter().find(|m| m.n == n && m.picture == self.shown)?;
        let (room, centre) = (self.room.get(), dot(mark, size));
        let away = radius(size) / scale + 8.;
        let beside = |at: f32, from: Pixels, start: Pixels, room: Pixels, takes: f32| {
            let at = f32::from(from - start) + at / scale;
            let room = f32::from(room);
            // On the other side when there is no room on this one.
            if at + away + takes > room { (at - away - takes).max(0.) } else { at + away }
        };
        let left = beside(centre.0, there.origin.x, room.origin.x, room.size.width, WIDE);
        let top = beside(centre.1, there.origin.y, room.origin.y, room.size.height, TALL);
        Some(
            div()
                .id("mark-note")
                .test_support()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(WIDE))
                .occlude()
                .flex()
                .items_start()
                .gap_1()
                .p_1()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().popover)
                .shadow_lg()
                .child(div().flex_none().px_1().py_1().font_weight(FontWeight::BOLD).child(format!("({n})")))
                .child(div().flex_1().min_w_0().child(Textarea::new(&note.words).bordered(false)))
                .child(
                    Button::new("mark-remove")
                        .label("×")
                        .small()
                        .ghost()
                        .tooltip("Takes the mark away")
                        .on_click(cx.listener(move |this, _, _, cx| this.remove(n, cx))),
                )
                .into_any_element(),
        )
    }
}

/// A mark on the screen: what `burn` puts in the picture, in the room it has here.
fn paint(all: Vec<Paint>, there: Bounds<Pixels>, scale: f32, window: &mut Window) {
    let on = |p: At| there.origin + point(px(p.0 / scale), px(p.1 / scale));
    for one in all {
        match one {
            Paint::Disc { centre, radius, colour } => {
                let r = px(radius / scale);
                let disc = Bounds::centered_at(on(centre), size(r * 2., r * 2.));
                window.paint_quad(quad(disc, r, rgb(colour), px(0.), transparent_black(), BorderStyle::default()));
            }
            Paint::Line { through, wide, colour, smooth } => {
                let mut path = PathBuilder::stroke(px((wide / scale).max(1.)));
                for (i, step) in steps(&through, smooth).into_iter().enumerate() {
                    match step {
                        Step::To(p) if i == 0 => path.move_to(on(p)),
                        Step::To(p) => path.line_to(on(p)),
                        Step::Round(by, p) => path.curve_to(on(p), on(by)),
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(colour));
                }
            }
        }
    }
}

impl Render for DrawingView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let front = self.pictures.iter().find(|p| p.n == self.shown);
        let (picture, dims) = (front.map(|p| p.picture.clone()), front.and_then(|p| p.size));
        let mut marks: Vec<Mark> = self.marks.of(self.shown).cloned().collect();
        let line = self.live.as_ref().filter(|l| l.moved).map(|l| l.line.clone());
        let pen = COLOURS[self.colour].1;
        marks.sort_by_key(|m| m.n);
        let room = self.room.clone();
        let edge = cx.theme().border;
        let note = self.note_box(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.bar(cx))
            .when(dims.is_none(), |d| {
                d.child(div().px_6().py_2().text_color(cx.theme().muted_foreground).child("This kind of picture cannot be drawn on."))
            })
            .child(
                div()
                    .id("drawing-room")
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .m_3()
                    .cursor(CursorStyle::Crosshair)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.down(e.position, window, cx)))
                    // With Control held, as when one speaks, a click on a Mac is the right button's.
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| this.down(e.position, window, cx)))
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button.is_some() {
                            this.drag(e.position, cx);
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.up(window, cx)))
                    .on_mouse_up(MouseButton::Right, cx.listener(|this, _, window, cx| this.up(window, cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, window, cx| this.up(window, cx)))
                    .on_mouse_up_out(MouseButton::Right, cx.listener(|this, _, window, cx| this.up(window, cx)))
                    .when_some(picture, |d, picture| {
                        d.child(img(picture).absolute().inset_0().size_full().object_fit(ObjectFit::ScaleDown))
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| room.set(bounds),
                            move |bounds, _, window, _| {
                                let Some(dims) = dims else { return };
                                let there = crate::uat_view::fitted(dims, bounds);
                                let wide = f32::from(there.size.width);
                                if wide <= 0. {
                                    return;
                                }
                                let scale = dims.0 as f32 / wide;
                                window.paint_quad(quad(there, px(0.), transparent_black(), px(1.), edge, BorderStyle::default()));
                                for mark in &marks {
                                    paint(painted(mark, dims), there, scale, window);
                                }
                                if let Some(through) = line {
                                    let live = Paint::Line { through, wide: radius(dims) * 0.36, colour: pen, smooth: true };
                                    paint(vec![live], there, scale, window);
                                }
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    )
                    .children(note),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::{Marks, burn, dot, legend, radius, size_of};

    const SIZE: (u32, u32) = (1000, 500);

    fn png() -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(SIZE.0, SIZE.1, image::Rgba([255, 255, 255, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn strokes_that_follow_each_other_are_one_mark() {
        let mut m = Marks::default();
        assert_eq!(m.stroke(1, 0, vec![(100., 100.), (100., 200.)], SIZE, 0, 300), (1, true));
        assert_eq!(m.stroke(1, 0, vec![(90., 190.), (100., 200.)], SIZE, 900, 1000), (1, false), "the head of the arrow");
        assert_eq!(m.stroke(1, 0, vec![(700., 100.), (710., 90.)], SIZE, 1200, 1300), (2, true), "far away");
        assert_eq!(m.stroke(1, 0, vec![(700., 100.), (710., 90.)], SIZE, 9000, 9100), (3, true), "much later");
        assert_eq!(m.stroke(1, 1, vec![(700., 100.), (710., 90.)], SIZE, 9200, 9300), (4, true), "another colour");
        assert_eq!(m.stroke(2, 1, vec![(700., 100.), (710., 90.)], SIZE, 9400, 9500), (5, true), "another picture, the numbers go on");
        m.all.last_mut().unwrap().note = "done".into();
        assert_eq!(m.stroke(2, 1, vec![(700., 100.), (710., 90.)], SIZE, 9600, 9700), (6, true), "a note closes it");
        m.all.pop();
        assert_eq!(m.point(2, 0, (1., 1.), 9800), 7, "a number is never given twice");
    }

    #[test]
    fn the_words_say_where_each_number_is() {
        let mut m = Marks::default();
        m.point(4, 0, (250., 100.), 0);
        m.stroke(9, 0, vec![(100., 100.), (200., 400.)], SIZE, 0, 1);
        m.all[1].note = "only\nthe icon".into();
        m.point(5, 0, (1., 1.), 0);
        assert_eq!(
            legend(&m, &[(9, Some(SIZE)), (4, Some(SIZE))], 1),
            "The numbers on the pictures:\n(1) a point on [Image 2], 25% across, 20% down\n(2) drawn on [Image 1], 10–20% across, 20–80% down: only the icon"
        );
        assert_eq!(legend(&Marks::default(), &[(1, Some(SIZE))], 1), "");
    }

    #[test]
    fn the_marks_are_put_in_the_picture() {
        let mut m = Marks::default();
        m.stroke(1, 0, vec![(300., 100.), (400., 100.), (500., 100.)], SIZE, 0, 1);
        m.point(1, 1, (2., 2.), 0);
        let made = image::load_from_memory(&burn(&png(), &m.all).unwrap()).unwrap().into_rgba8();
        assert_eq!(made.dimensions(), SIZE);
        assert_eq!(made.get_pixel(450, 100).0, [0xe0, 0x31, 0x31, 255], "the line");
        assert_eq!(made.get_pixel(450, 300).0, [255; 4], "and nothing elsewhere");
        for n in 1..=2 {
            let c = dot(&m.all[n - 1], SIZE);
            let r = radius(SIZE);
            assert!(c.0 >= r && c.1 >= r, "the dot is whole");
        }
        assert!(burn(b"not a picture", &m.all).is_none());
        assert_eq!(size_of(&png()), Some(SIZE));
    }

    #[test]
    fn what_is_pointed_at_is_not_covered() {
        let mut m = Marks::default();
        for at in [(500., 250.), (3., 3.), (997., 497.), (20., 480.)] {
            m.point(1, 0, at, 0);
            let c = dot(m.all.last().unwrap(), SIZE);
            assert!((c.0 - at.0).hypot(c.1 - at.1) > radius(SIZE), "{at:?} under {c:?}");
        }
    }
}
