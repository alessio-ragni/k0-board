//! The little of the board the Mac side needs: which stories have a live session, what each
//! session is doing, and which power mode is on.
//!
//! Read from the same JSON the board is drawn from — `GET /api/board` (full answer, with
//! `stories`) or the small `GET /api/status` (with `waiting`) — so the menu bar can never say
//! something the board does not.

use serde_json::Value;

/// The four power modes, sleepiest to most awake: the order of the toggles in the menu and of
/// the buttons on the board (`server/mode.js`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Sleep,
    Away,
    Nerd,
    Driving,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Sleep, Mode::Away, Mode::Nerd, Mode::Driving];

    /// The word the server stores and accepts on `POST /api/mode` as `{"mode": "<word>"}`.
    pub fn key(self) -> &'static str {
        match self {
            Mode::Sleep => "sleep",
            Mode::Away => "away",
            Mode::Nerd => "nerd",
            Mode::Driving => "driving",
        }
    }

    /// What the menu shows.
    pub fn title(self) -> &'static str {
        match self {
            Mode::Sleep => "Sleep",
            Mode::Away => "Away",
            Mode::Nerd => "Nerd",
            Mode::Driving => "Driving",
        }
    }

    /// One line on what it does, for the tooltip.
    pub fn hint(self) -> &'static str {
        match self {
            Mode::Sleep => "The Mac sleeps as it normally would.",
            Mode::Away => "The Mac stays awake, even with the lid closed; the display may sleep.",
            Mode::Nerd => "You are at the Mac: the display stays on too.",
            Mode::Driving => "Like Nerd, with the board and the sessions set large.",
        }
    }

    /// An unknown word is no mode at all — never a guess: the menu then ticks nothing.
    pub fn parse(word: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == word)
    }
}

/// The five things a live session can be doing, most urgent first (`ORDER` in server/index.js).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Live {
    /// A question is waiting for an answer.
    Ask,
    /// A plan is waiting for approval.
    Planned,
    /// Claude has finished: your turn.
    Idle,
    Working,
    Planning,
}

impl Live {
    pub fn parse(word: &str) -> Option<Live> {
        Some(match word {
            "ASK" => Live::Ask,
            "PLANNED" => Live::Planned,
            "IDLE" => Live::Idle,
            "WORKING" => Live::Working,
            "PLANNING" => Live::Planning,
            _ => return None,
        })
    }

    pub fn word(self) -> &'static str {
        match self {
            Live::Ask => "ASK",
            Live::Planned => "PLANNED",
            Live::Idle => "IDLE",
            Live::Working => "WORKING",
            Live::Planning => "PLANNING",
        }
    }

    /// The same labels as the board.
    pub fn label(self) -> &'static str {
        match self {
            Live::Ask => "Needs answer",
            Live::Planned => "Needs approval",
            Live::Idle => "Your turn",
            Live::Working => "Working",
            Live::Planning => "Planning",
        }
    }

    /// Waiting for the person, rather than for Claude.
    pub fn waiting(self) -> bool {
        matches!(self, Live::Ask | Live::Planned | Live::Idle)
    }
}

/// One story, as far as the Mac side cares.
#[derive(Clone, Debug, PartialEq)]
pub struct Story {
    pub id: i64,
    /// `K42`, when the backlog has given it one.
    pub key: Option<String>,
    pub title: String,
    pub project: String,
    /// What its session is doing; `None` for anything that is not one of the five.
    pub status: Option<Live>,
    /// Has a session that is running right now and is not finished.
    pub live: bool,
    /// When it entered this status (ms since the epoch); older waits first.
    pub since: f64,
    /// The Terminal window id, for sessions still in Terminal.
    pub window: Option<String>,
}

/// What one look at the board says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub stories: Vec<Story>,
    /// `None` when the server did not say (an older server, or a word that is no mode).
    pub mode: Option<Mode>,
}

