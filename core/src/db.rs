//! `~/.k0/k0.db`, opened and migrated exactly as `server/db.js` does it, and every rule of that
//! file. The SQL is Node's, statement for statement: the same file is opened by old k0 and by this,
//! one after the other, and neither may leave anything the other cannot read.
//!
//! Rows come back as ordered JSON objects with the columns in the order SQLite gives them, which is
//! what `node:sqlite` hands to JavaScript — so a `SELECT *` answers with the same keys in the same
//! order on a database whatever its history.

use crate::js::{self, Row};
use rusqlite::types::{Value as SqlV, ValueRef};
use rusqlite::{Connection, params_from_iter};
use serde_json::Value;
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        match e {
            rusqlite::Error::SqliteFailure(_, Some(m)) => Error(m),
            other => Error(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn err<T>(m: impl Into<String>) -> Result<T> {
    Err(Error(m.into()))
}

/// A JavaScript value bound the way `node:sqlite` binds it: every number as a double, `null` as
/// NULL, a string as text — and anything else refused with node's own sentence.
pub fn bind(v: &Value, pos: usize) -> Result<SqlV> {
    match v {
        Value::Null => Ok(SqlV::Null),
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(f64::NAN);
            Ok(if f.is_nan() { SqlV::Null } else { SqlV::Real(f) })
        }
        Value::String(s) => Ok(SqlV::Text(s.clone())),
        _ => err(format!("Provided value cannot be bound to SQLite parameter {pos}.")),
    }
}

fn bind_opt(v: Option<&Value>, pos: usize) -> Result<SqlV> {
    match v {
        Some(v) => bind(v, pos),
        None => err(format!("Provided value cannot be bound to SQLite parameter {pos}.")),
    }
}

/// `typeof v === 'boolean' ? Number(v) : v`.
fn bool_to_num(v: &Value) -> Value {
    match v {
        Value::Bool(b) => Value::from(*b as i64),
        other => other.clone(),
    }
}

fn int(n: i64) -> SqlV {
    SqlV::Integer(n)
}

fn text(s: &str) -> SqlV {
    SqlV::Text(s.to_string())
}

fn opt_int(n: Option<i64>) -> SqlV {
    n.map(SqlV::Integer).unwrap_or(SqlV::Null)
}

fn opt_text(s: Option<&str>) -> SqlV {
    s.map(text).unwrap_or(SqlV::Null)
}

fn real_or_int(f: f64) -> SqlV {
    if f.is_nan() { SqlV::Null } else { SqlV::Real(f) }
}

fn to_json(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => js::num(f),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(_) => Value::Null,
    }
}

// ── The schema ───────────────────────────────────────────────────────────────

const DECISION_TABLE: &str = "
  CREATE TABLE IF NOT EXISTS decision (
    id            INTEGER PRIMARY KEY,
    story_id      INTEGER REFERENCES story(id) ON DELETE CASCADE,
    epic_id       INTEGER REFERENCES epic(id) ON DELETE CASCADE,
    n             INTEGER NOT NULL,
    text          TEXT NOT NULL,
    source        TEXT NOT NULL DEFAULT 'discussion',
    superseded_by INTEGER REFERENCES decision(id) ON DELETE SET NULL,
    at            INTEGER NOT NULL,
    kind           TEXT NOT NULL DEFAULT 'rule',
    theme          TEXT,
    later_story_id INTEGER REFERENCES story(id) ON DELETE SET NULL,
    CHECK ((story_id IS NULL) <> (epic_id IS NULL))
  )
";

const DECISION_CHECK_TABLE: &str = "
  CREATE TABLE IF NOT EXISTS decision_check (
    id          INTEGER PRIMARY KEY,
    story_id    INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    decision_id INTEGER NOT NULL REFERENCES decision(id) ON DELETE CASCADE,
    run         INTEGER NOT NULL,
    verdict     TEXT NOT NULL,
    evidence    TEXT NOT NULL DEFAULT '',
    at          INTEGER NOT NULL
  )
";

const ROUND_TABLE: &str = "
  CREATE TABLE IF NOT EXISTS round (
    id              INTEGER PRIMARY KEY,
    story_id        INTEGER REFERENCES story(id) ON DELETE CASCADE,
    epic_id         INTEGER REFERENCES epic(id) ON DELETE CASCADE,
    n               INTEGER NOT NULL,
    estimated_total INTEGER NOT NULL DEFAULT 0,
    question        TEXT NOT NULL DEFAULT '',
    answer          TEXT NOT NULL DEFAULT '',
    at              INTEGER NOT NULL,
    CHECK ((story_id IS NULL) <> (epic_id IS NULL))
  )
";

static SCHEMA: LazyLock<String> = LazyLock::new(|| {
    format!(
        "
  -- One repository's worth of work with a reason behind it. An epic never spans two
  -- repositories: k0 knows where a thing is worked on, and half an epic somewhere else would
  -- have no board to appear on.
  CREATE TABLE IF NOT EXISTS epic (
    id           INTEGER PRIMARY KEY,
    key_num      INTEGER NOT NULL,
    project_path TEXT NOT NULL,
    title        TEXT NOT NULL,
    body         TEXT NOT NULL DEFAULT '',
    state        TEXT NOT NULL DEFAULT 'Open',
    state_reason TEXT,
    lang         TEXT NOT NULL DEFAULT '',
    sort_hint    INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
  );

  -- One post-it. A task is a story with a parent: same columns, same rules, same everything —
  -- a story that turned out too big to close is split rather than turned into another species.
  CREATE TABLE IF NOT EXISTS story (
    id              INTEGER PRIMARY KEY,
    key_num         INTEGER NOT NULL DEFAULT 0,
    project_path    TEXT NOT NULL,
    epic_id         INTEGER REFERENCES epic(id) ON DELETE SET NULL,
    parent_story_id INTEGER REFERENCES story(id) ON DELETE CASCADE,
    title           TEXT NOT NULL,
    description     TEXT,
    body            TEXT NOT NULL DEFAULT '',
    prompt          TEXT,
    plan            TEXT NOT NULL DEFAULT '',
    state           TEXT NOT NULL DEFAULT 'Backlog',
    state_reason    TEXT,
    starred         INTEGER NOT NULL DEFAULT 0,
    keep_alive      INTEGER NOT NULL DEFAULT 0,
    lang            TEXT NOT NULL DEFAULT '',
    color           TEXT NOT NULL DEFAULT 'yellow',
    type            TEXT NOT NULL DEFAULT '',
    module          TEXT NOT NULL DEFAULT '',
    sort_hint       INTEGER NOT NULL DEFAULT 0,
    completed_at    INTEGER,
    imported_at     INTEGER,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
  );

  -- A real Claude Code session. A story may have had several over its life, one at a time; the
  -- newest is \"the session\" everywhere else in k0. The session id is nullable on purpose: a row
  -- exists from the moment there is something to remember about the next session — whether it
  -- sends its prompt by itself — which is before Claude Code has given it an id.
  CREATE TABLE IF NOT EXISTS session (
    id                 INTEGER PRIMARY KEY,
    story_id           INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    session_id         TEXT,
    alive              INTEGER NOT NULL DEFAULT 0,
    status             TEXT NOT NULL DEFAULT 'IDLE',
    terminal_window_id TEXT,
    work_path          TEXT,
    head_at_start      TEXT,
    auto_send          INTEGER NOT NULL DEFAULT 0,
    auto_closed        INTEGER NOT NULL DEFAULT 0,
    started_at         INTEGER NOT NULL,
    ended_at           INTEGER
  );

  {DECISION_TABLE};

  {DECISION_CHECK_TABLE};

  CREATE TABLE IF NOT EXISTS check_item (
    id       INTEGER PRIMARY KEY,
    story_id INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    n        INTEGER NOT NULL,
    text     TEXT NOT NULL,
    state    TEXT NOT NULL DEFAULT 'todo',
    evidence TEXT NOT NULL DEFAULT '',
    by       TEXT NOT NULL DEFAULT 'claude',
    at       INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS dependency (
    story_id   INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    depends_on INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    PRIMARY KEY (story_id, depends_on)
  );

  {ROUND_TABLE};

  CREATE TABLE IF NOT EXISTS story_log (
    id         INTEGER PRIMARY KEY,
    story_id   INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    session_id TEXT,
    text       TEXT NOT NULL,
    at         INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS key_seq (
    project_path TEXT PRIMARY KEY,
    next         INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS session_event (
    id       INTEGER PRIMARY KEY,
    story_id INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    kind     TEXT NOT NULL DEFAULT 'session',
    status   TEXT NOT NULL,
    at       INTEGER NOT NULL
  );

  CREATE INDEX IF NOT EXISTS idx_story_project ON story(project_path, sort_hint, id);
  CREATE INDEX IF NOT EXISTS idx_session_story ON session(story_id, started_at DESC);
  CREATE INDEX IF NOT EXISTS idx_event_story   ON session_event(story_id, at DESC);

  CREATE TABLE IF NOT EXISTS pref (
    \"key\"   TEXT PRIMARY KEY,
    \"value\" TEXT NOT NULL
  );

  CREATE TABLE IF NOT EXISTS dev_server (
    project_path TEXT PRIMARY KEY,
    pid          INTEGER NOT NULL,
    command      TEXT NOT NULL,
    started_at   INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS usage_file (
    path       TEXT PRIMARY KEY,
    \"offset\"   INTEGER NOT NULL DEFAULT 0,
    size       INTEGER NOT NULL DEFAULT 0,
    session_id TEXT,
    agent      TEXT NOT NULL DEFAULT 'main',
    recent     TEXT NOT NULL DEFAULT '[]'
  );

  CREATE TABLE IF NOT EXISTS usage_session (
    session_id   TEXT PRIMARY KEY,
    project_path TEXT,
    cwd          TEXT,
    title        TEXT,
    first_at     INTEGER,
    last_at      INTEGER
  );

  CREATE TABLE IF NOT EXISTS usage_hour (
    session_id   TEXT NOT NULL,
    hour         INTEGER NOT NULL,
    model        TEXT NOT NULL,
    effort       TEXT NOT NULL DEFAULT '',
    speed        TEXT NOT NULL DEFAULT 'standard',
    agent        TEXT NOT NULL DEFAULT 'main',
    account_uuid TEXT NOT NULL DEFAULT '',
    requests     INTEGER NOT NULL DEFAULT 0,
    input        INTEGER NOT NULL DEFAULT 0,
    output       INTEGER NOT NULL DEFAULT 0,
    thinking     INTEGER NOT NULL DEFAULT 0,
    cache_read   INTEGER NOT NULL DEFAULT 0,
    write_5m     INTEGER NOT NULL DEFAULT 0,
    write_1h     INTEGER NOT NULL DEFAULT 0,
    web_search   INTEGER NOT NULL DEFAULT 0,
    cost         REAL,
    PRIMARY KEY (session_id, hour, model, effort, speed, agent, account_uuid)
  );

  CREATE TABLE IF NOT EXISTS usage_event (
    session_id TEXT NOT NULL,
    at         INTEGER NOT NULL,
    kind       TEXT NOT NULL,
    ms         INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (session_id, at, kind)
  );

  CREATE TABLE IF NOT EXISTS usage_account (
    uuid       TEXT PRIMARY KEY,
    email      TEXT,
    org_type   TEXT,
    tier       TEXT,
    first_seen INTEGER NOT NULL,
    last_seen  INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS usage_limit (
    at           INTEGER NOT NULL,
    account_uuid TEXT NOT NULL,
    session_id   TEXT NOT NULL DEFAULT '',
    five_pct     REAL,
    five_resets  INTEGER,
    week_pct     REAL,
    week_resets  INTEGER,
    PRIMARY KEY (at, account_uuid, session_id)
  );

  CREATE INDEX IF NOT EXISTS idx_usage_hour_time ON usage_hour(hour);
  CREATE INDEX IF NOT EXISTS idx_usage_event_time ON usage_event(at);
  CREATE INDEX IF NOT EXISTS idx_usage_limit_session ON usage_limit(session_id, at);

  -- A project: a client's bucket of repositories, with its modules. Written on the portal and
  -- brought down by the sync; read here, never written by hand and never sent back up.
  CREATE TABLE IF NOT EXISTS space (
    uid        TEXT PRIMARY KEY,
    name       TEXT NOT NULL DEFAULT '',
    repos      TEXT NOT NULL DEFAULT '[]',
    modules    TEXT NOT NULL DEFAULT '[]',
    types      TEXT NOT NULL DEFAULT '[]',
    validate_days INTEGER,
    changed_at INTEGER NOT NULL DEFAULT 0
  );

  -- Tickets: what a client asked for, in a card of its own (tickets.rs). A ticket may point at the
  -- story that does the work; a story that goes leaves its tickets where they are. Rows written by
  -- a client arrive with no `settled_at`: this k0 applies the rules to them, then fills it in.
  CREATE TABLE IF NOT EXISTS ticket (
    id             INTEGER PRIMARY KEY,
    key_num        INTEGER NOT NULL DEFAULT 0,
    story_id       INTEGER REFERENCES story(id) ON DELETE SET NULL,
    space_uid      TEXT,
    project_path   TEXT,
    status         TEXT NOT NULL DEFAULT 'New',
    held_status    TEXT,
    source         TEXT NOT NULL DEFAULT 'portal',
    requester      TEXT NOT NULL DEFAULT '',
    requester_id   TEXT,
    title          TEXT NOT NULL DEFAULT '',
    original       TEXT NOT NULL DEFAULT '',
    type           TEXT NOT NULL DEFAULT '',
    module         TEXT NOT NULL DEFAULT '',
    blocking       INTEGER NOT NULL DEFAULT 0,
    blocking_scope TEXT NOT NULL DEFAULT '',
    requested_at   INTEGER NOT NULL DEFAULT 0,
    created_at     INTEGER NOT NULL DEFAULT 0,
    updated_at     INTEGER NOT NULL DEFAULT 0,
    settled_at     INTEGER
  );
  CREATE TABLE IF NOT EXISTS ticket_comment (
    id         INTEGER PRIMARY KEY,
    ticket_id  INTEGER NOT NULL REFERENCES ticket(id) ON DELETE CASCADE,
    voice      TEXT NOT NULL DEFAULT 'client',
    author     TEXT NOT NULL DEFAULT '',
    text       TEXT NOT NULL,
    at         INTEGER NOT NULL,
    settled_at INTEGER
  );
  CREATE TABLE IF NOT EXISTS ticket_link (
    id        INTEGER PRIMARY KEY,
    ticket_id INTEGER NOT NULL REFERENCES ticket(id) ON DELETE CASCADE,
    url       TEXT NOT NULL,
    label     TEXT NOT NULL DEFAULT '',
    at        INTEGER NOT NULL
  );
  -- The last three columns are this machine's own: where its copy is, and how fetching it went.
  CREATE TABLE IF NOT EXISTS ticket_attachment (
    id           INTEGER PRIMARY KEY,
    ticket_id    INTEGER NOT NULL REFERENCES ticket(id) ON DELETE CASCADE,
    name         TEXT NOT NULL DEFAULT '',
    mime         TEXT NOT NULL DEFAULT '',
    size         INTEGER NOT NULL DEFAULT 0,
    storage_path TEXT NOT NULL DEFAULT '',
    at           INTEGER NOT NULL DEFAULT 0,
    local_path   TEXT,
    tried_at     INTEGER,
    trouble      TEXT
  );
  CREATE TABLE IF NOT EXISTS ticket_event (
    id         INTEGER PRIMARY KEY,
    ticket_id  INTEGER NOT NULL REFERENCES ticket(id) ON DELETE CASCADE,
    kind       TEXT NOT NULL DEFAULT 'status',
    status     TEXT NOT NULL DEFAULT '',
    by         TEXT NOT NULL DEFAULT 'k0',
    at         INTEGER NOT NULL,
    settled_at INTEGER,
    -- The name of whoever did it, and for a correction its fields, as a JSON text.
    who        TEXT NOT NULL DEFAULT '',
    data       TEXT NOT NULL DEFAULT ''
  );
  -- Rows that came down from the cloud before what they point at, as they came: they wait here, on
  -- disk, until that arrives (tickets.rs in the server). A ticket is written all the same, without
  -- its story: its row here is the link that waits.
  CREATE TABLE IF NOT EXISTS ticket_early (
    kind   TEXT NOT NULL,
    uid    TEXT NOT NULL,
    seq    INTEGER NOT NULL DEFAULT 0,
    record TEXT NOT NULL,
    PRIMARY KEY (kind, uid)
  );
  CREATE INDEX IF NOT EXISTS idx_ticket_story       ON ticket(story_id);
  CREATE INDEX IF NOT EXISTS idx_ticket_comment     ON ticket_comment(ticket_id, at);
  CREATE INDEX IF NOT EXISTS idx_ticket_link        ON ticket_link(ticket_id);
  CREATE INDEX IF NOT EXISTS idx_ticket_attachment  ON ticket_attachment(ticket_id);
  CREATE INDEX IF NOT EXISTS idx_ticket_event       ON ticket_event(ticket_id, at);
{}"
    , crate::uat::SCHEMA)
});

/// The tables the cloud keeps a copy of.
pub const SYNCED: [&str; 14] = [
    "epic", "story", "session", "decision", "decision_check", "round", "check_item", "dependency", "story_log",
    "ticket", "ticket_comment", "ticket_link", "ticket_attachment", "ticket_event",
];

/// Those of them a k0 Cloud older than tickets refuses.
pub const TICKET_TABLES: [&str; 5] = ["ticket", "ticket_comment", "ticket_link", "ticket_attachment", "ticket_event"];

const UUID: &str = "lower(hex(randomblob(4))) || '-' || lower(hex(randomblob(2))) || '-4' ||
  substr(lower(hex(randomblob(2))), 2) || '-' || substr('89ab', 1 + (abs(random()) % 4), 1) ||
  substr(lower(hex(randomblob(2))), 2) || '-' || lower(hex(randomblob(6)))";
const MS: &str = "CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)";
const RECORDING: &str = "(SELECT recording = 1 AND applying = 0 FROM sync_flag WHERE id = 1)";

fn key_text(col: &str) -> String {
    format!("CASE WHEN {col} < 0 THEN 'K~' || (-{col}) ELSE 'K' || {col} END")
}

static STORY_COLUMNS: LazyLock<String> = LazyLock::new(|| {
    format!(
        "
  s.id, s.uid, s.key_num, {} AS \"key\", s.project_path, s.epic_id, s.parent_story_id,
  s.title, s.description, s.body, s.prompt, s.plan, s.state, s.state_reason, s.starred, s.keep_alive, s.lang,
  s.color, s.type, s.module, s.sort_hint, s.completed_at, s.imported_at, s.created_at, s.updated_at,
  v.id AS session_row_id, v.session_id, COALESCE(v.alive, 0) AS session_alive,
  v.status AS session_status, v.terminal_window_id, v.work_path, v.head_at_start,
  COALESCE(v.auto_send, 0) AS auto_send, COALESCE(v.auto_closed, 0) AS auto_closed,
  v.started_at AS session_started_at, v.ended_at AS session_ended_at, v.opened_with,
  v.pid AS session_pid, v.proc_start AS session_proc_start,
  v.close_asked_at, v.close_asked_by,
  CASE
    WHEN s.completed_at IS NOT NULL THEN 'COMPLETED'
    WHEN v.session_id IS NULL OR v.session_id = '' THEN 'BACKLOG'
    ELSE v.status
  END AS status
",
        key_text("s.key_num")
    )
});

const CURRENT_SESSION: &str = "
  LEFT JOIN session v ON v.id = (
    SELECT id FROM session WHERE story_id = s.id ORDER BY started_at DESC, id DESC LIMIT 1
  )
";

const STATUS_SINCE: &str = "
  CASE WHEN x.status IN ('BACKLOG', 'COMPLETED') THEN COALESCE((
    SELECT e.at FROM session_event e
    WHERE e.story_id = x.id AND e.kind = 'state' AND e.status = x.state
    ORDER BY e.at DESC, e.id DESC LIMIT 1
  ), x.updated_at) ELSE COALESCE((
    SELECT e.at FROM session_event e
    WHERE e.story_id = x.id AND e.kind = 'session' AND e.status = x.status AND e.at >= x.session_started_at
    ORDER BY e.at DESC, e.id DESC LIMIT 1
  ), x.session_started_at, x.updated_at) END AS status_since
";

const STATE_SINCE: &str = "
  COALESCE((
    SELECT e.at FROM session_event e
    WHERE e.story_id = x.id AND e.kind = 'state' AND e.status = x.state
    ORDER BY e.at DESC, e.id DESC LIMIT 1
  ), x.updated_at) AS state_since
";

fn story_query(r#where: &str) -> String {
    format!(
        "SELECT x.*, {STATUS_SINCE}, {STATE_SINCE} FROM (SELECT {} FROM story s {CURRENT_SESSION} {where}) x ORDER BY x.sort_hint, x.id",
        *STORY_COLUMNS
    )
}

static Q_ALL: LazyLock<String> = LazyLock::new(|| story_query(""));
static Q_ID: LazyLock<String> = LazyLock::new(|| story_query("WHERE s.id = ?"));
static Q_KEY: LazyLock<String> = LazyLock::new(|| story_query("WHERE s.project_path = ? AND s.key_num = ?"));
static Q_KEY_ANY: LazyLock<String> = LazyLock::new(|| story_query("WHERE s.key_num = ?"));
static Q_PROJECT: LazyLock<String> = LazyLock::new(|| story_query("WHERE s.project_path = ?"));
static Q_EPIC: LazyLock<String> = LazyLock::new(|| story_query("WHERE s.epic_id = ?"));
static Q_PARENT: LazyLock<String> = LazyLock::new(|| story_query("WHERE s.parent_story_id = ?"));
static EPIC_ROW: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT id, uid, key_num, {} AS \"key\", project_path, title, body, state, state_reason, lang,
                        sort_hint, created_at, updated_at FROM epic",
        key_text("key_num")
    )
});

/// A decision with the story it sent something to, by key and state, so nobody has to look it up.
static DECISION_ROW: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT d.*, {} AS later_key, l.state AS later_state
         FROM decision d LEFT JOIN story l ON l.id = d.later_story_id",
        key_text("l.key_num")
    )
});

