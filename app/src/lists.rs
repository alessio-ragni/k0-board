//! Lists that write themselves, in every box one writes in: "- " at the start of a line becomes a
//! bullet, Enter after a numbered or bulleted line starts the next one, Enter on an empty one ends
//! the list, Tab and Shift-Tab move a line of the list in and out.
//!
//! What to change is worked out here on the text alone, as an edit to make: the boxes hold pictures
//! as tokens, and an edit in place leaves them be where replacing the whole text would not.

use std::ops::Range;

use gpui_kit::component::input::TextareaState;
use gpui_kit::{App, Entity, Keystroke, Window};

/// What a key does to the text: this range becomes this text, and the cursor goes here (both in
/// bytes of the text before the edit is made, the cursor in the text after it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
    pub cursor: usize,
}

pub const BULLET: &str = "• ";
const INDENT: &str = "    ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Bullet,
    Number(u32),
}

/// The line the cursor is on: where it starts and where it ends.
fn line_at(text: &str, cursor: usize) -> Range<usize> {
    let start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let end = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    start..end
}

/// A line of a list: its indent, its marker, and how long the two are together.
fn item(line: &str) -> Option<(&str, Marker, usize)> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let (indent, rest) = line.split_at(indent_len);
    if rest.starts_with(BULLET) {
        return Some((indent, Marker::Bullet, indent_len + BULLET.len()));
    }
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 && digits <= 3 && rest[digits..].starts_with(". ") {
        let n = rest[..digits].parse().ok()?;
        return Some((indent, Marker::Number(n), indent_len + digits + 2));
    }
    None
}

/// Enter. On a line of a list, with the cursor at its end: the next line of the list, or — on a
/// line with nothing after its marker — the end of the list.
pub fn on_enter(text: &str, cursor: usize) -> Option<Edit> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let line = line_at(text, cursor);
    if cursor != line.end {
        return None;
    }
    let (indent, marker, len) = item(&text[line.clone()])?;
    if text[line.start + len..line.end].trim().is_empty() {
        return Some(Edit { range: line.start..line.end, text: String::new(), cursor: line.start });
    }
    let next = match marker {
        Marker::Bullet => format!("\n{indent}{BULLET}"),
        Marker::Number(n) => format!("\n{indent}{}. ", n + 1),
    };
    Some(Edit { range: cursor..cursor, cursor: cursor + next.len(), text: next })
}

/// Tab moves a line of the list in, Shift-Tab out. Nothing on any other line. A numbered line
/// moved in starts its own list at 1; moved out, it goes on from the list it joins.
pub fn on_tab(text: &str, cursor: usize, out: bool) -> Option<Edit> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let line = line_at(text, cursor);
    let (indent, marker, len) = item(&text[line.clone()])?;
    let new_indent = if out {
        let take = if indent.starts_with('\t') { 1 } else { indent.len().min(INDENT.len()) };
        if take == 0 {
            return None;
        }
        indent[take..].to_string()
    } else {
        format!("{INDENT}{indent}")
    };
    let new_marker = match marker {
        Marker::Bullet => BULLET.to_string(),
        Marker::Number(_) if !out => "1. ".to_string(),
        Marker::Number(_) => format!("{}. ", number_after(text, line.start, &new_indent)),
    };
    let prefix = format!("{new_indent}{new_marker}");
    let cursor = if cursor >= line.start + len {
        // After the marker: it stays by the same words.
        cursor - len + prefix.len()
    } else {
        // In the indent or the marker: it moves with the indent, never past the new marker.
        let shifted = (cursor - line.start + new_indent.len()).saturating_sub(indent.len());
        line.start + shifted.min(prefix.len())
    };
    Some(Edit { range: line.start..line.start + len, text: prefix, cursor })
}

/// The number a line moved out to `indent` takes: one more than the numbered line above it at that
/// indent, 1 when there is none before the list ends.
fn number_after(text: &str, line_start: usize, indent: &str) -> u32 {
    for above in text[..line_start].lines().rev() {
        let Some((at, marker, _)) = item(above) else { break };
        if at.len() < indent.len() {
            break;
        }
        if at == indent {
            return match marker {
                Marker::Number(n) => n + 1,
                Marker::Bullet => 1,
            };
        }
    }
    1
}

/// After something was typed: "- " just written at the start of a line is a bullet.
pub fn on_typed(text: &str, cursor: usize) -> Option<Edit> {
    if cursor < 2 || cursor > text.len() || !text.is_char_boundary(cursor) || !text[..cursor].ends_with("- ") {
        return None;
    }
    let start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[start..cursor - 2];
    if !before.chars().all(|c| c == ' ' || c == '\t') {
        return None;
    }
    Some(Edit { range: cursor - 2..cursor, text: BULLET.into(), cursor: cursor - 2 + BULLET.len() })
}

/// Makes an edit in a box, leaving what is not in its range — pictures included — as it was.
pub fn apply(input: &Entity<TextareaState>, edit: Edit, window: &mut Window, cx: &mut App) {
    input.update(cx, |input, cx| {
        input.set_selected_range(edit.range, cx);
        input.replace(edit.text, window, cx);
        input.set_selected_range(edit.cursor..edit.cursor, cx);
        // Put where the box scrolls to the cursor: a new line of the list is in sight at once.
        let at = input.cursor_position();
        input.set_cursor_position(at, window, cx);
    });
}