/// What is waiting for the person, and the colour of the moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Attention<'a> {
    /// The most urgent waiting status or, with nothing waiting, a session at work.
    pub urgent: Option<Live>,
    /// Most urgent first; within one status, the one waiting longest first.
    pub waiting: Vec<&'a Story>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        _ => false,
    }
}

fn present(v: Option<&Value>) -> bool {
    !matches!(v, None | Some(Value::Null))
}

fn window(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn project_name(path: &str) -> String {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_owned()
}

impl Snapshot {
    /// From a full `GET /api/board` answer. `None` for the short answer the board gets when
    /// nothing settled changed (`same: true`, no `stories`): keep the last snapshot then, and only
    /// take the mode from it with [`Snapshot::with_mode_from`].
    pub fn from_board(board: &Value) -> Option<Snapshot> {
        let stories = board.get("stories")?.as_array()?;
        let stories = stories
            .iter()
            .filter_map(|s| {
                let id = s.get("id")?.as_i64()?;
                let project = text(s, "project_name")
                    .or_else(|| text(s, "project_path").map(|p| project_name(&p)))
                    .unwrap_or_default();
                Some(Story {
                    id,
                    key: text(s, "key"),
                    title: text(s, "title").unwrap_or_default(),
                    project,
                    status: s.get("status").and_then(Value::as_str).and_then(Live::parse),
                    live: present(s.get("session_id"))
                        && truthy(s.get("session_alive"))
                        && !present(s.get("completed_at")),
                    since: s.get("status_since").and_then(Value::as_f64).unwrap_or(0.0),
                    window: s.get("terminal_window_id").or_else(|| s.get("window")).and_then(window),
                })
            })
            .collect();
        Some(Snapshot { stories, mode: mode_of(board) })
    }

    /// From `GET /api/status`, the small answer: only what is waiting, already sorted.
    pub fn from_status(status: &Value) -> Option<Snapshot> {
        let waiting = status.get("waiting")?.as_array()?;
        let stories = waiting
            .iter()
            .enumerate()
            .filter_map(|(i, w)| {
                Some(Story {
                    id: w.get("id")?.as_i64()?,
                    key: text(w, "key"),
                    title: text(w, "title").unwrap_or_default(),
                    project: text(w, "project").unwrap_or_default(),
                    status: w.get("status").and_then(Value::as_str).and_then(Live::parse),
                    live: true,
                    // Already in order: keep it.
                    since: i as f64,
                    window: w.get("window").and_then(window),
                })
            })
            .collect();
        Some(Snapshot { stories, mode: mode_of(status) })
    }

    /// The living half of a short board answer still carries the mode.
    pub fn with_mode_from(mut self, answer: &Value) -> Snapshot {
        self.mode = mode_of(answer);
        self
    }

    /// The rule that colours the icon (`attention` in server/index.js), written once here.
    pub fn attention(&self) -> Attention<'_> {
        let live: Vec<&Story> = self.stories.iter().filter(|s| s.live).collect();
        let mut waiting: Vec<&Story> = live.iter().copied().filter(|s| s.status.is_some_and(Live::waiting)).collect();
        waiting.sort_by(|a, b| {
            a.status.cmp(&b.status).then(a.since.partial_cmp(&b.since).unwrap_or(std::cmp::Ordering::Equal))
        });
        // Nothing waiting but something running: the icon still stays lit.
        let busy =
            live.iter().find(|s| matches!(s.status, Some(Live::Working | Live::Planning))).and_then(|s| s.status);
        Attention { urgent: waiting.first().and_then(|s| s.status).or(busy), waiting }
    }
}

