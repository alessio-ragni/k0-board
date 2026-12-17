//! k0's own colours: paper, ink, and one colour per state, the ones its notes have on the board.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use k0_engine::conversation::{AskKind, Conversation, Phase};

use crate::settings::ThemeChoice;

/// Light or dark as the settings say — or as the Mac is — then k0's colours and the font.
pub fn apply(cx: &mut App) {
    let settings = crate::settings::get(cx);
    let dark = match settings.theme {
        ThemeChoice::Light => false,
        ThemeChoice::Dark => true,
        ThemeChoice::System => matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
    };
    let mode = if dark { ThemeMode::Dark } else { ThemeMode::Light };
    if !cx.has_global::<Theme>() || cx.global::<Theme>().mode != mode {
        Theme::change(mode, None, cx);
    }
    paint(cx);
}

/// k0's colours over whichever of the two, light or dark, is in force, and the font.
///
/// The dark one is a calm terminal at night: deep navy paper, soft light ink.
pub fn paint(cx: &mut App) {
    let dark = cx.global::<Theme>().mode == ThemeMode::Dark;
    let settings = crate::settings::get(cx);
    Theme::update(cx, |t| {
        t.font_size = px(settings.font_size);
        t.font_family = settings.family();
        let c = &mut t.colors;
        if dark {
            c.background = rgb(0x161b26).into();
            c.foreground = rgb(0xd6dbe5).into();
            c.muted = rgb(0x1f2533).into();
            c.muted_foreground = rgb(0x8c96aa).into();
            c.border = rgb(0x2c3445).into();
            c.accent = rgb(0x262e3e).into();
            c.popover = rgb(0x1c2230).into();
            c.popover_foreground = rgb(0xd6dbe5).into();
            c.title_bar = rgb(0x11151e).into();
            c.title_bar_border = rgb(0x232a38).into();
            // Grey on navy: the library's own is nearly black, and a button would be lost on it.
            c.secondary = rgb(0x323c50).into();
            c.secondary_hover = rgb(0x3b465d).into();
            c.secondary_active = rgb(0x435069).into();
            t.tokens.secondary = c.secondary.into();
            t.tokens.secondary_hover = c.secondary_hover.into();
            t.tokens.secondary_active = c.secondary_active.into();
        } else {
            c.background = rgb(0xfffdf7).into();
            c.foreground = rgb(0x2b2b2b).into();
            c.muted = rgb(0xf3f1ea).into();
            c.muted_foreground = rgb(0x7d7869).into();
            c.border = rgb(0xddd8cb).into();
            c.accent = rgb(0xefece2).into();
            c.popover = rgb(0xfffdf7).into();
            c.popover_foreground = rgb(0x2b2b2b).into();
            c.title_bar = rgb(0xf1eee5).into();
            c.title_bar_border = rgb(0xddd8cb).into();
        }
        // A link is read far more than it is clicked: the colour of the text, with a faint line
        // under it (wavy for a story), and its colour only under the pointer.
        c.link = c.foreground;
        c.link_hover = if dark { rgb(0x9cc0f5) } else { rgb(0x1d4ed8) }.into();
        // A button is always filled, grey when it is not the black one: white with an outline is
        // only for what is picked or written in.
        let (fill, over, down) = (c.secondary, c.secondary_hover, c.secondary_active);
        t.tokens.button = fill.into();
        t.tokens.button_hover = over.into();
        t.tokens.button_active = down.into();
    });
    crate::desk::paint_dots(cx);
    // Everything drawn again in the new size and face, the board included.
    cx.refresh_windows();
}

/// Ink on a state colour: the state colours are light in both themes.
pub fn ink() -> Hsla {
    rgb(0x1f2328).into()
}

/// Ink on any state's colour, the black of what is not to be done too.
pub fn ink_on(colour: Hsla) -> Hsla {
    if colour.l < 0.4 { k0_board_view::look::ink_on(colour) } else { ink() }
}

/// The yellow of a note: what the person wrote.
pub fn note(cx: &App) -> Hsla {
    if cx.global::<Theme>().mode == ThemeMode::Dark { rgb(0x4a4220).into() } else { rgb(0xfdf0b4).into() }
}

/// The yellow of a note, strong enough for an outline.
pub fn note_edge(cx: &App) -> Hsla {
    if cx.global::<Theme>().mode == ThemeMode::Dark { rgb(0xe8c547).into() } else { rgb(0xe0b300).into() }
}

/// Where a session stands, as a person sees it: its phase and, when it waits, what for. A question
/// is red, a plan or a permission orange, as on the board. One whose Claude went away halfway is a
/// stronger red, until somebody goes back to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Off,
    Starting,
    Idle,
    Working,
    /// At work inside a plan.
    Planning,
    Answer,
    Approval,
    Stopped,
}

