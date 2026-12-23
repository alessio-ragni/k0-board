//! The box one writes to Claude in. There is one, wherever it stands: the message box at the bottom
//! of a session, one's own words on a question, and the reason for a No to a permission. The list
//! under `/` and `@`, the pictures and what is drawn on them, the files dropped or pasted, the lists
//! that write themselves: whatever is added here is in all of them. What sets one apart from another
//! is said by its [`Kind`], and nowhere else.

use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InlineToken, TextareaState};
use gpui_kit::*;
use k0_engine::commands::{self, Typed};
use k0_engine::links;
use k0_engine::wire::{self, Picture};

use crate::drawing::DrawingView;
use crate::memory;

/// What a box is for: everything that is not the same in all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A message to Claude.
    Message,
    /// One's own words on a question.
    Answer,
    /// Why not, or what to do instead, on a permission.
    No,
}

impl Kind {
    /// The fewest and the most lines it shows.
    fn lines(self) -> (usize, usize) {
        if self == Kind::Message { (2, 14) } else { (1, 8) }
    }

    /// Enter ends what is written; Shift and Enter starts a line. A No has its button.
    fn ends_with_enter(self) -> bool {
        self != Kind::No
    }

    /// What k0 does itself and the settings are commands only in a message, and only there is a
    /// command sent as soon as it is picked: Claude reads an answer, it does not run it.
    pub fn commands(self) -> bool {
        self == Kind::Message
    }
}

/// Which of the session's boxes: the message box, or the `n`th on the card of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoxId {
    Message,
    Card { id: String, n: usize },
}

impl BoxId {
    /// The name of one of its pictures' elements: a card's never has that of the message box's.
    pub fn element(&self, what: &'static str, n: usize) -> ElementId {
        match self {
            BoxId::Message => (what, n).into(),
            BoxId::Card { .. } => SharedString::from(format!("own-{what}-{n}")).into(),
        }
    }
}

pub struct WritingBox {
    pub kind: Kind,
    pub input: Entity<TextareaState>,
    /// The pictures pasted in it, each with the number of its `[Image n]` in the text.
    pub pictures: Vec<(usize, Arc<Image>)>,
    pub next_picture: usize,
    /// What is drawn on them, and whether one of them has the conversation's place to be drawn on.
    pub drawing: Option<Entity<DrawingView>>,
    pub drawing_open: bool,
    /// The last thing done was on a picture, not in the box: Undo is for the picture.
    pub drew_last: bool,
    /// The line picked in the list under `/` or `@`.
    pub chosen: usize,
    /// What was in the box when Esc put the list away: it stays away until the text changes.
    pub put_away: Option<String>,
    /// The box as it was left by the last thing typed, and the cursor in it: the list opens for
    /// what is being typed, not for a command the cursor merely goes by.
    pub typed_at: Option<(String, usize)>,
    /// Where it was last drawn: the list is placed inside it, and goes where it goes.
    pub drawn: Rc<Cell<Bounds<Pixels>>>,
}

