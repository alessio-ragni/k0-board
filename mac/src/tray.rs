//! What the menu-bar item shows, given a board snapshot: the icon, the count, the tooltip and
//! the menu. Pure data — [`crate::status_item`] only draws it.
//!
//! Ported from `menubar/K0MenuBar.swift` (`draw`, `buildMenu`, `icon`, `colour`). Two entries
//! changed because the server now lives inside K0 Desk: "Dashboard" became "Open K0 Desk", and
//! "Restart" (which kicked the old launchd server) is gone.

use crate::board::{Live, Mode, Snapshot};

/// The same colours as the board, but saturated: in a menu bar, pastels disappear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Red,
    Orange,
    Yellow,
    Blue,
    Grey,
}

impl Tint {
    pub fn of(status: Option<Live>) -> Tint {
        match status {
            Some(Live::Ask) => Tint::Red,
            Some(Live::Planned) => Tint::Orange,
            Some(Live::Idle) => Tint::Yellow,
            Some(Live::Working | Live::Planning) => Tint::Blue,
            None => Tint::Grey,
        }
    }

    /// sRGB, 0…1.
    pub fn rgb(self) -> (f64, f64, f64) {
        match self {
            Tint::Red => (0.94, 0.27, 0.27),
            Tint::Orange => (0.98, 0.45, 0.09),
            Tint::Yellow => (0.92, 0.70, 0.03),
            Tint::Blue => (0.23, 0.51, 0.96),
            Tint::Grey => (0.61, 0.64, 0.69),
        }
    }
}

/// A small rounded square like a sticky note. Filled with the most urgent colour; with nothing
/// going on, a grey outline only, so it does not catch the eye.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    pub tint: Tint,
    pub filled: bool,
}

/// What a menu entry does when chosen. The app receives it through the callback it gave
/// [`crate::status_item::StatusItem::new`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Bring K0 Desk to the front, on the board.
    OpenBoard,
    /// Bring K0 Desk to the front, on this story's session.
    Story(i64),
    /// Switch to this power mode (`POST /api/mode`, or the server's own function in-process).
    Mode(Mode),
    /// Flip the app's own notifications switch (on by default; the icon keeps its colour).
    ToggleNotifications,
    /// macOS is refusing: open System Settings → Notifications ([`crate::notifications::open_settings`]).
    OpenNotificationSettings,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Separator,
    Item(Item),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub title: String,
    /// `None`: drawn greyed out.
    pub action: Option<Action>,
    pub checked: bool,
    /// A coloured dot in front, for the stories.
    pub dot: Option<Tint>,
    /// One line on what it does, shown on hover.
    pub tooltip: Option<String>,
    /// `q` for Quit, with ⌘.
    pub key: Option<char>,
}

impl Item {
    fn new(title: impl Into<String>, action: Option<Action>) -> Item {
        Item { title: title.into(), action, checked: false, dot: None, tooltip: None, key: None }
    }
}

impl Entry {
    fn item(title: impl Into<String>, action: Option<Action>) -> Entry {
        Entry::Item(Item::new(title, action))
    }
}

/// The app's view of notifications, for the one menu entry about them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationsSwitch {
    /// macOS delivers them; the app's own switch is on or off.
    Allowed { on: bool },
    /// macOS refuses (denied, or never registered): the entry takes you to System Settings
    /// rather than showing a tick that would be a lie.
    Blocked,
    /// No notifications at all here (K0 Desk not running from a signed .app): no entry.
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrayModel {
    pub icon: Icon,
    /// Stories waiting for the person; drawn next to the icon when not zero.
    pub count: usize,
    pub tooltip: String,
    pub entries: Vec<Entry>,
}

impl TrayModel {
    /// The text beside the icon: the count, or nothing.
    pub fn count_title(&self) -> String {
        if self.count == 0 { String::new() } else { self.count.to_string() }
    }
}