/// The keys of a list, pressed in a box: true when the key was for the list and has been done.
/// On a line of a list Shift and Enter does what Enter does: the next line of the list.
pub fn key(input: &Entity<TextareaState>, stroke: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
    let m = &stroke.modifiers;
    if m.control || m.alt || m.platform || m.function {
        return false;
    }
    let (text, cursor, picked) = {
        let i = input.read(cx);
        (i.value().to_string(), i.cursor(), !i.selected_range().is_empty())
    };
    if picked {
        return false;
    }
    let edit = match stroke.key.as_str() {
        "enter" => on_enter(&text, cursor),
        "tab" => on_tab(&text, cursor, m.shift),
        _ => None,
    };
    let Some(edit) = edit else { return false };
    apply(input, edit, window, cx);
    true
}

/// After the text of a box changed: "- " at the start of a line is a bullet.
pub fn typed(input: &Entity<TextareaState>, window: &mut Window, cx: &mut App) {
    let edit = {
        let i = input.read(cx);
        if !i.selected_range().is_empty() {
            return;
        }
        on_typed(i.value().as_ref(), i.cursor())
    };
    if let Some(edit) = edit {
        apply(input, edit, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text after the edit, with `|` where the cursor is.
    fn after(text: &str, edit: Option<Edit>) -> Option<String> {
        let e = edit?;
        let mut out = format!("{}{}{}", &text[..e.range.start], e.text, &text[e.range.end..]);
        out.insert(e.cursor, '|');
        Some(out)
    }

    fn at_end(text: &str) -> usize {
        text.len()
    }

    #[test]
    fn a_dash_becomes_a_bullet_at_the_start_of_a_line() {
        let t = "- ";
        assert_eq!(after(t, on_typed(t, 2)).as_deref(), Some("• |"));
        let t = "first\n  - ";
        assert_eq!(after(t, on_typed(t, t.len())).as_deref(), Some("first\n  • |"));
        // In the middle of a sentence it is a dash.
        let t = "this - ";
        assert_eq!(on_typed(t, t.len()), None);
        assert_eq!(on_typed("-", 1), None);
    }

    #[test]
    fn enter_goes_on_with_the_list() {
        let t = "1. buy bread";
        assert_eq!(after(t, on_enter(t, at_end(t))).as_deref(), Some("1. buy bread\n2. |"));
        let t = "intro\n9. nine";
        assert_eq!(after(t, on_enter(t, at_end(t))).as_deref(), Some("intro\n9. nine\n10. |"));
        let t = "• milk";
        assert_eq!(after(t, on_enter(t, at_end(t))).as_deref(), Some("• milk\n• |"));
        let t = "  • nested";
        assert_eq!(after(t, on_enter(t, at_end(t))).as_deref(), Some("  • nested\n  • |"));
        // A line that is not a list, or a cursor in the middle of one: Enter does what it always did.
        assert_eq!(on_enter("hello", 5), None);
        assert_eq!(on_enter("1. buy bread", 3), None);
        assert_eq!(on_enter("1.5 litres", 10), None);
        assert_eq!(on_enter("2024. a year", 12), None, "a year with a dot is not a list");
    }

    #[test]
    fn enter_on_an_empty_item_ends_the_list() {
        let t = "1. one\n2. ";
        assert_eq!(after(t, on_enter(t, at_end(t))).as_deref(), Some("1. one\n|"));
        let t = "• a\n• ";
        assert_eq!(after(t, on_enter(t, at_end(t))).as_deref(), Some("• a\n|"));
    }

    #[test]
    fn tab_moves_a_line_of_the_list_in_and_out() {
        let t = "• a\n• b";
        assert_eq!(after(t, on_tab(t, at_end(t), false)).as_deref(), Some("• a\n    • b|"));
        let t = "• a\n  • b";
        assert_eq!(after(t, on_tab(t, at_end(t), true)).as_deref(), Some("• a\n• b|"));
        assert_eq!(on_tab("• a", 3, true), None, "nothing to move out");
        assert_eq!(on_tab("plain", 5, false), None, "not a list: Tab does what it always did");
        let t = "1. x";
        assert_eq!(after(t, on_tab(t, 0, false)).as_deref(), Some("    |1. x"));
    }

    #[test]
    fn a_numbered_line_moved_in_starts_at_one_and_out_goes_on() {
        let t = "1. a\n2. b";
        assert_eq!(after(t, on_tab(t, at_end(t), false)).as_deref(), Some("1. a\n    1. b|"));
        let t = "1. a\n  1. b\n  2. c";
        assert_eq!(after(t, on_tab(t, at_end(t), true)).as_deref(), Some("1. a\n  1. b\n2. c|"));
        let t = "1. a\n  4. b";
        assert_eq!(after(t, on_tab(t, at_end(t), true)).as_deref(), Some("1. a\n2. b|"));
    }

    #[test]
    fn cursors_out_of_place_change_nothing() {
        assert_eq!(on_enter("• è", 5), None, "not on a character boundary");
        assert_eq!(on_enter("• a", 99), None);
        assert_eq!(on_tab("• a", 99, false), None);
        assert_eq!(on_typed("- ", 99), None);
    }
}