fn mode_of(answer: &Value) -> Option<Mode> {
    answer.get("mode").and_then(Value::as_str).and_then(Mode::parse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn story(id: i64, status: &str, since: f64) -> Value {
        json!({
            "id": id, "key": format!("K{id}"), "title": format!("Story {id}"),
            "project_path": "/Users/x/repo", "project_name": "repo",
            "status": status, "session_id": "s", "session_alive": 1, "completed_at": null,
            "status_since": since,
        })
    }

    #[test]
    fn reads_the_board_answer() {
        let board = json!({
            "stories": [story(1, "IDLE", 5.0), {"id": 2, "title": "No session", "status": "ASK",
                "project_path": "/a/b/", "session_id": null, "session_alive": 0}],
            "mode": "nerd",
        });
        let snap = Snapshot::from_board(&board).unwrap();
        assert_eq!(snap.mode, Some(Mode::Nerd));
        assert_eq!(snap.stories.len(), 2);
        assert_eq!(snap.stories[0].key.as_deref(), Some("K1"));
        assert!(snap.stories[0].live);
        assert_eq!(snap.stories[1].project, "b");
        assert!(!snap.stories[1].live);
    }

    #[test]
    fn the_short_board_answer_is_no_snapshot() {
        assert_eq!(Snapshot::from_board(&json!({"same": true, "mode": "away"})), None);
        let kept = Snapshot::default().with_mode_from(&json!({"same": true, "mode": "away"}));
        assert_eq!(kept.mode, Some(Mode::Away));
    }

    #[test]
    fn an_unknown_mode_ticks_nothing() {
        let snap = Snapshot::from_board(&json!({"stories": [], "mode": "turbo"})).unwrap();
        assert_eq!(snap.mode, None);
        assert_eq!(Snapshot::from_board(&json!({"stories": []})).unwrap().mode, None);
    }

    #[test]
    fn most_urgent_first_then_longest_waiting() {
        let board = json!({"stories": [
            story(1, "IDLE", 1.0), story(2, "PLANNED", 9.0), story(3, "ASK", 7.0),
            story(4, "ASK", 3.0), story(5, "WORKING", 0.0),
        ]});
        let snap = Snapshot::from_board(&board).unwrap();
        let a = snap.attention();
        assert_eq!(a.urgent, Some(Live::Ask));
        let ids: Vec<i64> = a.waiting.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![4, 3, 2, 1]);
    }

    #[test]
    fn finished_and_dead_sessions_never_wait() {
        let mut done = story(1, "ASK", 0.0);
        done["completed_at"] = json!(123);
        let mut dead = story(2, "ASK", 0.0);
        dead["session_alive"] = json!(0);
        let snap = Snapshot::from_board(&json!({"stories": [done, dead]})).unwrap();
        let a = snap.attention();
        assert_eq!(a.urgent, None);
        assert!(a.waiting.is_empty());
    }

    #[test]
    fn a_working_session_keeps_the_icon_lit() {
        let snap = Snapshot::from_board(&json!({"stories": [story(1, "PLANNING", 0.0)]})).unwrap();
        let a = snap.attention();
        assert_eq!(a.urgent, Some(Live::Planning));
        assert!(a.waiting.is_empty());
    }

    #[test]
    fn reads_the_status_answer() {
        let status = json!({
            "urgent": "ASK", "mode": "driving",
            "waiting": [
                {"id": 7, "title": "A", "project": "p", "status": "ASK", "window": "1234"},
                {"id": 8, "title": "B", "project": "p", "status": "IDLE", "window": null},
            ],
        });
        let snap = Snapshot::from_status(&status).unwrap();
        assert_eq!(snap.mode, Some(Mode::Driving));
        let a = snap.attention();
        assert_eq!(a.urgent, Some(Live::Ask));
        assert_eq!(a.waiting[0].window.as_deref(), Some("1234"));
        assert_eq!(a.waiting[1].window, None);
    }

    #[test]
    fn modes_round_trip() {
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.key()), Some(m));
        }
        let keys: Vec<&str> = Mode::ALL.iter().map(|m| m.key()).collect();
        assert_eq!(keys, ["sleep", "away", "nerd", "driving"]);
    }
}