impl WritingBox {
    pub fn new(kind: Kind, hint: &'static str, window: &mut Window, cx: &mut App) -> Self {
        let (fewest, most) = kind.lines();
        let input = cx.new(|cx| {
            let mut input = TextareaState::new(window, cx).auto_grow(fewest, most).placeholder(hint);
            input.set_submit_on_enter(kind.ends_with_enter(), cx);
            input
        });
        WritingBox {
            kind,
            input,
            pictures: Vec::new(),
            next_picture: 1,
            drawing: None,
            drawing_open: false,
            drew_last: false,
            chosen: 0,
            put_away: None,
            typed_at: None,
            drawn: Rc::default(),
        }
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.input.read(cx).value().is_empty()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// What is being typed where the cursor is, if a list can be offered for it.
    pub fn typing(&self, cx: &App) -> Option<Typed> {
        let input = self.input.read(cx);
        let (text, cursor) = self.typed_at.as_ref()?;
        if input.cursor() != *cursor || !input.selected_range().is_empty() || input.value().as_ref() != text.as_str() {
            return None;
        }
        commands::typing(text, *cursor)
    }

    /// The pictures whose `[Image n]` is still in the text, in the order the text names them.
    pub fn named_pictures(&self, cx: &App) -> Vec<(Range<usize>, usize)> {
        let input = self.input.read(cx);
        let mut named: Vec<(Range<usize>, usize)> = input
            .tokens()
            .iter()
            .filter_map(|span| {
                let n = span.token().id().strip_prefix("picture-")?.parse().ok()?;
                self.pictures.iter().any(|(p, _)| *p == n).then(|| (span.range(), n))
            })
            .collect();
        named.sort_by_key(|(range, _)| range.start);
        named
    }

    /// A picture whose `[Image n]` was deleted from the text is gone too. True when one went.
    pub fn forget_unnamed_pictures(&mut self, cx: &App) -> bool {
        if self.pictures.is_empty() {
            return false;
        }
        let named: Vec<usize> = self.named_pictures(cx).into_iter().map(|(_, n)| n).collect();
        let before = self.pictures.len();
        self.pictures.retain(|(n, _)| named.contains(n));
        self.pictures.len() != before
    }

    /// What goes to Claude: the text, and its pictures in the order it names them, numbered from
    /// `first`, each written in the text as `mark` says. Drawn on, a picture goes with what was
    /// drawn, and the text ends with what the numbers on it are.
    pub fn said(
        &self,
        first: usize,
        cx: &App,
        mut mark: impl FnMut(usize, &Picture) -> Result<String, String>,
    ) -> Result<(String, Vec<Picture>), String> {
        let raw = self.text(cx);
        let mut text = String::with_capacity(raw.len());
        let (mut pictures, mut going) = (Vec::new(), Vec::new());
        let mut from = 0;
        for (range, n) in self.named_pictures(cx) {
            let Some((_, image)) = self.pictures.iter().find(|(p, _)| *p == n) else { continue };
            let picture = match self.drawing.as_ref().and_then(|d| d.read(cx).finished(n)) {
                Some(bytes) => Picture { media_type: "image/png".into(), bytes },
                None => Picture { media_type: image.format.mime_type().to_string(), bytes: image.bytes.clone() },
            };
            text.push_str(&raw[from..range.start]);
            text.push_str(&mark(first + pictures.len(), &picture)?);
            from = range.end;
            pictures.push(picture);
            going.push(n);
        }
        text.push_str(&raw[from..]);
        let legend = self.drawing.as_ref().map(|d| d.read(cx).legend(&going, first)).unwrap_or_default();
        Ok((with_legend(text.trim(), &legend), pictures))
    }

    /// What was in it has gone to Claude.
    pub fn clear(&mut self, window: &mut Window, cx: &mut App) {
        self.pictures.clear();
        self.next_picture = 1;
        self.drawing = None;
        self.drawing_open = false;
        self.drew_last = false;
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
    }
}

/// An answer to a card is words only: its picture is kept as a file, and the words say where it is,
/// for Claude to look at.
pub fn keep_picture(n: usize, picture: &Picture) -> Result<String, String> {
    let dir = memory::folder().join("pictures");
    let ext = match picture.media_type.as_str() {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    let file = dir.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&file, &picture.bytes))
        .map_err(|e| format!("{} could not be kept for Claude, so nothing was sent: {e}", wire::picture_mark(n)))?;
    Ok(wire::picture_file(n, &file.display().to_string()))
}

/// Writes a text in a box, the cursor at its end.
pub fn put(input: &Entity<TextareaState>, text: &str, window: &mut Window, cx: &mut App) {
    let line = text.matches('\n').count() as u32;
    let character = text.rsplit('\n').next().unwrap_or_default().encode_utf16().count() as u32;
    input.update(cx, |input, cx| {
        input.set_value(text.to_string(), window, cx);
        input.set_cursor_position(gpui_kit::component::input::Position { line, character }, window, cx);
    });
}