pub const STATES: [&str; 8] = ["Backlog", "Discussed", "Planned", "Working", "Review", "Done", "Postponed", "Discarded"];
pub const EPIC_STATES: [&str; 4] = ["Open", "Done", "Postponed", "Discarded"];
/// The states of a story or an epic that was put aside on purpose. Each carries the reason it was
/// given, nothing picks it as the next thing to do, and it counts neither way in an epic's
/// progress: it is neither work left nor work done.
pub const PARKED: [&str; 2] = ["Postponed", "Discarded"];
/// What a decision is: a rule the work has to keep, something left out of it, or what it says
/// about one of the themes every epic is asked about.
pub const DECISION_KINDS: [&str; 3] = ["rule", "out", "theme"];
pub const THEMES: [&str; 3] = ["costs", "alarms", "privacy"];

pub fn is_parked(state: Option<&str>) -> bool {
    state.map(|s| PARKED.contains(&s)).unwrap_or(false)
}

fn reason_needed(what: &str) -> String {
    format!("A postponed or discarded {what} needs a reason: send `reason` with the state.")
}

/// The reason a request gives for a state: `state_reason`, or `reason` for short. `None` when it
/// gives none at all, `Some(None)` when it sends one that is empty.
pub fn reason_in(fields: &Row) -> Option<Option<String>> {
    let v = fields.get("state_reason").or_else(|| fields.get("reason"))?;
    let t = js::trim(&js::str_or_empty(Some(v))).to_string();
    Some(if t.is_empty() { None } else { Some(t) })
}

/// Why a patch of `current` (a story or an epic, `what` says which) is refused, if it is: it would
/// leave it postponed or discarded with no reason. Moving between the two needs the reason again;
/// staying where it is keeps the one it has.
pub fn reason_refusal(what: &str, current: &Row, fields: &Row, states: &[&str]) -> Option<String> {
    let asked = fields.get("state").and_then(|v| v.as_str()).filter(|s| states.contains(s));
    let target = asked.or_else(|| js::s(current, "state"));
    if !is_parked(target) {
        return None;
    }
    let has_one = js::s(current, "state") == target && !js::trim(js::s(current, "state_reason").unwrap_or("")).is_empty();
    match reason_in(fields) {
        Some(Some(_)) => None,
        Some(None) => Some(reason_needed(what)),
        None if has_one => None,
        None => Some(reason_needed(what)),
    }
}

/// Why the `kind`, `theme` and later story a request gives a new decision are refused, if they are.
pub fn decision_refusal(body: &Row) -> Option<String> {
    let kind = js::trim(&js::str_or_empty(body.get("kind"))).to_string();
    let kind = if kind.is_empty() { "rule".to_string() } else { kind };
    if !DECISION_KINDS.contains(&kind.as_str()) {
        return Some(format!("A decision is a rule, out or theme, not \"{kind}\"."));
    }
    let theme = js::trim(&js::str_or_empty(body.get("theme"))).to_string();
    if kind == "theme" && !THEMES.contains(&theme.as_str()) {
        let not = if theme.is_empty() { String::new() } else { format!(", not \"{theme}\"") };
        return Some(format!("A theme decision says which theme: costs, alarms or privacy{not}."));
    }
    if kind != "theme" && !theme.is_empty() {
        return Some("Only a decision of kind theme has a theme.".into());
    }
    let later = js::opt_truthy(body.get("later_key")) || js::opt_truthy(body.get("later_story_id"));
    if kind != "out" && later {
        return Some("Only a decision of kind out says which story it went to later.".into());
    }
    None
}
const PATCHABLE: [&str; 15] = [
    "title", "description", "project_path", "prompt", "body", "plan", "starred", "keep_alive", "lang", "color",
    "type", "module", "sort_hint", "epic_id", "parent_story_id",
];
/// What kind of work a story is — the same list for everybody, in English, like an issue type.
/// A project can add its own (`types_with`).
pub const STORY_TYPES: [&str; 5] = ["Bug", "Feature", "Change", "Question", "Chore"];

/// The types there are where a project adds `extra`: everybody's first, then its own, once each.
pub fn types_with(extra: &[String]) -> Vec<String> {
    let mut out: Vec<String> = STORY_TYPES.iter().map(|t| t.to_string()).collect();
    for t in extra.iter().map(|t| js::trim(t)).filter(|t| !t.is_empty()) {
        if !out.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
            out.push(t.to_string());
        }
    }
    out
}

/// The types a project adds, as its row in `space` has them.
pub fn extra_types(space: &Row) -> Vec<String> {
    let list = space.get("types").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(|t| t.as_str().map(String::from)).collect()
}

/// How long a ticket that is Online or Answered waits for the client before it counts as
/// validated, where its project does not say.
pub const VALIDATE_DAYS: i64 = 7;

/// Why `type` cannot be what was sent, if it cannot. `types` are those the story's project has.
/// Empty means "none" and is always fine.
pub fn type_refusal(types: &[String], v: &Value) -> Option<String> {
    let t = match v {
        Value::Null => return None,
        Value::String(t) => t.as_str(),
        _ => return Some("A story's type is a word, such as Bug or Feature.".into()),
    };
    if t.is_empty() || types.iter().any(|x| x == t) {
        return None;
    }
    Some(format!("A story's type is one of {}, not \"{t}\".", types.join(", ")))
}