/// The whole menu-bar item for one look at the board. `snapshot` is `None` when the board could
/// not be read: then a dark icon and a menu that says so, instead of disappearing.
pub fn model(snapshot: Option<&Snapshot>, notifications: NotificationsSwitch) -> TrayModel {
    let mut entries = Vec::new();
    let (icon, count, tooltip) = match snapshot {
        None => {
            entries.push(Entry::item("Board not responding", None));
            (Icon { tint: Tint::Grey, filled: false }, 0, "k0 — board not responding".to_owned())
        }
        Some(snap) => {
            let attention = snap.attention();
            if attention.waiting.is_empty() {
                entries.push(Entry::item("Nothing waiting for you", None));
            }
            for s in &attention.waiting {
                let status = s.status.expect("waiting stories have a status");
                entries.push(Entry::Item(Item {
                    title: format!("{} · {}", s.title, status.label()),
                    action: Some(Action::Story(s.id)),
                    checked: false,
                    dot: Some(Tint::of(Some(status))),
                    tooltip: Some(match &s.key {
                        Some(key) => format!("{key} in {}", s.project),
                        None => s.project.clone(),
                    }),
                    key: None,
                }));
            }
            let n = attention.waiting.len();
            let tooltip =
                if n == 0 { "k0 — nothing waiting for you".to_owned() } else { format!("k0 — {n} waiting") };
            let icon = Icon { tint: Tint::of(attention.urgent), filled: attention.urgent.is_some() };
            (icon, n, tooltip)
        }
    };

    entries.push(Entry::Separator);
    entries.push(Entry::item("Open K0 Desk", Some(Action::OpenBoard)));
    match notifications {
        NotificationsSwitch::Allowed { on } => entries
            .push(Entry::Item(Item { checked: on, ..Item::new("Notifications", Some(Action::ToggleNotifications)) })),
        NotificationsSwitch::Blocked => {
            entries.push(Entry::item("Notifications blocked by macOS…", Some(Action::OpenNotificationSettings)))
        }
        NotificationsSwitch::Unavailable => {}
    }

    // The tick comes from the board, never guessed: with no answer nothing is ticked, and the
    // entries have no action so macOS greys them out.
    entries.push(Entry::Separator);
    let current = snapshot.and_then(|s| s.mode);
    for m in Mode::ALL {
        entries.push(Entry::Item(Item {
            checked: current == Some(m),
            tooltip: Some(m.hint().to_owned()),
            ..Item::new(m.title(), snapshot.map(|_| Action::Mode(m)))
        }));
    }

    entries.push(Entry::Separator);
    entries.push(Entry::Item(Item { key: Some('q'), ..Item::new("Quit", Some(Action::Quit)) }));

    TrayModel { icon, count, tooltip, entries }
}

/// What a click on an entry should do. Clicking the mode already ticked does nothing: you leave
/// a mode, you do not switch it off, and there is always one lit.
pub fn click(entry: &Entry) -> Option<Action> {
    match entry {
        Entry::Item(Item { action: Some(Action::Mode(_)), checked: true, .. }) => None,
        Entry::Item(Item { action, .. }) => action.clone(),
        Entry::Separator => None,
    }
}