/// Writes the marks in a box where its cursor is, a space after each.
pub fn put_marks(input: &Entity<TextareaState>, marks: Vec<InlineToken>, window: &mut Window, cx: &mut App) {
    input.update(cx, |input, cx| {
        for mark in marks {
            let text = mark.text().clone();
            if input.replace_with_token(mark, window, cx).is_err() {
                // A name with a line break in it: as plain text, on one line.
                input.insert(text.replace(char::is_control, " "), window, cx);
            }
            input.insert(" ", window, cx);
        }
    });
}

/// Something pasted, or dropped from outside the window.
pub enum Brought {
    Picture(Arc<Image>),
    /// A file that is not a picture Claude can be shown, or a folder: it is named, never read.
    File(PathBuf),
}

/// What is on the clipboard besides words: pictures, copied as such or as files, and other files.
pub fn brought(item: &ClipboardItem) -> Vec<Brought> {
    let mut all = Vec::new();
    for entry in &item.entries {
        match entry {
            ClipboardEntry::Image(image) => all.push(Brought::Picture(Arc::new(image.clone()))),
            ClipboardEntry::ExternalPaths(paths) => all.extend(paths.paths().iter().map(|path| {
                let format = match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
                    Some("png") => Some(ImageFormat::Png),
                    Some("jpg" | "jpeg") => Some(ImageFormat::Jpeg),
                    Some("gif") => Some(ImageFormat::Gif),
                    Some("webp") => Some(ImageFormat::Webp),
                    _ => None,
                };
                match format.and_then(|format| Some((format, std::fs::read(path).ok()?))) {
                    Some((format, bytes)) => Brought::Picture(Arc::new(Image::from_bytes(format, bytes))),
                    None => Brought::File(path.clone()),
                }
            })),
            ClipboardEntry::String(_) => {}
        }
    }
    all
}

/// Files dragged in, as if they had been copied and pasted.
pub fn carried(paths: &ExternalPaths) -> ClipboardItem {
    ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(paths.clone())] }
}

/// A file in a box: its name is what is seen, where it is is what Claude reads.
pub fn file_token(path: &Path) -> InlineToken {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    InlineToken::new(format!("file-{}", path.display()), links::file_mark(path)).with_label(format!("[{}]", short_name(&name)))
}

/// A picture in a box.
pub fn picture_token(n: usize) -> InlineToken {
    InlineToken::new(format!("picture-{n}"), wire::picture_mark(n))
}

/// A long name cut in the middle, so that how it begins and what kind of file it is both stay.
fn short_name(name: &str) -> String {
    const LONGEST: usize = 40;
    const END: usize = 12;
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= LONGEST {
        return name.to_string();
    }
    let start: String = letters[..LONGEST - END - 1].iter().collect();
    let end: String = letters[letters.len() - END..].iter().collect();
    format!("{}…{}", start.trim_end(), end.trim_start())
}

/// What a message says, and under it what the numbers on its pictures are. A k0 action stays the last
/// thing it says.
fn with_legend(text: &str, legend: &str) -> String {
    if legend.is_empty() {
        return text.to_string();
    }
    let action = commands::ending(text).unwrap_or_default();
    let said = text[..text.len() - action.len()].trim_end();
    [said, legend, action].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_file_name_keeps_its_ends() {
        assert_eq!(super::short_name("notes.pdf"), "notes.pdf");
        let long = "245_PN Agenda Nord 2026-27 INIZIO corso_KET_venerd_261216_153553.pdf";
        assert_eq!(super::short_name(long), "245_PN Agenda Nord 2026-27…6_153553.pdf");
        assert!(super::short_name(&"è".repeat(90)).chars().count() <= 40);
    }
}