/// Why `module` cannot be what was sent, given the modules of the story's project. A module is
/// only ever one of its project's; empty means "none".
pub fn module_refusal(modules: &[String], v: &Value) -> Option<String> {
    let m = match v {
        Value::Null => return None,
        Value::String(m) => m.as_str(),
        _ => return Some("A story's module is the name of one of its project's modules.".into()),
    };
    if m.is_empty() || modules.iter().any(|x| x == m) {
        return None;
    }
    if modules.is_empty() {
        return Some(format!("This repository is in no project with modules, so a story here cannot have the module \"{m}\"."));
    }
    Some(format!("A story's module is one of its project's: {}, not \"{m}\".", modules.join(", ")))
}
const EPIC_PATCHABLE: [&str; 5] = ["title", "body", "state", "lang", "sort_hint"];
const SESSION_PATCHABLE: [&str; 5] = ["terminal_window_id", "work_path", "head_at_start", "auto_send", "auto_closed"];
const CHECK_PATCHABLE: [&str; 4] = ["state", "evidence", "by", "text"];
const NOT_YET_STARTED: [&str; 3] = ["Backlog", "Discussed", "Planned"];
/// `k0-ultracode` is Ultrawork's old name, still on sessions opened before the rename.
const STARTS_THE_WORK: [&str; 3] = ["k0-work", "k0-ultrawork", "k0-ultracode"];
const VERDICTS: [&str; 3] = ["kept", "violated", "na"];

const ACCOUNT: &str = "";
const PROVISIONAL: &str = "~provisional";

/// What a new story is made from. `None` is JavaScript's `undefined`: the default applies.
#[derive(Default, Clone)]
pub struct NewStory {
    pub title: Value,
    pub description: Option<Value>,
    pub project_path: String,
    pub prompt: Option<Value>,
    pub body: Option<Value>,
    pub color: Option<Value>,
    pub lang: Option<Value>,
    pub kind: Option<Value>,
    pub module: Option<Value>,
    pub state: Option<String>,
    pub epic_id: Option<i64>,
    pub parent_story_id: Option<i64>,
    pub sort_hint: Option<i64>,
    pub key_num: Option<i64>,
    pub cloud_key: Option<i64>,
    pub auto_send: bool,
}

#[derive(Default, Clone)]
pub struct NewEpic {
    pub title: Value,
    pub project_path: String,
    pub body: Option<Value>,
    pub lang: Option<Value>,
    pub sort_hint: Option<i64>,
    pub key_num: Option<i64>,
    pub cloud_key: Option<i64>,
}

pub struct Db {
    conn: Connection,
    cloud_keys: Cell<bool>,
}

impl Db {
    /// Opens the board and runs every migration `db.js` runs, in the same order.
    pub fn open(path: &str) -> Result<Db> {
        let db = Db::open_only(path)?;
        db.dash_titles(path)?;
        Ok(db)
    }

    fn open_only(path: &str) -> Result<Db> {
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let conn = Connection::open(path)?;
        conn.set_prepared_statement_cache_capacity(256);
        // `node:sqlite` opens every connection with foreign keys on.
        conn.execute_batch("PRAGMA foreign_keys = ON")?;
        conn.busy_timeout(std::time::Duration::from_millis(0))?;
        let db = Db { conn, cloud_keys: Cell::new(false) };
        db.conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        db.migrate()?;
        Ok(db)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    fn exec(&self, sql: &str) -> Result<()> {
        self.conn.execute_batch(sql)?;
        Ok(())
    }

    fn has(&self, table: &str, column: &str) -> Result<bool> {
        Ok(self.get("SELECT 1 FROM pragma_table_info(?) WHERE name = ?", &[text(table), text(column)])?.is_some())
    }

    fn table_exists(&self, name: &str) -> Result<bool> {
        Ok(self.get("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?", &[text(name)])?.is_some())
    }

    // ── Queries ──────────────────────────────────────────────────────────────

    pub fn all(&self, sql: &str, p: &[SqlV]) -> Result<Vec<Row>> {
        let mut st = self.conn.prepare_cached(sql)?;
        let names: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
        let mut rows = st.query(params_from_iter(p.iter()))?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let mut m = Row::new();
            for (i, n) in names.iter().enumerate() {
                m.insert(n.clone(), to_json(r.get_ref(i)?));
            }
            out.push(m);
        }
        Ok(out)
    }

    pub fn get(&self, sql: &str, p: &[SqlV]) -> Result<Option<Row>> {
        Ok(self.all(sql, p)?.into_iter().next())
    }

    /// Returns `(changes, lastInsertRowid)`.
    pub fn run(&self, sql: &str, p: &[SqlV]) -> Result<(usize, i64)> {
        let mut st = self.conn.prepare_cached(sql)?;
        let n = st.execute(params_from_iter(p.iter()))?;
        Ok((n, self.conn.last_insert_rowid()))
    }

    // ── Migrations ───────────────────────────────────────────────────────────

    fn migrate(&self) -> Result<()> {
        if self.table_exists("card")? && !self.table_exists("story")? {
            self.exec("ALTER TABLE card RENAME TO story")?;
        }
        if self.has("session_event", "card_id")? {
            self.exec("ALTER TABLE session_event RENAME COLUMN card_id TO story_id")?;
        }
        self.exec("DROP INDEX IF EXISTS idx_event_card")?;
        self.exec(&SCHEMA)?;
        self.add_columns(
            "story",
            &[
                ("key_num", "INTEGER NOT NULL DEFAULT 0"),
                ("epic_id", "INTEGER REFERENCES epic(id) ON DELETE SET NULL"),
                ("parent_story_id", "INTEGER REFERENCES story(id) ON DELETE CASCADE"),
                ("description", "TEXT"),
                ("body", "TEXT NOT NULL DEFAULT ''"),
                ("plan", "TEXT NOT NULL DEFAULT ''"),
                ("state", "TEXT NOT NULL DEFAULT 'Backlog'"),
                ("starred", "INTEGER NOT NULL DEFAULT 0"),
                ("lang", "TEXT NOT NULL DEFAULT ''"),
                ("imported_at", "INTEGER"),
                ("keep_alive", "INTEGER NOT NULL DEFAULT 0"),
                ("state_reason", "TEXT"),
                ("type", "TEXT NOT NULL DEFAULT ''"),
                ("module", "TEXT NOT NULL DEFAULT ''"),
            ],
        )?;
        self.add_columns("epic", &[("state_reason", "TEXT")])?;
        self.add_columns("session_event", &[("kind", "TEXT NOT NULL DEFAULT 'session'")])?;
        self.add_columns("session", &[("opened_with", "TEXT")])?;
        self.add_columns("session", &[("pid", "INTEGER"), ("proc_start", "TEXT")])?;
        self.add_columns("session", &[("close_asked_at", "INTEGER"), ("close_asked_by", "TEXT")])?;
        let cols: Vec<String> = self
            .all("SELECT name FROM pragma_table_info(?)", &[text("pref")])?
            .iter()
            .filter_map(|r| js::s(r, "name").map(String::from))
            .collect();
        if cols.iter().any(|c| c == "chiave") {
            self.exec("ALTER TABLE pref RENAME COLUMN chiave TO \"key\"")?;
        }
        if cols.iter().any(|c| c == "valore") {
            self.exec("ALTER TABLE pref RENAME COLUMN valore TO \"value\"")?;
        }
        self.exec("UPDATE story SET color = 'yellow' WHERE color = 'giallo'")?;
        self.give_discussions_to_epics_too()?;
        // After the rebuild above: a rebuilt table already has these columns, an older one gets them here.
        self.add_columns(
            "decision",
            &[
                ("kind", "TEXT NOT NULL DEFAULT 'rule'"),
                ("theme", "TEXT"),
                ("later_story_id", "INTEGER REFERENCES story(id) ON DELETE SET NULL"),
            ],
        )?;
        self.add_columns("space", &[("types", "TEXT NOT NULL DEFAULT '[]'"), ("validate_days", "INTEGER")])?;
        self.exec(
            "
  CREATE INDEX IF NOT EXISTS idx_decision_story ON decision(story_id, n);
  CREATE INDEX IF NOT EXISTS idx_decision_epic  ON decision(epic_id, n);
  CREATE INDEX IF NOT EXISTS idx_round_story    ON round(story_id, n);
  CREATE INDEX IF NOT EXISTS idx_round_epic     ON round(epic_id, n);
",
        )?;
        self.add_columns("ticket_event", &[("who", "TEXT NOT NULL DEFAULT ''"), ("data", "TEXT NOT NULL DEFAULT ''")])?;
        self.split_sessions_out()?;
        self.exec("PRAGMA foreign_keys = ON")?;
        self.prepare_sync()?;
        self.allocate_missing_keys()?;
        Ok(())
    }

    fn add_columns(&self, table: &str, columns: &[(&str, &str)]) -> Result<()> {
        if !self.table_exists(table)? {
            return Ok(());
        }
        for (col, decl) in columns {
            if !self.has(table, col)? {
                self.exec(&format!("ALTER TABLE {table} ADD COLUMN {col} {decl}"))?;
            }
        }
        Ok(())
    }

    /// Once: every title in the one form titles have (`Fix-The-Login`), words kept as they were —
    /// a long title stays long until somebody edits it. A copy of the board is made beside it
    /// first, `<db>.before-dash-titles`.
    fn dash_titles(&self, path: &str) -> Result<()> {
        if self.migrated("dash-titles")? {
            return Ok(());
        }
        let mut changes = Vec::new();
        for table in ["story", "epic"] {
            if !self.table_exists(table)? {
                continue;
            }
            for row in self.all(&format!("SELECT id, title FROM {table}"), &[])? {
                let title = js::s(&row, "title").unwrap_or("").to_string();
                let fixed = crate::names::dashed(&title).trim_matches('-').to_string();
                if !fixed.is_empty() && fixed != title {
                    changes.push((table, js::i(&row, "id").unwrap_or(0), fixed));
                }
            }
        }
        if !changes.is_empty() && path != ":memory:" && !path.is_empty() {
            let copy = format!("{path}.before-dash-titles");
            let _ = std::fs::remove_file(&copy);
            self.exec(&format!("VACUUM INTO '{}'", copy.replace('\'', "''")))?;
        }
        self.atomically(|| {
            for (table, id, title) in &changes {
                self.run(&format!("UPDATE {table} SET title = ? WHERE id = ?"), &[text(title), int(*id)])?;
            }
            self.run(
                "INSERT INTO pref (\"key\", \"value\") VALUES (?, '1') ON CONFLICT(\"key\") DO NOTHING",
                &[text("schema.dash-titles")],
            )?;
            Ok(())
        })
    }

    fn migrated(&self, name: &str) -> Result<bool> {
        Ok(self.get("SELECT 1 FROM pref WHERE \"key\" = ?", &[text(&format!("schema.{name}"))])?.is_some())
    }

    pub(crate) fn atomically(&self, f: impl FnOnce() -> Result<()>) -> Result<()> {
        self.exec("BEGIN IMMEDIATE")?;
        match f() {
            Ok(()) => self.exec("COMMIT"),
            Err(e) => {
                let _ = self.exec("ROLLBACK");
                Err(e)
            }
        }
    }

    fn give_discussions_to_epics_too(&self) -> Result<()> {
        if self.has("decision", "epic_id")? && self.has("round", "epic_id")? && self.has("decision_check", "story_id")? {
            return Ok(());
        }
        self.exec("PRAGMA foreign_keys = OFF")?;
        self.exec("PRAGMA legacy_alter_table = ON")?;
        let out = self.atomically(|| {
            for (table, create) in [("decision", DECISION_TABLE), ("round", ROUND_TABLE)] {
                if self.has(table, "epic_id")? {
                    continue;
                }
                let columns = self
                    .all("SELECT name FROM pragma_table_info(?)", &[text(table)])?
                    .iter()
                    .filter_map(|r| js::s(r, "name").map(String::from))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.exec(&format!("ALTER TABLE {table} RENAME TO {table}_old"))?;
                self.exec(create)?;
                self.exec(&format!("INSERT INTO {table} ({columns}) SELECT {columns} FROM {table}_old"))?;
                self.exec(&format!("DROP TABLE {table}_old"))?;
            }
            if !self.has("decision_check", "story_id")? {
                self.exec("ALTER TABLE decision_check RENAME TO decision_check_old")?;
                self.exec(DECISION_CHECK_TABLE)?;
                self.exec(
                    "
        INSERT INTO decision_check (id, story_id, decision_id, run, verdict, evidence, at)
        SELECT c.id, d.story_id, c.decision_id, c.run, c.verdict, c.evidence, c.at
        FROM decision_check_old c JOIN decision d ON d.id = c.decision_id
      ",
                )?;
                self.exec("DROP TABLE decision_check_old")?;
            }
            Ok(())
        });
        self.exec("PRAGMA legacy_alter_table = OFF")?;
        self.exec("PRAGMA foreign_keys = ON")?;
        out
    }