/// After choosing a mode the tick moves at once, so the menu is not left mute under the finger;
/// the real one arrives with the next look at the board.
pub fn tick_mode(model: &mut TrayModel, chosen: Mode) {
    for e in &mut model.entries {
        if let Entry::Item(Item { action: Some(Action::Mode(m)), checked, .. }) = e {
            *checked = *m == chosen;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Story;

    fn s(id: i64, status: Live, since: f64) -> Story {
        Story {
            id,
            key: Some(format!("K{id}")),
            title: format!("Story {id}"),
            project: "repo".into(),
            status: Some(status),
            live: true,
            since,
            window: None,
        }
    }

    fn titles(m: &TrayModel) -> Vec<String> {
        m.entries
            .iter()
            .map(|e| match e {
                Entry::Separator => "-".into(),
                Entry::Item(Item { title, .. }) => title.clone(),
            })
            .collect()
    }

    #[test]
    fn board_down_is_a_dark_icon_and_says_so() {
        let m = model(None, NotificationsSwitch::Allowed { on: true });
        assert_eq!(m.icon, Icon { tint: Tint::Grey, filled: false });
        assert_eq!(m.count_title(), "");
        assert_eq!(m.tooltip, "k0 — board not responding");
        assert_eq!(titles(&m)[0], "Board not responding");
        // Modes greyed out and nothing ticked.
        for e in &m.entries {
            if let Entry::Item(Item { title, action, checked, .. }) = e
                && Mode::ALL.iter().any(|m| m.title() == title)
            {
                assert_eq!(action, &None);
                assert!(!checked);
            }
        }
    }

    #[test]
    fn nothing_going_on_is_an_outline() {
        let snap = Snapshot { stories: vec![], mode: Some(Mode::Away) };
        let m = model(Some(&snap), NotificationsSwitch::Allowed { on: true });
        assert_eq!(m.icon, Icon { tint: Tint::Grey, filled: false });
        assert_eq!(m.tooltip, "k0 — nothing waiting for you");
        assert_eq!(
            titles(&m),
            [
                "Nothing waiting for you",
                "-",
                "Open K0 Desk",
                "Notifications",
                "-",
                "Sleep",
                "Away",
                "Nerd",
                "Driving",
                "-",
                "Quit"
            ]
        );
    }

    #[test]
    fn tinted_by_the_most_urgent_and_counted() {
        let snap = Snapshot {
            stories: vec![s(1, Live::Idle, 0.0), s(2, Live::Ask, 5.0), s(3, Live::Working, 0.0)],
            mode: Some(Mode::Nerd),
        };
        let m = model(Some(&snap), NotificationsSwitch::Allowed { on: false });
        assert_eq!(m.icon, Icon { tint: Tint::Red, filled: true });
        assert_eq!(m.count, 2);
        assert_eq!(m.count_title(), "2");
        assert_eq!(m.tooltip, "k0 — 2 waiting");
        match &m.entries[0] {
            Entry::Item(Item { title, action, dot, tooltip, .. }) => {
                assert_eq!(title, "Story 2 · Needs answer");
                assert_eq!(action, &Some(Action::Story(2)));
                assert_eq!(dot, &Some(Tint::Red));
                assert_eq!(tooltip.as_deref(), Some("K2 in repo"));
            }
            _ => panic!(),
        }
        match &m.entries[1] {
            Entry::Item(Item { title, .. }) => assert_eq!(title, "Story 1 · Your turn"),
            _ => panic!(),
        }
        let notif = m.entries.iter().find(|e| matches!(e, Entry::Item(Item { title, .. }) if title == "Notifications"));
        assert!(matches!(notif, Some(Entry::Item(Item { checked: false, .. }))));
        let nerd = m.entries.iter().find(|e| matches!(e, Entry::Item(Item { title, .. }) if title == "Nerd")).unwrap();
        assert!(matches!(nerd, Entry::Item(Item { checked: true, action: Some(Action::Mode(Mode::Nerd)), .. })));
    }

    #[test]
    fn working_only_is_blue_with_no_count() {
        let snap = Snapshot { stories: vec![s(1, Live::Working, 0.0)], mode: None };
        let m = model(Some(&snap), NotificationsSwitch::Unavailable);
        assert_eq!(m.icon, Icon { tint: Tint::Blue, filled: true });
        assert_eq!(m.count, 0);
        assert!(!titles(&m).iter().any(|t| t.starts_with("Notifications")));
    }

    #[test]
    fn blocked_notifications_point_to_settings() {
        let m = model(Some(&Snapshot::default()), NotificationsSwitch::Blocked);
        assert!(m.entries.iter().any(|e| matches!(e,
            Entry::Item(Item { title, action: Some(Action::OpenNotificationSettings), .. })
                if title == "Notifications blocked by macOS…")));
    }

    #[test]
    fn tints_follow_the_board() {
        assert_eq!(Tint::of(Some(Live::Planned)), Tint::Orange);
        assert_eq!(Tint::of(Some(Live::Idle)), Tint::Yellow);
        assert_eq!(Tint::of(Some(Live::Planning)), Tint::Blue);
        assert_eq!(Tint::Red.rgb(), (0.94, 0.27, 0.27));
    }

    #[test]
    fn the_ticked_mode_does_nothing_and_ticking_moves() {
        let snap = Snapshot { stories: vec![], mode: Some(Mode::Away) };
        let mut m = model(Some(&snap), NotificationsSwitch::Allowed { on: true });
        let find = |m: &TrayModel, t: &str| {
            m.entries.iter().find(|e| matches!(e, Entry::Item(Item { title, .. }) if title == t)).unwrap().clone()
        };
        assert_eq!(click(&find(&m, "Away")), None);
        assert_eq!(click(&find(&m, "Driving")), Some(Action::Mode(Mode::Driving)));
        assert_eq!(click(&find(&m, "Quit")), Some(Action::Quit));
        assert_eq!(click(&Entry::Separator), None);
        tick_mode(&mut m, Mode::Driving);
        assert!(matches!(find(&m, "Driving"), Entry::Item(Item { checked: true, .. })));
        assert!(matches!(find(&m, "Away"), Entry::Item(Item { checked: false, .. })));
        assert!(matches!(find(&m, "Quit"), Entry::Item(Item { key: Some('q'), .. })));
    }
}