impl Stand {
    pub fn of(talk: &Conversation) -> Stand {
        // Awake again only because somebody began to type: it is still where it stopped.
        if talk.stopped && matches!(talk.phase, Phase::Off | Phase::Starting | Phase::Idle) {
            return Stand::Stopped;
        }
        match talk.open_ask().map(|ix| &talk.items[ix]) {
            Some(k0_engine::conversation::Item::Ask(ask)) if talk.phase == Phase::Waiting => Stand::asked(&ask.kind),
            _ if talk.phase == Phase::Working && talk.mode == k0_engine::wire::Mode::Plan => Stand::Planning,
            _ => talk.phase.into(),
        }
    }

    pub fn asked(kind: &AskKind) -> Stand {
        match kind {
            AskKind::Questions(_) => Stand::Answer,
            AskKind::Plan(_) | AskKind::Permission { .. } => Stand::Approval,
        }
    }
}

impl From<Phase> for Stand {
    fn from(phase: Phase) -> Stand {
        match phase {
            Phase::Off => Stand::Off,
            Phase::Starting => Stand::Starting,
            Phase::Idle => Stand::Idle,
            Phase::Working => Stand::Working,
            Phase::Waiting => Stand::Answer,
        }
    }
}

/// The board's word for where a session stands: what the colour of its story's note says.
pub fn status(stand: impl Into<Stand>) -> &'static str {
    match stand.into() {
        Stand::Off => "BACKLOG",
        Stand::Starting | Stand::Planning => "PLANNING",
        Stand::Idle => "IDLE",
        Stand::Working => "WORKING",
        Stand::Answer => "ASK",
        Stand::Approval => "PLANNED",
        Stand::Stopped => "STOPPED",
    }
}

/// A status's colour, from the board's one table (`board/src/look.rs`).
pub fn colour(status: &str, cx: &App) -> Hsla {
    k0_board_view::look::status_colour(status, dark(cx))
}

/// The colour of where a session stands.
pub fn state(stand: impl Into<Stand>, cx: &App) -> Hsla {
    colour(status(stand), cx)
}

/// A story's or a session's dot, in the colour of its note.
pub fn dot(status: &str, size: f32, cx: &App) -> Div {
    k0_board_view::look::dot(status, size, dark(cx))
}

fn dark(cx: &App) -> bool {
    cx.try_global::<Theme>().is_some_and(|t| t.mode == ThemeMode::Dark)
}

/// A status's dot written in a text: its colour, and whether only its edge is drawn — black would
/// be lost on dark paper.
pub fn written_dot(status: &str, cx: &App) -> (u32, bool) {
    let rim = k0_board_view::look::rim(status, dark(cx));
    (hex(rim.unwrap_or_else(|| colour(status, cx))), rim.is_some())
}

/// `0xrrggbb`.
pub fn hex(colour: Hsla) -> u32 {
    let c = Rgba::from(colour);
    let part = |v: f32| (v * 255.).round() as u32;
    part(c.r) << 16 | part(c.g) << 8 | part(c.b)
}

/// An epic's own colour, the one it has on the board, by its key.
pub fn epic(key: &str, cx: &App) -> Hsla {
    k0_board_view::look::epic_colour(k0_board_view::logic::epic_hue(key), dark(cx))
}

/// An epic's dot.
pub fn epic_dot(key: &str, size: f32, cx: &App) -> Div {
    div().size(px(size)).flex_none().rounded_full().bg(epic(key, cx))
}

/// A permission mode's colour, as Claude Code paints it: plan teal, edits allowed purple, don't
/// ask red. Asking each time is the plain one, and has none.
pub fn mode(mode: k0_engine::wire::Mode) -> Option<Hsla> {
    use k0_engine::wire::Mode;
    match mode {
        Mode::Plan => Some(rgb(0x2a9d8f).into()),
        Mode::Ask => None,
        Mode::Edits => Some(rgb(0x8b5cf6).into()),
        Mode::Free => Some(rgb(0xdc2626).into()),
    }
}

/// The one face and the one size everything written in the window uses, as the settings say:
/// what is typed, what Claude answers, the tabs, the bars. Monospace is only for code, and for the repository
/// and the branch in a session's bar.
pub fn body(cx: &App) -> (SharedString, Pixels) {
    let theme = cx.global::<Theme>();
    (theme.font_family.clone(), theme.font_size)
}

/// A day of the week that took nearly its share: its number is written in [`ink`].
pub fn near() -> Hsla {
    rgb(0xf2c230).into()
}

/// A day of the week that took more than its share, or less: strong enough for white on them.
pub fn over() -> Hsla {
    rgb(0xc93a32).into()
}

pub fn under() -> Hsla {
    rgb(0x2b8a57).into()
}

/// A box ticked or not, with what it does beside it.
pub fn switch(id: &'static str, label: &'static str, on: bool) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(label)
        .test_support()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .text_sm()
        .child(if on { "☑" } else { "☐" })
        .child(label)
}

pub fn state_name(stand: impl Into<Stand>) -> &'static str {
    match stand.into() {
        Stand::Off => "Asleep",
        Stand::Starting => "Waking up",
        Stand::Idle => "Your turn",
        Stand::Working => "Working",
        Stand::Planning => "Planning",
        Stand::Answer => "Needs answer",
        Stand::Approval => "Needs approval",
        Stand::Stopped => "Stopped",
    }
}