    fn split_sessions_out(&self) -> Result<()> {
        if !self.has("story", "status")? || self.migrated("sessions-split")? {
            return Ok(());
        }
        self.atomically(|| {
            self.add_columns(
                "story",
                &[
                    ("session_id", "TEXT"),
                    ("session_alive", "INTEGER NOT NULL DEFAULT 0"),
                    ("auto_send", "INTEGER NOT NULL DEFAULT 0"),
                    ("terminal_window_id", "TEXT"),
                    ("work_path", "TEXT"),
                    ("head_at_start", "TEXT"),
                    ("auto_closed", "INTEGER NOT NULL DEFAULT 0"),
                ],
            )?;
            self.exec("DELETE FROM session_event WHERE story_id NOT IN (SELECT id FROM story)")?;
            self.exec(
                "
      UPDATE story SET state = CASE status
        WHEN 'BACKLOG'   THEN 'Backlog'
        WHEN 'COMPLETED' THEN 'Done'
        ELSE 'Working'
      END
    ",
            )?;
            self.exec(
                "
      INSERT INTO session (story_id, session_id, alive, status, terminal_window_id, work_path,
                           head_at_start, auto_send, auto_closed, started_at, ended_at)
      SELECT id, session_id, session_alive,
             CASE WHEN status IN ('BACKLOG', 'COMPLETED') THEN 'IDLE' ELSE status END,
             terminal_window_id, work_path, head_at_start, auto_send, auto_closed,
             created_at, CASE WHEN session_alive = 1 THEN NULL ELSE updated_at END
      FROM story WHERE session_id IS NOT NULL AND session_id <> ''
    ",
            )?;
            self.exec(
                "
      INSERT INTO session (story_id, session_id, alive, status, auto_send, started_at)
      SELECT id, NULL, 0, 'IDLE', 1, created_at
      FROM story WHERE auto_send = 1 AND (session_id IS NULL OR session_id = '')
    ",
            )?;
            self.exec(
                "
      UPDATE session_event SET kind = 'state', status = CASE status WHEN 'BACKLOG' THEN 'Backlog' ELSE 'Done' END
      WHERE status IN ('BACKLOG', 'COMPLETED')
    ",
            )?;
            self.run(
                "INSERT INTO pref (\"key\", \"value\") VALUES (?, '1') ON CONFLICT(\"key\") DO NOTHING",
                &[text("schema.sessions-split")],
            )?;
            Ok(())
        })?;
        for col in
            ["status", "session_id", "session_alive", "auto_send", "terminal_window_id", "work_path", "head_at_start", "auto_closed"]
        {
            let _ = self.exec(&format!("ALTER TABLE story DROP COLUMN {col}"));
        }
        Ok(())
    }

    fn prepare_sync(&self) -> Result<()> {
        for t in SYNCED {
            self.add_columns(t, &[("uid", "TEXT")])?;
        }
        self.exec(
            "
    CREATE TABLE IF NOT EXISTS outbox (
      tbl    TEXT NOT NULL,
      row_id INTEGER NOT NULL,
      uid    TEXT,
      op     TEXT NOT NULL,
      at     INTEGER NOT NULL,
      PRIMARY KEY (tbl, row_id)
    );
    CREATE TABLE IF NOT EXISTS sync_flag (
      id        INTEGER PRIMARY KEY CHECK (id = 1),
      recording INTEGER NOT NULL DEFAULT 0,
      applying  INTEGER NOT NULL DEFAULT 0
    );
    INSERT OR IGNORE INTO sync_flag (id) VALUES (1);
    -- A server that died in the middle of applying would otherwise stop recording for good.
    UPDATE sync_flag SET applying = 0;
  ",
        )?;
        for t in SYNCED {
            self.exec(&format!("UPDATE {t} SET uid = {UUID} WHERE uid IS NULL"))?;
            self.exec(&format!("CREATE UNIQUE INDEX IF NOT EXISTS idx_{t}_uid ON {t}(uid)"))?;
            self.exec(&format!(
                "
      CREATE TRIGGER IF NOT EXISTS sync_{t}_insert AFTER INSERT ON {t} BEGIN
        UPDATE {t} SET uid = {UUID} WHERE rowid = NEW.rowid AND uid IS NULL;
        INSERT OR REPLACE INTO outbox (tbl, row_id, uid, op, at)
          SELECT '{t}', NEW.rowid, (SELECT uid FROM {t} WHERE rowid = NEW.rowid), 'upsert', {MS}
          WHERE {RECORDING};
      END;
      CREATE TRIGGER IF NOT EXISTS sync_{t}_update AFTER UPDATE ON {t} BEGIN
        INSERT OR REPLACE INTO outbox (tbl, row_id, uid, op, at)
          SELECT '{t}', NEW.rowid, NEW.uid, 'upsert', {MS}
          WHERE {RECORDING} AND NEW.uid IS NOT NULL;
      END;
      CREATE TRIGGER IF NOT EXISTS sync_{t}_delete AFTER DELETE ON {t} BEGIN
        INSERT OR REPLACE INTO outbox (tbl, row_id, uid, op, at)
          SELECT '{t}', OLD.rowid, OLD.uid, 'delete', {MS}
          WHERE {RECORDING} AND OLD.uid IS NOT NULL;
      END;
    "
            ))?;
        }
        Ok(())
    }

    fn allocate_missing_keys(&self) -> Result<()> {
        let rows = self.all("SELECT id, project_path FROM story WHERE key_num = 0 ORDER BY created_at, id", &[])?;
        for row in rows {
            let k = self.allocate_key(None)?;
            self.run("UPDATE story SET key_num = ? WHERE id = ?", &[int(k), opt_int(js::i(&row, "id"))])?;
        }
        Ok(())
    }

    // ── Sync bookkeeping (the cloud itself is phase B) ───────────────────────

    pub fn board_is_empty(&self) -> Result<bool> {
        Ok(self.get("SELECT 1 FROM story UNION ALL SELECT 1 FROM epic LIMIT 1", &[])?.is_none())
    }

    pub fn sync_recording(&self) -> Result<bool> {
        Ok(self.get("SELECT recording FROM sync_flag WHERE id = 1", &[])?.map(|r| js::t(&r, "recording")).unwrap_or(false))
    }

    pub fn set_sync_recording(&self, on: bool, snapshot: bool) -> Result<()> {
        self.atomically(|| {
            self.run("UPDATE sync_flag SET recording = ? WHERE id = 1", &[int(on as i64)])?;
            if on && snapshot {
                for t in SYNCED {
                    self.exec(&format!(
                        "INSERT OR REPLACE INTO outbox (tbl, row_id, uid, op, at)
                 SELECT '{t}', rowid, uid, 'upsert', {MS} FROM {t} WHERE uid IS NOT NULL"
                    ))?;
                }
            }
            if !on {
                self.exec("DELETE FROM outbox")?;
            }
            Ok(())
        })
    }

    pub fn outbox_size(&self) -> Result<i64> {
        Ok(self.get("SELECT COUNT(*) AS n FROM outbox", &[])?.and_then(|r| js::i(&r, "n")).unwrap_or(0))
    }

    pub fn backup_to(&self, file: &str) -> Result<()> {
        self.run("VACUUM INTO ?", &[text(file)])?;
        Ok(())
    }

    // ── Keys ─────────────────────────────────────────────────────────────────

    pub fn use_cloud_keys(&self, on: bool) {
        self.cloud_keys.set(on);
    }

    pub(crate) fn counter(&self, name: &str) -> Result<i64> {
        Ok(self.get("SELECT next FROM key_seq WHERE project_path = ?", &[text(name)])?.and_then(|r| js::i(&r, "next")).unwrap_or(1))
    }

    pub(crate) fn set_counter(&self, name: &str, next: i64) -> Result<()> {
        self.run(
            "INSERT INTO key_seq (project_path, next) VALUES (?, ?)
     ON CONFLICT(project_path) DO UPDATE SET next = excluded.next",
            &[text(name), int(next)],
        )?;
        Ok(())
    }

    fn highest_key(&self, except: Option<i64>) -> Result<i64> {
        Ok(self
            .get(
                "SELECT MAX(n) AS n FROM (
           SELECT MAX(key_num) AS n FROM story WHERE id IS NOT ?
           UNION ALL SELECT MAX(key_num) FROM epic
         )",
                &[opt_int(except)],
            )?
            .and_then(|r| js::i(&r, "n"))
            .unwrap_or(0))
    }

    fn allocate_key(&self, except: Option<i64>) -> Result<i64> {
        if self.cloud_keys.get() {
            let n = self.counter(PROVISIONAL)?;
            self.set_counter(PROVISIONAL, n + 1)?;
            return Ok(-n);
        }
        let next = self.counter(ACCOUNT)?.max(self.highest_key(except)? + 1);
        self.set_counter(ACCOUNT, next + 1)?;
        Ok(next)
    }

    fn reserve_key(&self, key_num: i64) -> Result<i64> {
        if key_num < 1 {
            return self.allocate_key(None);
        }
        self.set_counter(ACCOUNT, self.counter(ACCOUNT)?.max(key_num + 1))?;
        Ok(key_num)
    }

    fn key_for(&self, cloud_key: Option<i64>, key_num: Option<i64>) -> Result<i64> {
        match (cloud_key, key_num) {
            (Some(c), _) if c > 0 => self.reserve_key(c),
            (_, None) => self.allocate_key(None),
            (_, Some(k)) => self.reserve_key(k),
        }
    }

    pub fn provisional_keys(&self) -> Result<Vec<Row>> {
        self.all(
            "SELECT 'story' AS kind, id, key_num, project_path, created_at FROM story WHERE key_num < 0
       UNION ALL
       SELECT 'epic', id, key_num, project_path, created_at FROM epic WHERE key_num < 0
       ORDER BY created_at, id",
            &[],
        )
    }

    pub fn assign_key(&self, kind: &str, id: i64, key_num: i64) -> Result<Option<String>> {
        let table = match kind {
            "epic" => "epic",
            "story" => "story",
            _ => return Ok(None),
        };
        if key_num < 1 {
            return Ok(None);
        }
        let Some(row) = self.get(&format!("SELECT key_num FROM {table} WHERE id = ?"), &[int(id)])? else { return Ok(None) };
        let old = js::i(&row, "key_num").unwrap_or(0);
        if old > 0 {
            return Ok(None);
        }
        self.run(&format!("UPDATE {table} SET key_num = ? WHERE id = ?"), &[int(key_num), int(id)])?;
        self.set_counter(ACCOUNT, self.counter(ACCOUNT)?.max(key_num + 1))?;
        Ok(Some(format!("K~{}", -old)))
    }

    // ── Stories ──────────────────────────────────────────────────────────────

    pub fn list_stories(&self) -> Result<Vec<Row>> {
        self.all(&Q_ALL, &[])
    }

    pub fn get_story(&self, id: i64) -> Result<Option<Row>> {
        self.get(&Q_ID, &[int(id)])
    }

    /// `getStory(n)` with a JavaScript number, which may not be an integer at all.
    pub fn get_story_f(&self, id: f64) -> Result<Option<Row>> {
        self.get(&Q_ID, &[real_or_int(id)])
    }

    pub fn get_story_by_key(&self, project_path: &str, key_num: f64) -> Result<Option<Row>> {
        self.get(&Q_KEY, &[text(project_path), real_or_int(key_num)])
    }

    pub fn get_story_by_key_anywhere(&self, key_num: f64) -> Result<Option<Row>> {
        self.get(&Q_KEY_ANY, &[real_or_int(key_num)])
    }

    pub fn stories_of_project(&self, project_path: &str) -> Result<Vec<Row>> {
        self.all(&Q_PROJECT, &[text(project_path)])
    }

    pub fn stories_of_epic(&self, epic_id: i64) -> Result<Vec<Row>> {
        self.all(&Q_EPIC, &[int(epic_id)])
    }

    pub fn child_stories(&self, story_id: i64) -> Result<Vec<Row>> {
        self.all(&Q_PARENT, &[int(story_id)])
    }

    pub fn project_recency(&self) -> Result<Vec<Row>> {
        self.all("SELECT project_path, MAX(updated_at) AS at FROM story GROUP BY project_path", &[])
    }

    pub fn create_story(&self, n: NewStory) -> Result<Row> {
        let t = js::now();
        let key = self.key_for(n.cloud_key, n.key_num)?;
        let description = match &n.description {
            Some(v) if js::truthy(v) => bind(v, 3)?,
            _ => text(""),
        };
        let p = vec![
            int(key),
            bind(&n.title, 2)?,
            description,
            text(&n.project_path),
            opt_int(n.epic_id),
            opt_int(n.parent_story_id),
            n.prompt.as_ref().map(|v| bind(v, 7)).transpose()?.unwrap_or(text("")),
            n.body.as_ref().map(|v| bind(v, 8)).transpose()?.unwrap_or(text("")),
            n.color.as_ref().map(|v| bind(v, 9)).transpose()?.unwrap_or(text("yellow")),
            n.lang.as_ref().map(|v| bind(v, 10)).transpose()?.unwrap_or(text("")),
            n.kind.as_ref().filter(|v| !v.is_null()).map(|v| bind(v, 11)).transpose()?.unwrap_or(text("")),
            n.module.as_ref().filter(|v| !v.is_null()).map(|v| bind(v, 12)).transpose()?.unwrap_or(text("")),
            text(n.state.as_deref().unwrap_or("Backlog")),
            int(n.sort_hint.unwrap_or(0)),
            int(t),
            int(t),
        ];
        let (_, id) = self.run(
            "
    INSERT INTO story (key_num, title, description, project_path, epic_id, parent_story_id, prompt, body,
                       color, lang, type, module, state, sort_hint, created_at, updated_at)
    VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
  ",
            &p,
        )?;
        self.record_event(id, "state", n.state.as_deref().unwrap_or("Backlog"), None)?;
        if n.auto_send {
            self.set_auto_send(id, true)?;
        }
        self.must_story(id)
    }

    fn must_story(&self, id: i64) -> Result<Row> {
        self.get_story(id)?.ok_or_else(|| Error("story vanished".into()))
    }

    pub fn session_ids(&self) -> Result<Vec<String>> {
        Ok(self
            .all("SELECT session_id FROM session WHERE session_id IS NOT NULL AND session_id <> ''", &[])?
            .iter()
            .filter_map(|r| js::s(r, "session_id").map(String::from))
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn import_story(
        &self,
        title: &str,
        description: &str,
        project_path: &Value,
        session_id: &str,
        started_at: f64,
        ended_at: f64,
        cloud_key: Option<i64>,
    ) -> Result<Row> {
        let t = js::now();
        let born = if started_at.is_finite() && started_at != 0.0 { started_at } else { t as f64 };
        let last = if ended_at.is_finite() && ended_at != 0.0 { ended_at } else { born };
        let key = self.key_for(cloud_key, None)?;
        let (_, id) = self.run(
            "
    INSERT INTO story (key_num, title, description, project_path, prompt, state, imported_at, created_at, updated_at)
    VALUES (?, ?, ?, ?, '', 'Working', ?, ?, ?)
  ",
            &[int(key), text(title), text(description), bind(project_path, 4)?, int(t), SqlV::Real(born), SqlV::Real(last)],
        )?;
        self.run(
            "
    INSERT INTO session (story_id, session_id, alive, status, started_at, ended_at) VALUES (?, ?, 0, 'IDLE', ?, ?)
  ",
            &[int(id), text(session_id), SqlV::Real(born), SqlV::Real(last)],
        )?;
        self.record_event(id, "state", "Working", Some(SqlV::Real(last)))?;
        self.record_event(id, "session", "IDLE", Some(SqlV::Real(last)))?;
        self.must_story(id)
    }

    fn would_cycle(&self, id: i64, parent: f64) -> Result<bool> {
        let mut at = parent;
        let mut seen = HashSet::new();
        while at != 0.0 && !at.is_nan() {
            if at == id as f64 || !seen.insert(at.to_bits()) {
                return Ok(true);
            }
            at = self
                .get("SELECT parent_story_id FROM story WHERE id = ?", &[real_or_int(at)])?
                .and_then(|r| r.get("parent_story_id").and_then(|v| v.as_f64()))
                .unwrap_or(0.0);
        }
        Ok(false)
    }

    /// `patchStory(id, fields)`: `fields` is the request's object as JavaScript saw it.
    pub fn patch_story(&self, id: i64, fields: &Row) -> Result<Option<Row>> {
        // Refused before anything is written, so a refusal leaves the story as it was.
        let current = self.get_story(id)?;
        if let Some(why) = current.as_ref().and_then(|c| reason_refusal("story", c, fields, &STATES)) {
            return err(why);
        }
        if let (Some(v), Some(_)) = (fields.get("type"), &current) {
            if let Some(why) = type_refusal(&self.all_types()?, v) {
                return err(why);
            }
        }
        let mut wanted = fields.clone();
        // "No type" and "no module" are the empty word, never NULL: the columns hold text.
        for k in ["type", "module"] {
            if wanted.get(k).is_some_and(Value::is_null) {
                wanted.insert(k.into(), Value::String(String::new()));
            }
        }
        if let Some(p) = wanted.get("parent_story_id") {
            if !p.is_null() && self.would_cycle(id, js::to_number(p))? {
                wanted.shift_remove("parent_story_id");
            }
        }
        let entries: Vec<(&String, &Value)> = wanted.iter().filter(|(k, _)| PATCHABLE.contains(&k.as_str())).collect();
        if !entries.is_empty() {
            let set = entries.iter().map(|(k, _)| format!("{k} = ?")).collect::<Vec<_>>().join(", ");
            let mut p = Vec::new();
            for (i, (_, v)) in entries.iter().enumerate() {
                p.push(bind(&bool_to_num(v), i + 1)?);
            }
            p.push(int(js::now()));
            p.push(int(id));
            self.run(&format!("UPDATE story SET {set}, updated_at = ? WHERE id = ?"), &p)?;
        }
        let reason = reason_in(fields).flatten();
        if let Some(s) = fields.get("state") {
            self.set_state_why(id, s, reason.as_deref())?;
        } else if let (Some(r), Some(c)) = (&reason, &current) {
            // A new reason for a story that stays put aside; one for any other story means nothing.
            if is_parked(js::s(c, "state")) {
                self.run("UPDATE story SET state_reason = ?, updated_at = ? WHERE id = ?", &[text(r), int(js::now()), int(id)])?;
            }
        }
        if let Some(a) = fields.get("auto_send") {
            self.set_auto_send(id, js::truthy(a))?;
        }
        self.get_story(id)
    }

    pub fn set_state(&self, id: i64, state: &Value) -> Result<Option<Row>> {
        self.set_state_why(id, state, None)
    }

    /// `set_state` with the reason Postponed and Discarded need. Any other state clears it.
    pub fn set_state_why(&self, id: i64, state: &Value, reason: Option<&str>) -> Result<Option<Row>> {
        let Some(state) = state.as_str().filter(|s| STATES.contains(s)) else { return self.get_story(id) };
        let Some(story) = self.get_story(id)? else { return Ok(None) };
        let parked = PARKED.contains(&state);
        let reason = reason.map(js::trim).filter(|r| !r.is_empty());
        if js::s(&story, "state") == Some(state) {
            if let (true, Some(r)) = (parked, reason) {
                if js::s(&story, "state_reason") != Some(r) {
                    self.run("UPDATE story SET state_reason = ?, updated_at = ? WHERE id = ?", &[text(r), int(js::now()), int(id)])?;
                    return self.get_story(id);
                }
            }
            return Ok(Some(story));
        }
        if parked && reason.is_none() {
            return err(reason_needed("story"));
        }
        let completed = if state == "Done" {
            match story.get("completed_at") {
                Some(v) if js::truthy(v) => bind(v, 2)?,
                _ => int(js::now()),
            }
        } else {
            SqlV::Null
        };
        self.run(
            "UPDATE story SET state = ?, state_reason = ?, completed_at = ?, updated_at = ? WHERE id = ?",
            &[text(state), opt_text(if parked { reason } else { None }), completed, int(js::now()), int(id)],
        )?;
        self.record_event(id, "state", state, None)?;
        self.tickets_follow(id, state)?;
        self.get_story(id)
    }

    pub fn set_state_str(&self, id: i64, state: &str) -> Result<Option<Row>> {
        self.set_state(id, &Value::from(state))
    }

    pub fn set_completed(&self, id: i64, completed: bool) -> Result<Option<Row>> {
        let Some(story) = self.get_story(id)? else { return Ok(None) };
        if completed {
            return self.set_state_str(id, "Done");
        }
        let has_session = js::t(&story, "session_id");
        self.set_state_str(id, if has_session { "Working" } else { "Backlog" })?;
        if has_session {
            if self.current_session(id)?.and_then(|s| js::s(&s, "status").map(String::from)).as_deref() == Some("IDLE") {
                self.record_event(id, "session", "IDLE", None)?;
            }
            self.apply_derived_status(id, "IDLE", js::t(&story, "session_alive"), None)?;
        }
        self.get_story(id)
    }

    pub fn delete_story(&self, id: i64) -> Result<()> {
        self.delete_story_seen(id, &mut HashSet::new())
    }

    fn delete_story_seen(&self, id: i64, seen: &mut HashSet<i64>) -> Result<()> {
        if !seen.insert(id) {
            return Ok(());
        }
        for child in self.all("SELECT id FROM story WHERE parent_story_id = ?", &[int(id)])? {
            if let Some(c) = js::i(&child, "id") {
                self.delete_story_seen(c, seen)?;
            }
        }
        let p = [int(id)];
        self.run("DELETE FROM decision_check WHERE story_id = ?", &p)?;
        self.run("DELETE FROM decision_check WHERE decision_id IN (SELECT id FROM decision WHERE story_id = ?)", &p)?;
        self.run("DELETE FROM decision WHERE story_id = ?", &p)?;
        self.run("DELETE FROM check_item WHERE story_id = ?", &p)?;
        self.run("DELETE FROM round WHERE story_id = ?", &p)?;
        self.run("DELETE FROM story_log WHERE story_id = ?", &p)?;
        self.run("DELETE FROM dependency WHERE story_id = ? OR depends_on = ?", &[int(id), int(id)])?;
        self.run("DELETE FROM session WHERE story_id = ?", &p)?;
        self.run("DELETE FROM session_event WHERE story_id = ?", &p)?;
        self.run("DELETE FROM story WHERE id = ?", &p)?;
        Ok(())
    }

    // ── Sessions ─────────────────────────────────────────────────────────────

    pub fn current_session(&self, story_id: i64) -> Result<Option<Row>> {
        self.get("SELECT * FROM session WHERE story_id = ? ORDER BY started_at DESC, id DESC LIMIT 1", &[int(story_id)])
    }

    pub fn list_sessions(&self, story_id: i64) -> Result<Vec<Row>> {
        self.all("SELECT * FROM session WHERE story_id = ? ORDER BY started_at, id", &[int(story_id)])
    }

    pub fn get_session(&self, row_id: f64) -> Result<Option<Row>> {
        self.get("SELECT * FROM session WHERE id = ?", &[real_or_int(row_id)])
    }

    pub fn get_session_by_claude_id(&self, session_id: &str) -> Result<Option<Row>> {
        self.get("SELECT * FROM session WHERE session_id = ? ORDER BY started_at DESC, id DESC LIMIT 1", &[text(session_id)])
    }

    fn session_slot(&self, story_id: i64) -> Result<Row> {
        if let Some(cur) = self.current_session(story_id)? {
            return Ok(cur);
        }
        let (_, id) = self.run("INSERT INTO session (story_id, started_at) VALUES (?, ?)", &[int(story_id), int(js::now())])?;
        self.get("SELECT * FROM session WHERE id = ?", &[int(id)])?.ok_or_else(|| Error("session vanished".into()))
    }

    pub fn attach_session(&self, story_id: i64, session_id: &str, opened_with: Option<&str>) -> Result<Option<Row>> {
        let slot = self.session_slot(story_id)?;
        let slot_id = js::i(&slot, "id").unwrap_or(0);
        if js::t(&slot, "session_id") {
            self.run("UPDATE session SET alive = 0, ended_at = COALESCE(ended_at, ?) WHERE id = ?", &[int(js::now()), int(slot_id)])?;
            self.run(
                "
      INSERT INTO session (story_id, session_id, alive, status, auto_send, opened_with, started_at)
      VALUES (?, ?, 1, 'IDLE', ?, ?, ?)
    ",
                &[int(story_id), text(session_id), opt_int(js::i(&slot, "auto_send")), opt_text(opened_with), int(js::now())],
            )?;
        } else {
            self.run(
                "
      UPDATE session SET session_id = ?, alive = 1, ended_at = NULL, opened_with = ?, started_at = ? WHERE id = ?
    ",
                &[text(session_id), opt_text(opened_with), int(js::now()), int(slot_id)],
            )?;
        }
        self.run("UPDATE story SET updated_at = ? WHERE id = ?", &[int(js::now()), int(story_id)])?;
        self.get_story(story_id)
    }

    /// The story, and every story split out of it, now belongs to `repo`: a session working there
    /// took it. The key stays — keys are numbered once for the whole machine, so it cannot meet
    /// another story's. An epic of the repository left behind lets the story go. Returns the
    /// stories that moved, each with the repository it came from, for their files to follow.
    pub fn move_story_repo(&self, story_id: i64, repo: &str) -> Result<Vec<(i64, String)>> {
        let rows = self.all(
            "WITH RECURSIVE fam(id) AS (SELECT ? UNION SELECT s.id FROM story s JOIN fam ON s.parent_story_id = fam.id)
             SELECT s.id, s.project_path FROM story s JOIN fam ON s.id = fam.id WHERE s.project_path <> ? ORDER BY s.id",
            &[int(story_id), text(repo)],
        )?;
        let moved: Vec<(i64, String)> =
            rows.iter().map(|r| (js::i(r, "id").unwrap_or(0), js::s(r, "project_path").unwrap_or("").to_string())).collect();
        for (id, _) in &moved {
            self.run(
                "UPDATE story SET project_path = ?, updated_at = ?,
                   epic_id = CASE WHEN (SELECT project_path FROM epic WHERE id = story.epic_id) = ? THEN epic_id ELSE NULL END
                 WHERE id = ?",
                &[text(repo), int(js::now()), text(repo), int(*id)],
            )?;
        }
        Ok(moved)
    }

    pub fn detach_session(&self, story_id: i64, previous: Option<&str>) -> Result<Option<Row>> {
        if let Some(cur) = self.current_session(story_id)? {
            let cur_id = js::i(&cur, "id").unwrap_or(0);
            let earlier = match previous {
                Some(p) if !p.is_empty() => self.get(
                    "SELECT * FROM session WHERE story_id = ? AND session_id = ? AND id <> ? ORDER BY id DESC LIMIT 1",
                    &[int(story_id), text(p), int(cur_id)],
                )?,
                _ => None,
            };
            if let Some(e) = earlier {
                self.run("DELETE FROM session WHERE id = ?", &[int(cur_id)])?;
                self.run("UPDATE session SET alive = 0, ended_at = NULL, status = 'IDLE' WHERE id = ?", &[opt_int(js::i(&e, "id"))])?;
            } else if let Some(p) = previous.filter(|p| !p.is_empty()) {
                self.run(
                    "UPDATE session SET session_id = ?, alive = 0, status = 'IDLE', ended_at = NULL WHERE id = ?",
                    &[text(p), int(cur_id)],
                )?;
            } else {
                self.run(
                    "
        UPDATE session SET session_id = NULL, alive = 0, status = 'IDLE', head_at_start = NULL,
                           terminal_window_id = NULL, ended_at = NULL WHERE id = ?
      ",
                    &[int(cur_id)],
                )?;
            }
        }
        self.run("UPDATE story SET updated_at = ? WHERE id = ?", &[int(js::now()), int(story_id)])?;
        self.get_story(story_id)
    }

    pub fn set_auto_send(&self, story_id: i64, on: bool) -> Result<Option<Row>> {
        let cur = self.current_session(story_id)?;
        if cur.is_none() && !on {
            return self.get_story(story_id);
        }
        let row = match cur {
            Some(c) => c,
            None => self.session_slot(story_id)?,
        };
        self.run("UPDATE session SET auto_send = ? WHERE id = ?", &[int(on as i64), opt_int(js::i(&row, "id"))])?;
        self.get_story(story_id)
    }

    fn set_session_column(&self, story_id: i64, column: &str, value: SqlV) -> Result<Option<Row>> {
        if let Some(cur) = self.current_session(story_id)? {
            self.run(&format!("UPDATE session SET {column} = ? WHERE id = ?"), &[value, opt_int(js::i(&cur, "id"))])?;
        }
        self.get_story(story_id)
    }

    pub fn set_terminal_window(&self, story_id: i64, window: Option<&str>) -> Result<Option<Row>> {
        self.set_session_column(story_id, "terminal_window_id", opt_text(window.filter(|w| !w.is_empty())))
    }

    pub fn set_work_path(&self, story_id: i64, work_path: Option<&str>) -> Result<Option<Row>> {
        self.set_session_column(story_id, "work_path", opt_text(work_path.filter(|w| !w.is_empty())))
    }

    pub fn set_auto_closed(&self, story_id: i64, on: bool) -> Result<Option<Row>> {
        self.set_session_column(story_id, "auto_closed", int(on as i64))
    }

    pub fn set_head_at_start(&self, story_id: i64, sha: Option<&str>) -> Result<Option<Row>> {
        self.set_session_column(story_id, "head_at_start", opt_text(sha.filter(|w| !w.is_empty())))
    }

    pub fn ask_close(&self, story_id: i64, by: Option<&str>) -> Result<Option<Row>> {
        if let Some(cur) = self.current_session(story_id)? {
            self.run(
                "UPDATE session SET close_asked_at = ?, close_asked_by = ? WHERE id = ?",
                &[int(js::now()), opt_text(by.filter(|b| !b.is_empty())), opt_int(js::i(&cur, "id"))],
            )?;
        }
        self.get_story(story_id)
    }

    pub fn cancel_close(&self, story_id: i64) -> Result<Option<Row>> {
        self.run(
            "UPDATE session SET close_asked_at = NULL, close_asked_by = NULL WHERE story_id = ? AND close_asked_at IS NOT NULL",
            &[int(story_id)],
        )?;
        self.get_story(story_id)
    }

    pub fn set_session_process(&self, row_id: i64, pid: Option<i64>, proc_start: Option<&str>) -> Result<usize> {
        Ok(self
            .run(
                "
    UPDATE session SET pid = ?, proc_start = ?
    WHERE id = ? AND (pid IS NOT ? OR proc_start IS NOT ?)
  ",
                &[opt_int(pid), opt_text(proc_start), int(row_id), opt_int(pid), opt_text(proc_start)],
            )?
            .0)
    }

    pub fn rebind_session(&self, row_id: i64, session_id: &str) -> Result<()> {
        let Some(old) = self.get("SELECT * FROM session WHERE id = ?", &[int(row_id)])? else { return Ok(()) };
        let at = js::now();
        self.run("UPDATE session SET alive = 0, ended_at = COALESCE(ended_at, ?) WHERE id = ?", &[int(at), int(row_id)])?;
        let g = |k: &str| -> SqlV {
            match old.get(k) {
                Some(Value::Number(n)) => n.as_i64().map(SqlV::Integer).unwrap_or(SqlV::Real(n.as_f64().unwrap_or(0.0))),
                Some(Value::String(s)) => text(s),
                _ => SqlV::Null,
            }
        };
        let started = (at).max(js::i(&old, "started_at").unwrap_or(0) + 1);
        self.run(
            "
    INSERT INTO session (story_id, session_id, alive, status, terminal_window_id, work_path, head_at_start,
                         auto_send, opened_with, pid, proc_start, started_at)
    VALUES (?, ?, 1, 'IDLE', ?, ?, ?, ?, ?, ?, ?, ?)
  ",
            &[
                g("story_id"),
                text(session_id),
                g("terminal_window_id"),
                g("work_path"),
                g("head_at_start"),
                g("auto_send"),
                g("opened_with"),
                g("pid"),
                g("proc_start"),
                int(started),
            ],
        )?;
        Ok(())
    }

    pub fn story_of_session(&self, session_id: &str) -> Result<Option<i64>> {
        Ok(self.get("SELECT story_id FROM session WHERE session_id = ? LIMIT 1", &[text(session_id)])?.and_then(|r| js::i(&r, "story_id")))
    }

    pub fn patch_session(&self, row_id: i64, fields: &Row) -> Result<Option<Row>> {
        let entries: Vec<(&String, &Value)> = fields.iter().filter(|(k, _)| SESSION_PATCHABLE.contains(&k.as_str())).collect();
        if !entries.is_empty() {
            let set = entries.iter().map(|(k, _)| format!("{k} = ?")).collect::<Vec<_>>().join(", ");
            let mut p = Vec::new();
            for (i, (_, v)) in entries.iter().enumerate() {
                p.push(bind(&bool_to_num(v), i + 1)?);
            }
            p.push(int(row_id));
            self.run(&format!("UPDATE session SET {set} WHERE id = ?"), &p)?;
        }
        self.get("SELECT * FROM session WHERE id = ?", &[int(row_id)])
    }

    /// `applyDerivedStatus(storyId, status, alive, known)`.
    pub fn apply_derived_status(&self, story_id: i64, status: &str, alive: bool, known: Option<&Row>) -> Result<()> {
        // (id, status, alive, ended_at, opened_with)
        let cur = match known {
            Some(k) => js::i(k, "session_row_id").map(|id| {
                (id, k.get("session_status").cloned(), k.get("session_alive").cloned(), k.get("session_ended_at").cloned(), k.get("opened_with").cloned())
            }),
            None => self.current_session(story_id)?.map(|s| {
                (js::i(&s, "id").unwrap_or(0), s.get("status").cloned(), s.get("alive").cloned(), s.get("ended_at").cloned(), s.get("opened_with").cloned())
            }),
        };
        let Some((cur_id, cur_status, cur_alive, cur_ended, opened_with)) = cur else { return Ok(()) };
        let alive_int = alive as i64;
        let status_changed = cur_status.as_ref().and_then(|v| v.as_str()) != Some(status);
        let alive_changed = cur_alive.as_ref().and_then(|v| v.as_f64()) != Some(alive_int as f64);
        if status_changed || alive_changed {
            let ended = if alive {
                SqlV::Null
            } else {
                match cur_ended {
                    Some(v) if !v.is_null() => bind(&v, 3)?,
                    _ => int(js::now()),
                }
            };
            self.run("UPDATE session SET status = ?, alive = ?, ended_at = ? WHERE id = ?", &[text(status), int(alive_int), ended, int(cur_id)])?;
            self.run("UPDATE story SET updated_at = ? WHERE id = ?", &[int(js::now()), int(story_id)])?;
            if status_changed {
                self.record_event(story_id, "session", status, None)?;
            }
        }
        let opened = opened_with.as_ref().and_then(|v| v.as_str().map(String::from));
        let opened_truthy = opened_with.as_ref().map(js::truthy).unwrap_or(false);
        if alive && (!opened_truthy || opened.as_deref().map(|o| STARTS_THE_WORK.contains(&o)).unwrap_or(false)) {
            let state = match known {
                Some(k) => js::s(k, "state").map(String::from),
                None => self.get("SELECT state FROM story WHERE id = ?", &[int(story_id)])?.and_then(|r| js::s(&r, "state").map(String::from)),
            };
            if let Some(s) = state {
                if NOT_YET_STARTED.contains(&s.as_str()) {
                    self.set_state_str(story_id, "Working")?;
                }
            }
        }
        Ok(())
    }

    fn record_event(&self, story_id: i64, kind: &str, status: &str, at: Option<SqlV>) -> Result<()> {
        self.run(
            "INSERT INTO session_event (story_id, kind, status, at) VALUES (?, ?, ?, ?)",
            &[int(story_id), text(kind), text(status), at.unwrap_or(int(js::now()))],
        )?;
        Ok(())
    }

    pub fn events_between(&self, from: i64, to: i64) -> Result<Vec<Row>> {
        self.all(
            &format!(
                "
    SELECT s.id, s.title, s.description, s.project_path, s.state, s.completed_at,
           CASE
             WHEN s.completed_at IS NOT NULL THEN 'COMPLETED'
             WHEN v.session_id IS NULL OR v.session_id = '' THEN 'BACKLOG'
             ELSE v.status
           END AS status,
           MAX(e.at) AS touched, COUNT(e.id) AS moves
    FROM session_event e JOIN story s ON s.id = e.story_id {CURRENT_SESSION}
    WHERE e.at >= ? AND e.at < ?
    GROUP BY s.id
    ORDER BY touched DESC
  "
            ),
            &[int(from), int(to)],
        )
    }

    // ── Epics ────────────────────────────────────────────────────────────────

    pub fn list_epics(&self, project_path: Option<&str>) -> Result<Vec<Row>> {
        match project_path {
            Some(p) => self.all(&format!("{} WHERE project_path = ? ORDER BY sort_hint, id", *EPIC_ROW), &[text(p)]),
            None => self.all(&format!("{} ORDER BY project_path, sort_hint, id", *EPIC_ROW), &[]),
        }
    }

    pub fn get_epic(&self, id: i64) -> Result<Option<Row>> {
        self.get(&format!("{} WHERE id = ?", *EPIC_ROW), &[int(id)])
    }

    pub fn get_epic_f(&self, id: f64) -> Result<Option<Row>> {
        self.get(&format!("{} WHERE id = ?", *EPIC_ROW), &[real_or_int(id)])
    }

    pub fn get_epic_by_key(&self, project_path: &str, key_num: f64) -> Result<Option<Row>> {
        self.get(&format!("{} WHERE project_path = ? AND key_num = ?", *EPIC_ROW), &[text(project_path), real_or_int(key_num)])
    }

    pub fn create_epic(&self, n: NewEpic) -> Result<Row> {
        let t = js::now();
        let key = self.key_for(n.cloud_key, n.key_num)?;
        let (_, id) = self.run(
            "
    INSERT INTO epic (key_num, project_path, title, body, lang, sort_hint, created_at, updated_at)
    VALUES (?, ?, ?, ?, ?, ?, ?, ?)
  ",
            &[
                int(key),
                text(&n.project_path),
                bind(&n.title, 3)?,
                n.body.as_ref().map(|v| bind(v, 4)).transpose()?.unwrap_or(text("")),
                n.lang.as_ref().map(|v| bind(v, 5)).transpose()?.unwrap_or(text("")),
                int(n.sort_hint.unwrap_or(0)),
                int(t),
                int(t),
            ],
        )?;
        self.get_epic(id)?.ok_or_else(|| Error("epic vanished".into()))
    }

    pub fn patch_epic(&self, id: i64, fields: &Row) -> Result<Option<Row>> {
        let Some(current) = self.get_epic(id)? else { return Ok(None) };
        if let Some(why) = reason_refusal("epic", &current, fields, &EPIC_STATES) {
            return err(why);
        }
        let mut wanted = fields.clone();
        if let Some(s) = wanted.get("state") {
            if !s.as_str().map(|s| EPIC_STATES.contains(&s)).unwrap_or(false) {
                wanted.shift_remove("state");
            }
        }
        let entries: Vec<(&String, &Value)> = wanted.iter().filter(|(k, _)| EPIC_PATCHABLE.contains(&k.as_str())).collect();
        if !entries.is_empty() {
            let set = entries.iter().map(|(k, _)| format!("{k} = ?")).collect::<Vec<_>>().join(", ");
            let mut p = Vec::new();
            for (i, (_, v)) in entries.iter().enumerate() {
                p.push(bind(&bool_to_num(v), i + 1)?);
            }
            p.push(int(js::now()));
            p.push(int(id));
            self.run(&format!("UPDATE epic SET {set}, updated_at = ? WHERE id = ?"), &p)?;
        }
        // The reason goes with the state: kept, or replaced, while the epic stays put aside, and
        // cleared the moment it is not.
        let Some(after) = self.get_epic(id)? else { return Ok(None) };
        let want = if is_parked(js::s(&after, "state")) {
            reason_in(fields).flatten().or_else(|| js::s(&after, "state_reason").map(String::from))
        } else {
            None
        };
        if want.as_deref() != js::s(&after, "state_reason") {
            self.run("UPDATE epic SET state_reason = ?, updated_at = ? WHERE id = ?", &[opt_text(want.as_deref()), int(js::now()), int(id)])?;
            return self.get_epic(id);
        }
        Ok(Some(after))
    }

    pub fn delete_epic(&self, id: i64) -> Result<()> {
        let p = [int(id)];
        self.run("DELETE FROM decision_check WHERE decision_id IN (SELECT id FROM decision WHERE epic_id = ?)", &p)?;
        self.run("DELETE FROM decision WHERE epic_id = ?", &p)?;
        self.run("DELETE FROM round WHERE epic_id = ?", &p)?;
        self.run("UPDATE story SET epic_id = NULL, updated_at = ? WHERE epic_id = ?", &[int(js::now()), int(id)])?;
        self.run("DELETE FROM epic WHERE id = ?", &p)?;
        Ok(())
    }

    pub fn restore_times(&self, kind: &str, id: i64, created: Option<i64>, updated: Option<i64>, completed: Option<i64>) -> Result<()> {
        if kind != "epic" && kind != "story" {
            return Ok(());
        }
        let mut set: Vec<(&str, i64)> = vec![];
        for (k, v) in [("created_at", created), ("updated_at", updated)] {
            if let Some(v) = v.filter(|v| *v > 0) {
                set.push((k, v));
            }
        }
        if kind == "story" {
            if let Some(v) = completed.filter(|v| *v > 0) {
                set.push(("completed_at", v));
            }
        }
        if set.is_empty() {
            return Ok(());
        }
        let sql = format!("UPDATE {kind} SET {} WHERE id = ?", set.iter().map(|(k, _)| format!("{k} = ?")).collect::<Vec<_>>().join(", "));
        let mut p: Vec<SqlV> = set.iter().map(|(_, v)| int(*v)).collect();
        p.push(int(id));
        self.run(&sql, &p)?;
        Ok(())
    }

    // ── Decisions ────────────────────────────────────────────────────────────

    pub fn list_decisions(&self, story_id: i64) -> Result<Vec<Row>> {
        self.all(&format!("{} WHERE d.story_id = ? ORDER BY d.n", *DECISION_ROW), &[int(story_id)])
    }

    pub fn list_epic_decisions(&self, epic_id: i64) -> Result<Vec<Row>> {
        self.all(&format!("{} WHERE d.epic_id = ? ORDER BY d.n", *DECISION_ROW), &[int(epic_id)])
    }

    pub fn epic_decisions(&self, epic_id: i64) -> Result<Vec<Row>> {
        let Some(epic) = self.get_epic(epic_id)? else { return Ok(vec![]) };
        let key = js::s(&epic, "key").unwrap_or("").to_string();
        Ok(self
            .list_epic_decisions(epic_id)?
            .into_iter()
            .map(|mut d| {
                let n = js::to_string(&js::or_null(&d, "n"));
                d.insert("owner".into(), "epic".into());
                d.insert("label".into(), format!("{key}·D{n}").into());
                d
            })
            .collect())
    }

    pub fn effective_decisions(&self, story_id: i64) -> Result<Vec<Row>> {
        let Some(story) = self.get_story(story_id)? else { return Ok(vec![]) };
        let mut out = match js::i(&story, "epic_id").filter(|e| *e != 0) {
            Some(e) if self.get_epic(e)?.is_some() => self.epic_decisions(e)?,
            _ => vec![],
        };
        for mut d in self.list_decisions(story_id)? {
            let n = js::to_string(&js::or_null(&d, "n"));
            d.insert("owner".into(), "story".into());
            d.insert("label".into(), format!("D{n}").into());
            out.push(d);
        }
        Ok(out)
    }

    pub fn decided_stories(&self) -> Result<HashSet<i64>> {
        Ok(self
            .all(
                "
        SELECT s.id FROM story s WHERE EXISTS (
          SELECT 1 FROM decision d
          WHERE d.superseded_by IS NULL AND (d.story_id = s.id OR d.epic_id = s.epic_id)
        )
      ",
                &[],
            )?
            .iter()
            .filter_map(|r| js::i(r, "id"))
            .collect())
    }

    pub fn get_decision(&self, id: f64) -> Result<Option<Row>> {
        self.get(&format!("{} WHERE d.id = ?", *DECISION_ROW), &[real_or_int(id)])
    }

    /// Points an out decision at the story the thing left out went to, or at none.
    pub fn set_decision_later(&self, id: i64, later_story_id: Option<i64>) -> Result<Option<Row>> {
        self.run("UPDATE decision SET later_story_id = ? WHERE id = ? AND kind = 'out'", &[opt_int(later_story_id), int(id)])?;
        self.get_decision(id as f64)
    }

    fn insert_decision(&self, column: &str, owner: i64, body: &Row) -> Result<Row> {
        if let Some(why) = decision_refusal(body) {
            return err(why);
        }
        let kind = js::trim(&js::str_or_empty(body.get("kind"))).to_string();
        let kind = if kind.is_empty() { "rule".to_string() } else { kind };
        let theme = js::trim(&js::str_or_empty(body.get("theme"))).to_string();
        let later = js::opt_number(body.get("later_story_id"));
        let later = if kind == "out" && js::is_integer(later) && later > 0.0 { Some(later as i64) } else { None };
        let given = js::opt_number(body.get("n"));
        let number = if js::is_integer(given) && given > 0.0 {
            given as i64
        } else {
            self.get(&format!("SELECT COALESCE(MAX(n), 0) + 1 AS n FROM decision WHERE {column} = ?"), &[int(owner)])?
                .and_then(|r| js::i(&r, "n"))
                .unwrap_or(1)
        };
        let at = js::opt_number(body.get("at"));
        let at = if at.is_nan() || at == 0.0 { int(js::now()) } else { SqlV::Real(at) };
        let (_, id) = self.run(
            &format!("
    INSERT INTO decision ({column}, n, text, source, at, kind, theme, later_story_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
  "),
            &[
                int(owner),
                int(number),
                bind_opt(body.get("text"), 3)?,
                body.get("source").map(|v| bind(v, 4)).transpose()?.unwrap_or(text("discussion")),
                at,
                text(&kind),
                opt_text(if kind == "theme" { Some(theme.as_str()) } else { None }),
                opt_int(later),
            ],
        )?;
        self.get_decision(id as f64)?.ok_or_else(|| Error("decision vanished".into()))
    }

    pub fn add_decision(&self, story_id: i64, body: &Row) -> Result<Row> {
        self.insert_decision("story_id", story_id, body)
    }

    pub fn add_epic_decision(&self, epic_id: i64, body: &Row) -> Result<Row> {
        self.insert_decision("epic_id", epic_id, body)
    }

    fn same_owner(a: &Row, b: &Row) -> bool {
        if js::t(a, "story_id") {
            js::i(a, "story_id") == js::i(b, "story_id")
        } else {
            a.get("epic_id").cloned().unwrap_or(Value::Null) == b.get("epic_id").cloned().unwrap_or(Value::Null)
        }
    }

    pub fn supersede_decision(&self, id: i64, by: Option<&Value>) -> Result<Option<Row>> {
        let Some(decision) = self.get_decision(id as f64)? else { return Ok(None) };
        let clear = match by {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.is_empty(),
            _ => false,
        };
        if clear {
            self.run("UPDATE decision SET superseded_by = NULL WHERE id = ?", &[int(id)])?;
            return self.get_decision(id as f64);
        }
        let other = self.get_decision(js::opt_number(by))?;
        match other {
            Some(o) if js::i(&o, "id") != Some(id) && Self::same_owner(&decision, &o) => {
                self.run("UPDATE decision SET superseded_by = ? WHERE id = ?", &[opt_int(js::i(&o, "id")), int(id)])?;
                self.get_decision(id as f64)
            }
            _ => Ok(Some(decision)),
        }
    }

    pub fn may_supersede(&self, id: i64, by: &Value) -> Result<bool> {
        let decision = self.get_decision(id as f64)?;
        let other = self.get_decision(js::to_number(by))?;
        Ok(match (decision, other) {
            (Some(d), Some(o)) => js::i(&o, "id") != js::i(&d, "id") && Self::same_owner(&d, &o),
            _ => false,
        })
    }

    // ── The counter-check ────────────────────────────────────────────────────

    pub fn latest_run(&self, story_id: i64) -> Result<i64> {
        Ok(self
            .get("SELECT COALESCE(MAX(run), 0) AS run FROM decision_check WHERE story_id = ?", &[int(story_id)])?
            .and_then(|r| js::i(&r, "run"))
            .unwrap_or(0))
    }

    /// The results a request sent, as JavaScript's `for (const r of results || [])` reads them.
    fn results_list(results: Option<&Value>) -> Result<Vec<Value>> {
        match results {
            None => Ok(vec![]),
            Some(v) if !js::truthy(v) => Ok(vec![]),
            Some(Value::Array(a)) => Ok(a.clone()),
            Some(Value::String(s)) => Ok(s.chars().map(|c| Value::String(c.to_string())).collect()),
            Some(_) => err("results is not iterable"),
        }
    }

    fn named<'a>(decisions: &'a [Row], r: &Value) -> Result<Option<&'a Row>> {
        let field = |k: &str| -> Result<Option<Value>> {
            match r {
                Value::Null => err(format!("Cannot read properties of null (reading '{k}')")),
                Value::Object(m) => Ok(m.get(k).cloned()),
                _ => Ok(None),
            }
        };
        let id = js::opt_number(field("decision_id")?.as_ref());
        if let Some(d) = decisions.iter().find(|d| js::f(d, "id") == id) {
            return Ok(Some(d));
        }
        let label = js::str_or_empty(field("label")?.as_ref());
        // A Map keeps the last decision for a label, as `new Map(entries)` does.
        if let Some(d) = decisions.iter().rev().find(|d| js::s(d, "label") == Some(label.as_str())) {
            return Ok(Some(d));
        }
        let n = js::opt_number(field("decision_n")?.as_ref());
        Ok(decisions.iter().rev().find(|d| js::s(d, "owner") == Some("story") && js::f(d, "n") == n))
    }

    fn verdict_of(r: &Value) -> String {
        let v = match r {
            Value::Object(m) => js::str_or_empty(m.get("verdict")),
            _ => String::new(),
        };
        js::trim(&v).to_lowercase().replacen("n/a", "na", 1)
    }

    pub fn record_run_checks(&self, story_id: i64, run: f64, results: Option<&Value>) -> Result<i64> {
        let decisions = self.effective_decisions(story_id)?;
        let t = js::now();
        let mut written = 0;
        for r in Self::results_list(results)? {
            let Some(d) = Self::named(&decisions, &r)? else { continue };
            let verdict = Self::verdict_of(&r);
            if !VERDICTS.contains(&verdict.as_str()) {
                continue;
            }
            let evidence = match &r {
                Value::Object(m) => match m.get("evidence") {
                    Some(v) if js::truthy(v) => js::to_string(v),
                    _ => String::new(),
                },
                _ => String::new(),
            };
            self.run(
                "
      INSERT INTO decision_check (story_id, decision_id, run, verdict, evidence, at) VALUES (?, ?, ?, ?, ?, ?)
    ",
                &[int(story_id), opt_int(js::i(d, "id")), real_or_int(run), text(&verdict), text(&evidence), int(t)],
            )?;
            written += 1;
        }
        Ok(written)
    }

    pub fn unanswered(&self, story_id: i64, results: Option<&Value>) -> Result<Vec<Row>> {
        let decisions = self.effective_decisions(story_id)?;
        let mut answered = HashSet::new();
        for r in Self::results_list(results)? {
            if let Some(d) = Self::named(&decisions, &r)? {
                if VERDICTS.contains(&Self::verdict_of(&r).as_str()) {
                    answered.insert(js::i(d, "id"));
                }
            }
        }
        Ok(decisions.into_iter().filter(|d| !js::t(d, "superseded_by") && !answered.contains(&js::i(d, "id"))).collect())
    }

    pub fn list_decision_checks(&self, story_id: i64) -> Result<Vec<Row>> {
        let labels: HashMap<Option<i64>, String> = self
            .effective_decisions(story_id)?
            .iter()
            .map(|d| (js::i(d, "id"), js::s(d, "label").unwrap_or("").to_string()))
            .collect();
        Ok(self
            .all(
                "
      SELECT c.*, d.n AS decision_n, d.text AS decision_text, d.epic_id AS decision_epic_id
      FROM decision_check c JOIN decision d ON d.id = c.decision_id
      WHERE c.story_id = ?
      ORDER BY c.run, d.epic_id IS NULL, d.n
    ",
                &[int(story_id)],
            )?
            .into_iter()
            .map(|mut c| {
                let label = labels
                    .get(&js::i(&c, "decision_id"))
                    .cloned()
                    .unwrap_or_else(|| format!("D{}", js::to_string(&js::or_null(&c, "decision_n"))));
                c.insert("label".into(), label.into());
                c
            })
            .collect())
    }

    pub fn open_violations(&self, story_id: i64) -> Result<Vec<Row>> {
        let standing: HashSet<Option<i64>> =
            self.effective_decisions(story_id)?.iter().filter(|d| !js::t(d, "superseded_by")).map(|d| js::i(d, "id")).collect();
        // A Map: insertion order kept, a key deleted and set again goes to the end.
        let mut open: Vec<(Option<i64>, Row)> = Vec::new();
        for c in self.list_decision_checks(story_id)? {
            let id = js::i(&c, "decision_id");
            if !standing.contains(&id) {
                continue;
            }
            match js::s(&c, "verdict") {
                Some("violated") => {
                    if let Some(slot) = open.iter_mut().find(|(k, _)| *k == id) {
                        slot.1 = c;
                    } else {
                        open.push((id, c));
                    }
                }
                Some("kept") => open.retain(|(k, _)| *k != id),
                _ => {}
            }
        }
        Ok(open.into_iter().map(|(_, c)| c).collect())
    }

    // ── The checklist ────────────────────────────────────────────────────────

    pub fn list_check_items(&self, story_id: i64) -> Result<Vec<Row>> {
        self.all("SELECT * FROM check_item WHERE story_id = ? ORDER BY n", &[int(story_id)])
    }

    pub fn set_check_items(&self, story_id: i64, items: &[Value]) -> Result<Vec<Row>> {
        self.run("DELETE FROM check_item WHERE story_id = ?", &[int(story_id)])?;
        let t = js::now();
        let mut n = 0;
        for item in items {
            let Value::Object(m) = item else { continue };
            let raw = js::str_or_empty(m.get("text"));
            let txt = js::trim(&raw);
            if txt.is_empty() {
                continue;
            }
            n += 1;
            let pick = |k: &str, pos: usize, d: &str| -> Result<SqlV> {
                match m.get(k) {
                    Some(v) if js::truthy(v) => bind(v, pos),
                    _ => Ok(text(d)),
                }
            };
            self.run(
                "INSERT INTO check_item (story_id, n, text, state, evidence, by, at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                &[int(story_id), int(n), text(txt), pick("state", 4, "todo")?, pick("evidence", 5, "")?, pick("by", 6, "claude")?, int(t)],
            )?;
        }
        self.list_check_items(story_id)
    }

    pub fn check_item_story(&self, id: f64) -> Result<Option<i64>> {
        Ok(self.get("SELECT story_id FROM check_item WHERE id = ?", &[real_or_int(id)])?.and_then(|r| js::i(&r, "story_id")))
    }

    pub fn patch_check_item(&self, id: i64, fields: &Row) -> Result<Option<Row>> {
        let entries: Vec<(&String, &Value)> = fields.iter().filter(|(k, _)| CHECK_PATCHABLE.contains(&k.as_str())).collect();
        if !entries.is_empty() {
            let set = entries.iter().map(|(k, _)| format!("{k} = ?")).collect::<Vec<_>>().join(", ");
            let mut p = Vec::new();
            for (i, (_, v)) in entries.iter().enumerate() {
                p.push(bind(v, i + 1)?);
            }
            p.push(int(js::now()));
            p.push(int(id));
            self.run(&format!("UPDATE check_item SET {set}, at = ? WHERE id = ?"), &p)?;
        }
        self.get("SELECT * FROM check_item WHERE id = ?", &[int(id)])
    }

    // ── Dependencies ─────────────────────────────────────────────────────────

    pub fn dependencies_of(&self, story_id: i64) -> Result<Vec<Row>> {
        self.all(
            &format!(
                "
    SELECT s.id, s.key_num, {} AS \"key\", s.title, s.state, s.project_path
    FROM dependency d JOIN story s ON s.id = d.depends_on
    WHERE d.story_id = ? ORDER BY s.sort_hint, s.id
  ",
                key_text("s.key_num")
            ),
            &[int(story_id)],
        )
    }

    pub fn dependencies_finished_since(&self, story_id: i64, at: f64) -> Result<Vec<Row>> {
        let at = if at.is_nan() || at == 0.0 { 0.0 } else { at };
        self.all(
            &format!(
                "
    SELECT s.id, {} AS \"key\", s.title, s.completed_at
    FROM dependency d JOIN story s ON s.id = d.depends_on
    WHERE d.story_id = ? AND s.completed_at IS NOT NULL AND s.completed_at > ?
    ORDER BY s.completed_at, s.id
  ",
                key_text("s.key_num")
            ),
            &[int(story_id), SqlV::Real(at)],
        )
    }

    /// Keyed by the waiting story; each list holds `{id, key, title, state}`.
    pub fn dependencies_by_story(&self) -> Result<HashMap<i64, Vec<Row>>> {
        let rows = self.all(
            &format!(
                "
    SELECT d.story_id, s.id, {} AS \"key\", s.title, s.state
    FROM dependency d JOIN story s ON s.id = d.depends_on
    ORDER BY s.sort_hint, s.id
  ",
                key_text("s.key_num")
            ),
            &[],
        )?;
        let mut by: HashMap<i64, Vec<Row>> = HashMap::new();
        for r in rows {
            let mut m = Row::new();
            for k in ["id", "key", "title", "state"] {
                m.insert(k.into(), js::or_null(&r, k));
            }
            by.entry(js::i(&r, "story_id").unwrap_or(0)).or_default().push(m);
        }
        Ok(by)
    }

    pub fn dependents_of(&self, story_id: i64) -> Result<Vec<Row>> {
        self.all(
            &format!(
                "
    SELECT s.id, s.key_num, {} AS \"key\", s.title, s.state, s.project_path
    FROM dependency d JOIN story s ON s.id = d.story_id
    WHERE d.depends_on = ? ORDER BY s.sort_hint, s.id
  ",
                key_text("s.key_num")
            ),
            &[int(story_id)],
        )
    }

    /// The stories another repository handed over: those whose text has a `## Handover` part.
    pub fn handed_over(&self) -> Result<Vec<Row>> {
        self.all(
            &format!(
                "
    SELECT s.id, s.key_num, {} AS \"key\", s.title, s.state, s.project_path, s.body
    FROM story s WHERE s.body LIKE '%## Handover%' ORDER BY s.sort_hint, s.id
  ",
                key_text("s.key_num")
            ),
            &[],
        )
    }

    /// Every arrow as `(from, to)`, in table order.
    pub fn all_dependencies(&self) -> Result<Vec<(i64, i64)>> {
        Ok(self
            .all("SELECT story_id AS \"from\", depends_on AS \"to\" FROM dependency", &[])?
            .iter()
            .map(|r| (js::i(r, "from").unwrap_or(0), js::i(r, "to").unwrap_or(0)))
            .collect())
    }

    pub fn dependency_loop(&self, story_id: i64, depends_on: i64) -> Result<Option<Vec<i64>>> {
        if story_id == depends_on {
            return Ok(Some(vec![story_id]));
        }
        let mut next: HashMap<i64, Vec<i64>> = HashMap::new();
        for (a, b) in self.all_dependencies()? {
            next.entry(a).or_default().push(b);
        }
        let mut came: HashMap<i64, Option<i64>> = HashMap::from([(depends_on, None)]);
        let mut queue = VecDeque::from([depends_on]);
        while let Some(at) = queue.pop_front() {
            if at == story_id {
                let mut road = vec![];
                let mut n = Some(at);
                while let Some(x) = n {
                    road.insert(0, x);
                    n = came.get(&x).copied().flatten();
                }
                return Ok(Some(road));
            }
            for &n in next.get(&at).map(|v| v.as_slice()).unwrap_or(&[]) {
                if came.contains_key(&n) {
                    continue;
                }
                came.insert(n, Some(at));
                queue.push_back(n);
            }
        }
        Ok(None)
    }

    pub fn add_dependency(&self, story_id: i64, depends_on: i64) -> Result<bool> {
        if self.dependency_loop(story_id, depends_on)?.is_some() {
            return Ok(false);
        }
        self.run("INSERT OR IGNORE INTO dependency (story_id, depends_on) VALUES (?, ?)", &[int(story_id), int(depends_on)])?;
        Ok(true)
    }

    pub fn remove_dependency(&self, story_id: i64, depends_on: i64) -> Result<()> {
        self.run("DELETE FROM dependency WHERE story_id = ? AND depends_on = ?", &[int(story_id), int(depends_on)])?;
        Ok(())
    }

    // ── Rounds ───────────────────────────────────────────────────────────────

    pub fn list_rounds(&self, story_id: Option<i64>, epic_id: Option<i64>) -> Result<Vec<Row>> {
        let (column, id) = match story_id.filter(|s| *s != 0) {
            Some(s) => ("story_id", Some(s)),
            None => ("epic_id", epic_id),
        };
        let Some(id) = id.filter(|i| *i != 0) else { return Ok(vec![]) };
        self.all(&format!("SELECT * FROM round WHERE {column} = ? ORDER BY n"), &[int(id)])
    }

    fn put_round(&self, column: &str, owner: i64, body: &Row) -> Result<Option<Row>> {
        let n = js::opt_number(body.get("n"));
        let n = real_or_int(n);
        self.run(&format!("DELETE FROM round WHERE {column} = ? AND n = ?"), &[int(owner), n.clone()])?;
        let est = js::to_number(body.get("estimated_total").unwrap_or(&Value::from(0)));
        let est = if est.is_nan() || est == 0.0 { int(0) } else { SqlV::Real(est) };
        self.run(
            &format!("
    INSERT INTO round ({column}, n, estimated_total, question, answer, at) VALUES (?, ?, ?, ?, ?, ?)
  "),
            &[
                int(owner),
                n.clone(),
                est,
                body.get("question").map(|v| bind(v, 4)).transpose()?.unwrap_or(text("")),
                body.get("answer").map(|v| bind(v, 5)).transpose()?.unwrap_or(text("")),
                int(js::now()),
            ],
        )?;
        self.get(&format!("SELECT * FROM round WHERE {column} = ? AND n = ?"), &[int(owner), n])
    }

    pub fn add_round(&self, story_id: i64, body: &Row) -> Result<Option<Row>> {
        self.put_round("story_id", story_id, body)
    }

    pub fn add_epic_round(&self, epic_id: i64, body: &Row) -> Result<Option<Row>> {
        self.put_round("epic_id", epic_id, body)
    }

    // ── The plan and the log ─────────────────────────────────────────────────

    pub fn set_plan(&self, story_id: i64, plan: Option<&Value>) -> Result<Option<Row>> {
        self.run("UPDATE story SET plan = ?, updated_at = ? WHERE id = ?", &[text(&js::str_or_empty(plan)), int(js::now()), int(story_id)])?;
        self.get_story(story_id)
    }

    pub fn list_log(&self, story_id: i64) -> Result<Vec<Row>> {
        self.all("SELECT * FROM story_log WHERE story_id = ? ORDER BY at, id", &[int(story_id)])
    }

    pub fn add_log_entry(&self, story_id: i64, body: &Row) -> Result<Vec<Row>> {
        let at = js::opt_number(body.get("at"));
        let at = if at.is_nan() || at == 0.0 { int(js::now()) } else { SqlV::Real(at) };
        self.run(
            "INSERT INTO story_log (story_id, session_id, text, at) VALUES (?, ?, ?, ?)",
            &[
                int(story_id),
                body.get("session_id").map(|v| bind(v, 2)).transpose()?.unwrap_or(SqlV::Null),
                text(&js::str_or_empty(body.get("text"))),
                at,
            ],
        )?;
        self.list_log(story_id)
    }

    pub fn log(&self, story_id: i64, line: &str) -> Result<Vec<Row>> {
        let mut b = Row::new();
        b.insert("text".into(), line.into());
        self.add_log_entry(story_id, &b)
    }

    // ── Prefs ────────────────────────────────────────────────────────────────

    pub fn get_pref(&self, key: &str) -> Result<Option<String>> {
        Ok(self.get("SELECT \"value\" FROM pref WHERE \"key\" = ?", &[text(key)])?.and_then(|r| js::s(&r, "value").map(String::from)))
    }

    pub fn set_pref(&self, key: &str, value: &str) -> Result<()> {
        self.run(
            "
    INSERT INTO pref (\"key\", \"value\") VALUES (?, ?)
    ON CONFLICT(\"key\") DO UPDATE SET \"value\" = excluded.\"value\"
  ",
            &[text(key), text(value)],
        )?;
        Ok(())
    }

    pub fn drop_pref(&self, key: &str) -> Result<()> {
        self.run("DELETE FROM pref WHERE \"key\" = ?", &[text(key)])?;
        Ok(())
    }

    // ── Projects (spaces) ────────────────────────────────────────────────────

    /// A project as it came down from the cloud: `repos` are the cloud's uids for repositories,
    /// `modules` the portal's list, `types` those it adds to everybody's, `validate_days` how long a
    /// ticket waits for the client. A change older than the one kept is ignored.
    pub fn put_space(&self, uid: &str, data: &Value, changed_at: i64) -> Result<()> {
        let list = |k: &str| text(&data.get(k).filter(|v| v.is_array()).map(Value::to_string).unwrap_or_else(|| "[]".into()));
        let days = data.get("validate_days").and_then(Value::as_i64).filter(|d| (1..=365).contains(d));
        self.run(
            "
    INSERT INTO space (uid, name, repos, modules, types, validate_days, changed_at) VALUES (?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(uid) DO UPDATE SET name = excluded.name, repos = excluded.repos, modules = excluded.modules,
      types = excluded.types, validate_days = excluded.validate_days, changed_at = excluded.changed_at
    WHERE excluded.changed_at >= space.changed_at
  ",
            &[
                text(uid),
                text(&js::str_or_empty(data.get("name"))),
                list("repos"),
                list("modules"),
                list("types"),
                days.map(SqlV::Integer).unwrap_or(SqlV::Null),
                SqlV::Integer(changed_at),
            ],
        )?;
        Ok(())
    }

    pub fn drop_space(&self, uid: &str) -> Result<()> {
        self.run("DELETE FROM space WHERE uid = ?", &[text(uid)])?;
        Ok(())
    }

    /// The types of every project together: what a story may have where its project is not known.
    pub fn all_types(&self) -> Result<Vec<String>> {
        Ok(types_with(&self.spaces()?.iter().flat_map(extra_types).collect::<Vec<_>>()))
    }

    /// How long a ticket of this project waits for the client, in milliseconds.
    pub(crate) fn validate_after(&self, space_uid: Option<&str>) -> Result<i64> {
        let row = self.get("SELECT validate_days FROM space WHERE uid = ?", &[text(space_uid.unwrap_or(""))])?;
        Ok(row.and_then(|r| js::i(&r, "validate_days")).unwrap_or(VALIDATE_DAYS) * 86_400_000)
    }

    /// Every project, by name, with `repos`, `modules` and `types` parsed.
    pub fn spaces(&self) -> Result<Vec<Row>> {
        let mut out = self.all("SELECT uid, name, repos, modules, types, validate_days FROM space ORDER BY name COLLATE NOCASE, uid", &[])?;
        for r in &mut out {
            for k in ["repos", "modules", "types"] {
                let parsed = js::s(r, k).and_then(|t| serde_json::from_str::<Value>(t).ok()).filter(Value::is_array);
                r.insert(k.into(), parsed.unwrap_or_else(|| Value::Array(vec![])));
            }
        }
        Ok(out)
    }

    // ── Dev servers (the rows; the servers themselves are phase B) ──────────

    pub fn list_dev_servers(&self) -> Result<Vec<Row>> {
        self.all("SELECT project_path, pid, command, started_at FROM dev_server", &[])
    }
}
