//! `server/usage.js`: what the sessions consumed — tokens, the model and effort they ran on, the
//! time Claude spent working, the moments a usage limit stopped them, and, where the statusline
//! has been writing it down, how much of each account's limits went.
//!
//! Nothing here asks anybody anything. Claude Code already writes all of it into the transcripts
//! under `~/.claude/projects`, one line per reply with its `usage`; this reads those files as they
//! grow and adds it up. No model is called and no socket is opened.
//!
//! Two things the transcripts do not say, and where they come from instead: which account was
//! signed in (only `~/.claude.json` knows, and only for now — so every change seen is written
//! down), and how much of the five-hour and weekly limits is used (the statusline appends it to
//! `<k0 home>/usage/limits.jsonl`).
//!
//! The reader runs on a thread of its own ([`start`]). Unlike Node, where a step blocks the whole
//! server while it parses, a step here holds the database only to read where it was and to write
//! what it found; the files are read and parsed with the database free.

use crate::App;
use crate::api::{Res, send};
use crate::http::Req;
use crate::services::{prices, sessions, watcher};
use k0_core::Db;
use k0_core::db::bind;
use k0_core::js::{self, Row};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::hash::Hash;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

const HOUR: f64 = 3_600_000.0;
const DAY: f64 = 86_400_000.0;

/// `STEP`: how much is read per step.
const STEP: u64 = 8 << 20;
/// `MAX_LINE`: a line bigger than a step is still a line: the read grows until it has one whole.
const MAX_LINE: u64 = 256 << 20;
/// `RECENT`: how many request ids a file remembers, to count each reply once.
const RECENT: usize = 64;
/// `NEAR`: a statusline sample this close to a request says whose request it was.
const NEAR: f64 = 30.0 * 60_000.0;

/// One moment an account is known to have been the one signed in.
#[derive(Clone, Debug)]
struct Sighting {
    at: f64,
    account_uuid: String,
    session_id: String,
}

#[derive(Default)]
struct Inner {
    /// `sightings`, oldest first; `None` until loaded from the database.
    sightings: Option<Vec<Sighting>>,
    /// `bySession`.
    by_session: HashMap<String, Vec<Sighting>>,
    /// `claudeJsonMtime`.
    claude_json_mtime: f64,
    /// `signedIn`.
    signed_in: Option<String>,
    /// `backlog`: `(files, bytes)` still waiting to be read.
    backlog: (f64, f64),
}

/// What usage.js keeps at module level.
#[derive(Default)]
pub struct State {
    inner: Mutex<Inner>,
    /// `timer`: the reader is running.
    started: AtomicBool,
}

// ── The database: the usage_* functions of db.js, with the same SQL ─────────

fn exec(db: &Db, sql: &str, vals: &[Value]) {
    if let Ok(p) = vals.iter().enumerate().map(|(i, v)| bind(v, i + 1)).collect::<Result<Vec<_>, _>>() {
        let _ = db.run(sql, &p);
    }
}

fn query(db: &Db, sql: &str, vals: &[Value]) -> Vec<Row> {
    match vals.iter().enumerate().map(|(i, v)| bind(v, i + 1)).collect::<Result<Vec<_>, _>>() {
        Ok(p) => db.all(sql, &p).unwrap_or_default(),
        Err(_) => vec![],
    }
}

/// A row of `usage_file`, with `recent` parsed.
#[derive(Clone, Debug, Default)]
struct FileState {
    offset: u64,
    session_id: Option<String>,
    agent: String,
    recent: Vec<Value>,
}

/// `db.usageFiles()`.
fn usage_files(db: &Db) -> HashMap<String, FileState> {
    query(db, "SELECT path, \"offset\", size, session_id, agent, recent FROM usage_file", &[])
        .into_iter()
        .map(|r| {
            let recent = js::s(&r, "recent").and_then(|t| serde_json::from_str::<Vec<Value>>(t).ok()).unwrap_or_default();
            (
                js::s(&r, "path").unwrap_or("").to_string(),
                FileState {
                    offset: js::f(&r, "offset").max(0.0) as u64,
                    session_id: js::s(&r, "session_id").map(String::from),
                    agent: js::s(&r, "agent").unwrap_or("main").to_string(),
                    recent,
                },
            )
        })
        .collect()
}

/// `db.saveUsageFile({path, offset, size, session_id, agent, recent})`.
fn save_usage_file(db: &Db, path: &str, offset: u64, size: u64, session_id: Option<&str>, agent: &str, recent: &[Value]) {
    exec(
        db,
        r#"
    INSERT INTO usage_file (path, "offset", size, session_id, agent, recent) VALUES (?, ?, ?, ?, ?, ?)
    ON CONFLICT(path) DO UPDATE SET
      "offset" = excluded."offset", size = excluded.size, recent = excluded.recent,
      session_id = COALESCE(excluded.session_id, usage_file.session_id), agent = excluded.agent
  "#,
        &[
            path.into(),
            js::num(offset as f64),
            js::num(size as f64),
            session_id.map(Value::from).unwrap_or(Value::Null),
            agent.into(),
            js::stringify(&Value::Array(recent.to_vec())).into(),
        ],
    );
}

/// `db.seeAccount(account, at)`.
fn see_account(db: &Db, a: &Account, at: f64) {
    exec(
        db,
        r#"
    INSERT INTO usage_account (uuid, email, org_type, tier, first_seen, last_seen) VALUES (?, ?, ?, ?, ?, ?)
    ON CONFLICT(uuid) DO UPDATE SET
      email = COALESCE(excluded.email, email), org_type = COALESCE(excluded.org_type, org_type),
      tier = COALESCE(excluded.tier, tier), last_seen = MAX(last_seen, excluded.last_seen)
  "#,
        &[a.uuid.clone().into(), a.email.clone(), a.org_type.clone(), a.tier.clone(), js::num(at), js::num(at)],
    );
}

/// One row of `usage_limit`.
#[derive(Default)]
struct Limit {
    at: f64,
    account_uuid: String,
    session_id: String,
    five_pct: Value,
    five_resets: Value,
    week_pct: Value,
    week_resets: Value,
}

/// `db.addLimit(row)`.
fn add_limit(db: &Db, r: &Limit) {
    exec(
        db,
        r#"
    INSERT OR IGNORE INTO usage_limit (at, account_uuid, session_id, five_pct, five_resets, week_pct, week_resets)
    VALUES (?, ?, ?, ?, ?, ?, ?)
  "#,
        &[
            js::num(r.at),
            r.account_uuid.clone().into(),
            r.session_id.clone().into(),
            r.five_pct.clone(),
            r.five_resets.clone(),
            r.week_pct.clone(),
            r.week_resets.clone(),
        ],
    );
}

// ── Whose account ────────────────────────────────────────────────────────────

impl Inner {
    /// `loadSightings()`.
    fn load(&mut self, db: &Db) {
        let rows = query(db, "SELECT at, account_uuid, session_id FROM usage_limit ORDER BY at", &[]);
        let list: Vec<Sighting> = rows
            .iter()
            .map(|r| Sighting {
                at: js::f(r, "at"),
                account_uuid: js::str_or_empty(r.get("account_uuid")),
                session_id: js::str_or_empty(r.get("session_id")),
            })
            .collect();
        self.by_session.clear();
        for s in &list {
            if !s.session_id.is_empty() {
                self.by_session.entry(s.session_id.clone()).or_default().push(s.clone());
            }
        }
        self.sightings = Some(list);
    }

    fn ensure(&mut self, db: &Db) {
        if self.sightings.is_none() {
            self.load(db);
        }
    }

    /// `sighted(s)`: kept in time order — the statusline's file can hand over samples older than
    /// the last sighting.
    fn sighted(&mut self, s: Sighting) {
        let list = self.sightings.get_or_insert_with(Vec::new);
        let mut i = list.len();
        while i > 0 && list[i - 1].at > s.at {
            i -= 1;
        }
        list.insert(i, s.clone());
        if !s.session_id.is_empty() {
            self.by_session.entry(s.session_id.clone()).or_default().push(s);
        }
    }

    /// `accountAt(sessionId, at)` with the sightings loaded.
    fn account_at(&self, session_id: &str, at: f64) -> String {
        let mut best: Option<&Sighting> = None;
        for s in self.by_session.get(session_id).map(Vec::as_slice).unwrap_or(&[]) {
            let d = (s.at - at).abs();
            if d <= NEAR && best.is_none_or(|b| d < (b.at - at).abs()) {
                best = Some(s);
            }
        }
        if let Some(b) = best {
            return b.account_uuid.clone();
        }
        let mut last = String::new();
        for s in self.sightings.as_deref().unwrap_or(&[]) {
            if s.at > at {
                break;
            }
            last = s.account_uuid.clone();
        }
        last
    }
}

/// `accountAt(sessionId, at)`: the account a request at `at` in `session_id` was made from, or
/// `""` when nobody was watching. The session's own statusline samples come first; otherwise the
/// last account seen signed in before the request. There is deliberately no guess backwards.
pub fn account_at(app: &App, session_id: &str, at: f64) -> String {
    let mut inner = app.svc.usage.inner.lock().unwrap();
    if inner.sightings.is_none() {
        let db = app.db.lock().unwrap();
        inner.load(&db);
    }
    inner.account_at(session_id, at)
}

/// An account as `accountOf` makes it.
#[derive(Clone, Debug)]
struct Account {
    uuid: String,
    email: Value,
    org_type: Value,
    tier: Value,
}

/// `a ?? b` on two optional JSON fields.
fn either(a: Option<&Value>, b: Option<&Value>) -> Value {
    a.filter(|v| !v.is_null()).or(b.filter(|v| !v.is_null())).cloned().unwrap_or(Value::Null)
}

/// What can be bound: a string or a number as it is, anything else as its text.
fn bindable(v: Value) -> Value {
    match v {
        Value::Null | Value::String(_) | Value::Number(_) => v,
        other => Value::String(js::to_string(&other)),
    }
}

/// `accountOf(raw)`.
fn account_of(raw: Option<&Value>) -> Option<Account> {
    let raw = raw?;
    let a = raw.get("oauthAccount").filter(|v| !v.is_null()).unwrap_or(raw);
    if !js::opt_truthy(a.get("accountUuid")) && !js::opt_truthy(a.get("uuid")) {
        return None;
    }
    Some(Account {
        uuid: js::to_string(&either(a.get("accountUuid"), a.get("uuid"))),
        email: bindable(either(a.get("emailAddress"), a.get("email"))),
        org_type: bindable(either(a.get("organizationType"), a.get("org_type"))),
        tier: bindable(either(a.get("organizationRateLimitTier"), a.get("tier"))),
    })
}

fn mtime_ms(m: &std::fs::Metadata) -> f64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// `observeAccount(file, at)` with the database held.
fn observe_locked(inner: &mut Inner, db: &Db, file: &Path, at: f64) -> Option<String> {
    let st = std::fs::metadata(file).ok()?;
    let m = mtime_ms(&st);
    if m == inner.claude_json_mtime {
        return inner.signed_in.clone();
    }
    inner.claude_json_mtime = m;
    let Some(raw) = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return inner.signed_in.clone(); // half-written by Claude Code: the next look will have it whole
    };
    let Some(account) = account_of(Some(&raw)) else { return inner.signed_in.clone() };
    inner.ensure(db);
    see_account(db, &account, at);
    let last = inner.sightings.as_deref().unwrap_or(&[]).iter().rev().find(|s| s.session_id.is_empty()).cloned();
    if last.map(|l| l.account_uuid) != Some(account.uuid.clone()) {
        let row = Limit { at, account_uuid: account.uuid.clone(), ..Default::default() };
        add_limit(db, &row);
        inner.sighted(Sighting { at, account_uuid: account.uuid.clone(), session_id: String::new() });
    }
    inner.signed_in = Some(account.uuid.clone());
    inner.signed_in.clone()
}

/// `observeAccount(file, at)`: writes down the account `~/.claude.json` says is signed in, when it
/// is not the last one written.
pub fn observe_account(app: &App, file: &Path, at: f64) -> Option<String> {
    let mut inner = app.svc.usage.inner.lock().unwrap();
    let db = app.db.lock().unwrap();
    observe_locked(&mut inner, &db, file, at)
}

// ── Reading files as they grow ───────────────────────────────────────────────

/// `readWhole(file, from, size, want)`: the bytes from `from` up to the last whole line, reading
/// no more than `want` unless one line alone is longer than that. The text and where the next
/// read starts.
fn read_whole(file: &Path, from: u64, size: u64, want: u64) -> Option<(String, u64)> {
    let mut len = (size - from).min(want);
    let mut f = std::fs::File::open(file).ok()?;
    loop {
        let mut buf = Vec::with_capacity(len as usize);
        if f.seek(SeekFrom::Start(from)).is_err() {
            return Some((String::new(), from));
        }
        let n = (&mut f).take(len).read_to_end(&mut buf).unwrap_or(0) as u64;
        if let Some(cut) = buf.iter().rposition(|b| *b == b'\n') {
            return Some((String::from_utf8_lossy(&buf[..cut]).into_owned(), from + cut as u64 + 1));
        }
        // No newline yet: either Claude Code is still writing this line, or it is a long one.
        if from + n >= size || len >= MAX_LINE {
            return Some((String::new(), from));
        }
        len = (size - from).min(len * 4);
    }
}

/// A transcript and who wrote it: `Some("main")` for a session's own, `None` for an agent's.
struct Transcript {
    file: PathBuf,
    agent: Option<&'static str>,
}

/// `transcripts(root)`: every transcript, the subagents' and the workflows' included.
fn transcripts(root: &Path) -> Vec<Transcript> {
    let mut out = vec![];
    let Some(projects) = watcher::read_dir_sorted(root) else { return out };
    for (p, ty) in projects {
        if !ty.is_dir() {
            continue;
        }
        let dir = root.join(&p);
        let Some(entries) = watcher::read_dir_sorted(&dir) else { continue };
        for (e, ty) in entries {
            if ty.is_file() && e.ends_with(".jsonl") {
                out.push(Transcript { file: dir.join(&e), agent: Some("main") });
            }
            if ty.is_dir() {
                agent_files(&dir.join(&e).join("subagents"), &mut out, 0);
            }
        }
    }
    out
}

/// `agentFiles(dir, out, depth)`: a session's agents, however deep. A workflow's agents sit two
/// levels below a plain subagent, in `subagents/workflows/<run>/`.
fn agent_files(dir: &Path, out: &mut Vec<Transcript>, depth: usize) {
    let Some(entries) = watcher::read_dir_sorted(dir) else { return };
    for (e, ty) in entries {
        let file = dir.join(&e);
        if ty.is_file() && e.ends_with(".jsonl") {
            out.push(Transcript { file, agent: None });
        } else if ty.is_dir() && depth < 3 {
            agent_files(&file, out, depth + 1);
        }
    }
}

/// `agentKind(file)`: a subagent file is a workflow's when it sits in a workflow's folder or its
/// `.meta.json` says so.
fn agent_kind(file: &Path) -> &'static str {
    let f = file.to_string_lossy();
    if f.contains("/subagents/workflows/") {
        return "workflow";
    }
    let meta = PathBuf::from(format!("{}.meta.json", f.strip_suffix(".jsonl").unwrap_or(&f)));
    match std::fs::read_to_string(meta).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(m) if m.get("agentType").and_then(Value::as_str) == Some("workflow-subagent") => "workflow",
        _ => "sub",
    }
}

/// A map that remembers the order keys went in, like a JavaScript `Map`.
struct Ordered<K, V> {
    keys: HashMap<K, usize>,
    items: Vec<(K, V)>,
}

impl<K: Hash + Eq + Clone, V> Ordered<K, V> {
    fn new() -> Self {
        Ordered { keys: HashMap::new(), items: vec![] }
    }
    fn entry(&mut self, k: K, make: impl FnOnce() -> V) -> &mut V {
        let i = match self.keys.get(&k) {
            Some(i) => *i,
            None => {
                self.items.push((k.clone(), make()));
                self.keys.insert(k, self.items.len() - 1);
                self.items.len() - 1
            }
        };
        &mut self.items[i].1
    }
    fn get(&self, k: &K) -> Option<&V> {
        self.keys.get(k).map(|i| &self.items[*i].1)
    }
}

/// The key of a `usage_hour` row.
#[derive(Clone, PartialEq, Eq, Hash)]
struct HourKey {
    session_id: String,
    hour: i64,
    model: String,
    effort: String,
    speed: String,
    agent: String,
    account_uuid: String,
}

#[derive(Default)]
struct HourRow {
    requests: f64,
    input: f64,
    output: f64,
    thinking: f64,
    cache_read: f64,
    write_5m: f64,
    write_1h: f64,
    web_search: f64,
    cost: Option<f64>,
}

#[derive(Default)]
struct SessionAcc {
    cwd: Option<Value>,
    custom: Option<Value>,
    ai: Option<Value>,
    first: Option<f64>,
    last: Option<f64>,
}

struct Event {
    session_id: String,
    at: f64,
    kind: &'static str,
    ms: f64,
}

/// `gathering()`: what one scan has gathered.
struct Gathering {
    events: Vec<Event>,
    hours: Ordered<HourKey, HourRow>,
    sessions: Ordered<String, SessionAcc>,
}

/// A transcript's reading context: `ctx` of usage.js.
struct Ctx {
    session_id: Option<String>,
    agent: String,
    recent: Vec<Value>,
}

/// `x || 0` for a token count.
fn count(v: Option<&Value>) -> f64 {
    match v {
        Some(x) if js::truthy(x) => js::to_number(x),
        _ => 0.0,
    }
}

/// `Date.parse(v)` for a transcript's timestamp.
fn parse_at(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_str).and_then(js::parse_date).map(|t| t as f64)
}

/// `Math.round`.
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `take(o, ctx, acc)`: adds one parsed transcript line to what this scan has gathered.
fn take(o: &Value, ctx: &mut Ctx, acc: &mut Gathering, inner: &Inner) {
    let sid = match [o.get("sessionId"), o.get("session_id")].into_iter().flatten().find(|v| js::truthy(v)) {
        Some(v) => js::to_string(v),
        None => match &ctx.session_id {
            Some(s) if !s.is_empty() => s.clone(),
            _ => return,
        },
    };
    if ctx.session_id.is_none() {
        ctx.session_id = Some(sid.clone());
    }
    let at = parse_at(o.get("timestamp"));
    let ty = o.get("type").and_then(Value::as_str);
    {
        let session = acc.sessions.entry(sid.clone(), SessionAcc::default);
        if !session.cwd.as_ref().map(js::truthy).unwrap_or(false) {
            if let Some(c) = o.get("cwd").filter(|v| js::truthy(v)) {
                session.cwd = Some(c.clone());
            }
        }
        if ty == Some("custom-title") {
            if let Some(t) = o.get("customTitle").filter(|v| js::truthy(v)) {
                session.custom = Some(t.clone());
            }
        }
        if ty == Some("ai-title") {
            if let Some(t) = o.get("aiTitle").filter(|v| js::truthy(v)) {
                session.ai = Some(t.clone());
            }
        }
    }
    let Some(at) = at else { return };
    let widen = |acc: &mut Gathering| {
        let s = acc.sessions.entry(sid.clone(), SessionAcc::default);
        s.first = Some(s.first.unwrap_or(at).min(at));
        s.last = Some(s.last.unwrap_or(at).max(at));
    };

    if js::opt_truthy(o.get("isApiErrorMessage")) && o.get("error").and_then(Value::as_str) == Some("rate_limit") {
        acc.events.push(Event { session_id: sid, at, kind: "limit", ms: 0.0 });
        return;
    }
    if ty == Some("system") && o.get("subtype").and_then(Value::as_str) == Some("turn_duration") && ctx.agent == "main" {
        let ms = round(count(o.get("durationMs"))).max(0.0);
        acc.events.push(Event { session_id: sid.clone(), at, kind: "work", ms });
        widen(acc);
        return;
    }
    let msg = o.get("message");
    let Some(u) = msg.and_then(|m| m.get("usage")).filter(|v| js::truthy(v)) else { return };
    let Some(request_id) = o.get("requestId").filter(|v| js::truthy(v)) else { return };
    if ty != Some("assistant") {
        return;
    }
    let raw_model = msg.and_then(|m| m.get("model")).filter(|v| js::truthy(v)).map(js::to_string).unwrap_or_default();
    let model = prices::model_id(&raw_model);
    if model.is_empty() || model == "<synthetic>" {
        return;
    }
    if ctx.recent.contains(request_id) {
        return;
    }
    ctx.recent.push(request_id.clone());
    if ctx.recent.len() > RECENT {
        ctx.recent.remove(0);
    }

    let cc = u.get("cache_creation").filter(|v| js::truthy(v));
    let tokens = prices::Tokens {
        input: count(u.get("input_tokens")),
        output: count(u.get("output_tokens")),
        cache_read: count(u.get("cache_read_input_tokens")),
        write_5m: match cc {
            Some(c) => count(c.get("ephemeral_5m_input_tokens")),
            None => count(u.get("cache_creation_input_tokens")),
        },
        write_1h: cc.map(|c| count(c.get("ephemeral_1h_input_tokens"))).unwrap_or(0.0),
    };
    let speed = u.get("speed").filter(|v| js::truthy(v)).map(js::to_string).unwrap_or_else(|| "standard".into());
    let key = HourKey {
        session_id: sid.clone(),
        hour: ((at / HOUR).floor() * HOUR) as i64,
        model: model.clone(),
        effort: o.get("effort").filter(|v| js::truthy(v)).map(js::to_string).unwrap_or_default(),
        speed: speed.clone(),
        agent: ctx.agent.clone(),
        account_uuid: inner.account_at(&sid, at),
    };
    let dollars = prices::cost(&model, &tokens, &speed);
    let row = acc.hours.entry(key, || HourRow { cost: Some(0.0), ..Default::default() });
    row.requests += 1.0;
    row.input += tokens.input;
    row.output += tokens.output;
    row.thinking += count(u.get("output_tokens_details").and_then(|d| d.get("thinking_tokens")));
    row.cache_read += tokens.cache_read;
    row.write_5m += tokens.write_5m;
    row.write_1h += tokens.write_1h;
    row.web_search += count(u.get("server_tool_use").and_then(|d| d.get("web_search_requests")));
    row.cost = dollars.map(|d| row.cost.unwrap_or(0.0) + d);
    widen(acc);
}

/// `readLimits(file, known)`: the statusline's samples, read the same way the transcripts are —
/// only what is new. Returns how many bytes it read.
fn read_limits(inner: &mut Inner, db: &Db, file: &Path, known: &HashMap<String, FileState>) -> u64 {
    let Ok(size) = std::fs::metadata(file).map(|m| m.len()) else { return 0 };
    let key = file.to_string_lossy().into_owned();
    let mut offset = known.get(&key).map(|s| s.offset).unwrap_or(0);
    if size < offset {
        offset = 0; // rotated by hand: a sample is only ever added once anyway
    }
    if size == offset {
        return 0;
    }
    let Some((text, next)) = read_whole(file, offset, size, size - offset) else { return 0 };
    inner.ensure(db);
    for line in text.split('\n') {
        let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
        let account = account_of(o.get("account"));
        let at = js::opt_number(o.get("at"));
        let Some(account) = account else { continue };
        if !at.is_finite() {
            continue;
        }
        see_account(db, &account, at);
        let pick = |a: &str, b: &str| {
            bindable(o.get(a).and_then(|x| x.get(b)).filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null))
        };
        let row = Limit {
            at,
            account_uuid: account.uuid.clone(),
            session_id: o.get("session_id").filter(|v| js::truthy(v)).map(js::to_string).unwrap_or_default(),
            five_pct: pick("five_hour", "pct"),
            five_resets: pick("five_hour", "resets_at"),
            week_pct: pick("seven_day", "pct"),
            week_resets: pick("seven_day", "resets_at"),
        };
        add_limit(db, &row);
        inner.sighted(Sighting { at, account_uuid: row.account_uuid.clone(), session_id: row.session_id.clone() });
    }
    save_usage_file(db, &key, next, size, None, "limits", &[]);
    next - offset
}

/// Where a scan reads from.
pub struct ScanOpts {
    /// `~/.claude/projects`.
    pub root: PathBuf,
    /// `<k0 home>/usage/limits.jsonl`.
    pub limits: PathBuf,
    /// `~/.claude.json`.
    pub claude_json: PathBuf,
    pub budget: u64,
}

impl ScanOpts {
    /// The places usage.js reads by default.
    pub fn of(app: &App) -> ScanOpts {
        ScanOpts {
            root: watcher::projects_dir(app),
            limits: limits_file(app),
            claude_json: app.cfg.home.join(".claude.json"),
            budget: STEP,
        }
    }
}

/// `LIMITS_FILE`.
pub fn limits_file(app: &App) -> PathBuf {
    app.cfg.k0_home.join("usage").join("limits.jsonl")
}

/// What one step did: `{read, waiting, files}`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub read: u64,
    pub waiting: u64,
    pub files: usize,
}

/// `scan({root, limits, claudeJson, budget})`: one step — whatever has been added to the
/// transcripts since the last one, up to `budget` bytes. A transcript that got shorter is not
/// read again from the start: every reply in it has already been counted.
pub fn scan(app: &App, o: &ScanOpts) -> Step {
    let st = &app.svc.usage;
    // What was read before, the account, the statusline's samples: with the database.
    let (known, mut read) = {
        let mut inner = st.inner.lock().unwrap();
        let db = app.db.lock().unwrap();
        observe_locked(&mut inner, &db, &o.claude_json, js::now() as f64);
        let known = usage_files(&db);
        let read = read_limits(&mut inner, &db, &o.limits, &known);
        inner.ensure(&db);
        (known, read)
    };

    // The transcripts: with the database free. The newest first — a live session should show up
    // on the page within the minute even while last year is being caught up.
    let mut files: Vec<(Transcript, u64, f64)> = transcripts(&o.root)
        .into_iter()
        .filter_map(|t| {
            let m = std::fs::metadata(&t.file).ok()?;
            let (size, mtime) = (m.len(), mtime_ms(&m));
            Some((t, size, mtime))
        })
        .collect();
    files.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

    let mut acc = Gathering { events: vec![], hours: Ordered::new(), sessions: Ordered::new() };
    let mut touched: Vec<(String, u64, u64, Option<String>, String, Vec<Value>)> = vec![];
    let mut shrunk: Vec<(String, u64, Option<String>, String, Vec<Value>)> = vec![];
    let (mut waiting, mut waiting_files) = (0u64, 0u64);
    {
        let inner = st.inner.lock().unwrap();
        for (t, size, _) in &files {
            let path = t.file.to_string_lossy().into_owned();
            let state = known.get(&path);
            let offset = state.map(|s| s.offset).unwrap_or(0);
            if *size == offset {
                continue;
            }
            if *size < offset {
                let s = state.cloned().unwrap_or_default();
                shrunk.push((path, *size, s.session_id, s.agent, s.recent));
                continue;
            }
            if read >= o.budget {
                waiting += size - offset;
                waiting_files += 1;
                continue;
            }
            let Some((text, next)) = read_whole(&t.file, offset, *size, o.budget - read) else { continue };
            if next == offset {
                continue;
            }
            let mut ctx = Ctx {
                session_id: state.and_then(|s| s.session_id.clone()),
                agent: match state {
                    Some(s) => s.agent.clone(),
                    None => t.agent.map(String::from).unwrap_or_else(|| agent_kind(&t.file).to_string()),
                },
                recent: state.map(|s| s.recent.clone()).unwrap_or_default(),
            };
            for line in text.split('\n') {
                // Most lines are tool output and prompts. Only the ones that can matter are parsed.
                if !line.contains("\"usage\"")
                    && !line.contains("turn_duration")
                    && !line.contains("title\"")
                    && !line.contains("\"rate_limit\"")
                {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
                take(&v, &mut ctx, &mut acc, &inner);
            }
            read += next - offset;
            touched.push((path, next, *size, ctx.session_id, ctx.agent, ctx.recent));
            if next < *size {
                waiting += size - next;
                waiting_files += 1;
            }
        }
    }

    // What was found: with the database again.
    {
        let db = app.db.lock().unwrap();
        for (path, size, sid, agent, recent) in &shrunk {
            save_usage_file(&db, path, *size, *size, sid.as_deref(), agent, recent);
        }
        add_usage_hours(&db, &acc.hours);
        for e in &acc.events {
            exec(
                &db,
                "INSERT OR IGNORE INTO usage_event (session_id, at, kind, ms) VALUES (?, ?, ?, ?)",
                &[e.session_id.clone().into(), js::num(e.at), e.kind.into(), js::num(e.ms)],
            );
        }
        let mut repos = HashMap::new();
        for (sid, s) in &acc.sessions.items {
            let cwd = s.cwd.clone().filter(|v| js::truthy(v));
            let project = cwd.as_ref().and_then(|c| sessions::repo_of(&js::to_string(c), &mut repos, &app.cfg.home));
            touch_usage_session(&db, sid, project, cwd.map(bindable), s);
        }
        // Last, so a crash in the middle reads the same bytes again rather than skipping them.
        for (path, next, size, sid, agent, recent) in &touched {
            save_usage_file(&db, path, *next, *size, sid.as_deref(), agent, recent);
        }
    }
    st.inner.lock().unwrap().backlog = (waiting_files as f64, waiting as f64);
    Step { read, waiting, files: files.len() }
}

/// `db.addUsageHours(rows)`: adds to what is there — the same hour of the same session is read in
/// more than one bite.
fn add_usage_hours(db: &Db, hours: &Ordered<HourKey, HourRow>) {
    for (k, r) in &hours.items {
        exec(
            db,
            r#"
    INSERT INTO usage_hour (session_id, hour, model, effort, speed, agent, account_uuid,
      requests, input, output, thinking, cache_read, write_5m, write_1h, web_search, cost)
    VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(session_id, hour, model, effort, speed, agent, account_uuid) DO UPDATE SET
      requests = requests + excluded.requests, input = input + excluded.input,
      output = output + excluded.output, thinking = thinking + excluded.thinking,
      cache_read = cache_read + excluded.cache_read, write_5m = write_5m + excluded.write_5m,
      write_1h = write_1h + excluded.write_1h, web_search = web_search + excluded.web_search,
      cost = usage_hour.cost + excluded.cost
  "#,
            &[
                k.session_id.clone().into(),
                js::num(k.hour as f64),
                k.model.clone().into(),
                k.effort.clone().into(),
                k.speed.clone().into(),
                k.agent.clone().into(),
                k.account_uuid.clone().into(),
                js::num(r.requests),
                js::num(r.input),
                js::num(r.output),
                js::num(r.thinking),
                js::num(r.cache_read),
                js::num(r.write_5m),
                js::num(r.write_1h),
                js::num(r.web_search),
                r.cost.map(js::num).unwrap_or(Value::Null),
            ],
        );
    }
}

/// `db.touchUsageSession(...)`: the span only ever widens, and a title given by hand wins over
/// the one Claude Code made up, whichever of the two is read first.
fn touch_usage_session(db: &Db, sid: &str, project: Option<String>, cwd: Option<Value>, s: &SessionAcc) {
    let custom = s.custom.clone().map(bindable).unwrap_or(Value::Null);
    let ai = s.ai.clone().map(bindable).unwrap_or(Value::Null);
    exec(
        db,
        r#"
    INSERT INTO usage_session (session_id, project_path, cwd, title, first_at, last_at)
    VALUES (?, ?, ?, COALESCE(?, ?), ?, ?)
    ON CONFLICT(session_id) DO UPDATE SET
      project_path = COALESCE(usage_session.project_path, excluded.project_path),
      cwd = COALESCE(usage_session.cwd, excluded.cwd),
      title = COALESCE(?, usage_session.title, ?),
      first_at = MIN(COALESCE(usage_session.first_at, excluded.first_at), COALESCE(excluded.first_at, usage_session.first_at)),
      last_at = MAX(COALESCE(usage_session.last_at, excluded.last_at), COALESCE(excluded.last_at, usage_session.last_at))
  "#,
        &[
            sid.into(),
            project.map(Value::from).unwrap_or(Value::Null),
            cwd.unwrap_or(Value::Null),
            custom.clone(),
            ai.clone(),
            s.first.map(js::num).unwrap_or(Value::Null),
            s.last.map(js::num).unwrap_or(Value::Null),
            custom,
            ai,
        ],
    );
}

// ── Running by itself ────────────────────────────────────────────────────────

/// `usage.start()`: a step a second after the start, the next one soon (half a second) while
/// there is history left to read, once a minute after. A thread of its own that ends when the
/// server stops; never two of them.
pub fn start(app: &App) {
    if app.svc.usage.started.swap(true, Ordering::SeqCst) {
        return;
    }
    // Held weakly: the reader lets go when the app is gone, as an `unref`'d timer would.
    let weak = app.weak();
    std::thread::spawn(move || {
        let mut wait = Duration::from_millis(1000);
        loop {
            // Sleep without keeping the app alive, in small steps.
            let until = std::time::Instant::now() + wait;
            while std::time::Instant::now() < until {
                std::thread::sleep((until - std::time::Instant::now()).min(Duration::from_millis(100)));
                if !weak.upgrade().is_some_and(|app| running(&app)) {
                    return;
                }
            }
            let Some(app) = weak.upgrade() else { return };
            if !running(&app) {
                return;
            }
            let opts = ScanOpts::of(&app);
            let step = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scan(&app, &opts)));
            wait = match step {
                Ok(s) if s.waiting > 0 => Duration::from_millis(500),
                Ok(_) => Duration::from_secs(60),
                Err(e) => {
                    let why = e
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                        .unwrap_or_default();
                    k0_core::journal::note_in(&app.cfg.k0_home, "Reading what the sessions consumed stumbled", "");
                    eprintln!("k0 — reading what the sessions consumed stumbled: {why}");
                    Duration::from_secs(60)
                }
            };
        }
    });
}

/// `false` once the server is stopping.
fn running(app: &App) -> bool {
    !app.stopping.load(Ordering::SeqCst)
}

/// `catchingUp()`: `{files, bytes}` still waiting to be read.
pub fn catching_up(app: &App) -> Value {
    let (files, bytes) = app.svc.usage.inner.lock().unwrap().backlog;
    json!({"files": js::num(files), "bytes": js::num(bytes)})
}

// ── The page ─────────────────────────────────────────────────────────────────

/// `bucket()`.
#[derive(Default, Clone)]
struct Bucket {
    requests: f64,
    input: f64,
    output: f64,
    thinking: f64,
    cache_read: f64,
    write: f64,
    tokens: f64,
    cost: f64,
    unpriced: f64,
}

/// A `usage_hour` row read back.
struct Hour {
    session_id: String,
    hour: f64,
    model: String,
    effort: String,
    speed: String,
    agent: String,
    account_uuid: String,
    requests: f64,
    input: f64,
    output: f64,
    thinking: f64,
    cache_read: f64,
    write_5m: f64,
    write_1h: f64,
    cost: Option<f64>,
}

impl Hour {
    fn of(r: &Row) -> Hour {
        let s = |k: &str| js::str_or_empty(r.get(k));
        let n = |k: &str| js::to_number(r.get(k).unwrap_or(&Value::Null));
        Hour {
            session_id: s("session_id"),
            hour: n("hour"),
            model: s("model"),
            effort: s("effort"),
            speed: s("speed"),
            agent: s("agent"),
            account_uuid: s("account_uuid"),
            requests: n("requests"),
            input: n("input"),
            output: n("output"),
            thinking: n("thinking"),
            cache_read: n("cache_read"),
            write_5m: n("write_5m"),
            write_1h: n("write_1h"),
            cost: r.get("cost").and_then(Value::as_f64),
        }
    }
    /// `tokensOf(r)`.
    fn tokens(&self) -> f64 {
        self.input + self.output + self.cache_read + self.write_5m + self.write_1h
    }
}

impl Bucket {
    /// `add(b, r)`.
    fn add(&mut self, r: &Hour) {
        self.requests += r.requests;
        self.input += r.input;
        self.output += r.output;
        self.thinking += r.thinking;
        self.cache_read += r.cache_read;
        self.write += r.write_5m + r.write_1h;
        self.tokens += r.tokens();
        match r.cost {
            None => self.unpriced += r.tokens(),
            Some(c) => self.cost += c,
        }
    }
    fn into_map(&self, m: &mut Map<String, Value>) {
        for (k, v) in [
            ("requests", self.requests),
            ("input", self.input),
            ("output", self.output),
            ("thinking", self.thinking),
            ("cache_read", self.cache_read),
            ("write", self.write),
            ("tokens", self.tokens),
            ("cost", self.cost),
            ("unpriced", self.unpriced),
        ] {
            m.insert(k.into(), js::num(v));
        }
    }
}

/// `b.cost - a.cost || b.tokens - a.tokens`, for a stable sort.
fn by_cost(a: &Bucket, b: &Bucket) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    match b.cost.partial_cmp(&a.cost).unwrap_or(Equal) {
        Equal => b.tokens.partial_cmp(&a.tokens).unwrap_or(Equal),
        o => o,
    }
}

/// `grouped(rows, keyOf, extra)`.
fn grouped<'a>(
    rows: impl Iterator<Item = &'a Hour>,
    key_of: impl Fn(&Hour) -> String,
    extra: impl Fn(&Hour) -> Map<String, Value>,
) -> Value {
    let mut out: Ordered<String, (Map<String, Value>, Bucket)> = Ordered::new();
    for r in rows {
        let e = out.entry(key_of(r), || (extra(r), Bucket::default()));
        e.1.add(r);
    }
    let mut list: Vec<(Map<String, Value>, Bucket)> = out.items.into_iter().map(|(_, v)| v).collect();
    list.sort_by(|a, b| by_cost(&a.1, &b.1));
    Value::Array(
        list.into_iter()
            .map(|(mut m, b)| {
                b.into_map(&mut m);
                Value::Object(m)
            })
            .collect(),
    )
}

/// `nameOf(p)`: the last part of a path, or null.
fn name_of(p: Option<&Value>) -> Value {
    match p {
        Some(v) if js::truthy(v) => {
            let s = js::to_string(v);
            Value::String(Path::new(&s).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default())
        }
        _ => Value::Null,
    }
}

/// `weekShares(samples, hours)`: how much of the weekly limit each session is likely to have
/// used. Every rise in an account's weekly percentage is shared among the sessions that account
/// ran in the same hour, in proportion to what each would have cost at the API price. An
/// estimate, and the page calls it one.
fn week_shares(samples: &[&Row], hours: &[Hour]) -> HashMap<String, f64> {
    let mut rises: Ordered<(String, i64), f64> = Ordered::new();
    let mut by_account: Ordered<String, Vec<&Row>> = Ordered::new();
    for s in samples {
        by_account.entry(js::str_or_empty(s.get("account_uuid")), Vec::new).push(s);
    }
    let opt = |r: &Row, k: &str| r.get(k).and_then(Value::as_f64);
    for (account, list) in &by_account.items {
        for i in 1..list.len() {
            let (a, b) = (list[i - 1], list[i]);
            // A new window starts from nothing, so all of its percentage is new.
            let rise = if opt(b, "week_resets") != opt(a, "week_resets") {
                js::f(b, "week_pct")
            } else {
                js::f(b, "week_pct") - js::f(a, "week_pct")
            };
            if !(rise > 0.0) {
                continue;
            }
            let k = (account.clone(), ((js::f(b, "at") / HOUR).floor() * HOUR) as i64);
            *rises.entry(k, || 0.0) += rise;
        }
    }
    let mut weights: HashMap<(String, i64), Ordered<String, f64>> = HashMap::new();
    for h in hours {
        let k = (h.account_uuid.clone(), h.hour as i64);
        if rises.get(&k).is_none() {
            continue;
        }
        let w = weights.entry(k).or_insert_with(Ordered::new);
        *w.entry(h.session_id.clone(), || 0.0) += h.cost.unwrap_or(0.0);
    }
    let mut share: HashMap<String, f64> = HashMap::new();
    for (k, rise) in &rises.items {
        let Some(w) = weights.get(k) else { continue };
        let total = w.items.iter().fold(0.0, |x, (_, y)| x + y);
        if total == 0.0 || total.is_nan() {
            continue;
        }
        for (sid, v) in &w.items {
            *share.entry(sid.clone()).or_insert(0.0) += (rise * v) / total;
        }
    }
    share
}

/// `report({from, to, account})`: everything the Usage page shows for one span of time.
/// `account` narrows it to one account; `Some("")` is the requests nobody could put a name to.
pub fn report(app: &App, from: f64, to: f64, account: Option<&str>) -> Value {
    let (accounts, all_rows, session_rows, event_rows, sample_rows) = {
        let db = app.db.lock().unwrap();
        let span = [js::num(from), js::num(to)];
        (
            query(&db, "SELECT uuid, email, org_type, tier, first_seen, last_seen FROM usage_account ORDER BY first_seen", &[]),
            query(&db, "SELECT * FROM usage_hour WHERE hour >= ? AND hour < ?", &span),
            query(
                &db,
                &format!(
                    "
    SELECT us.session_id, us.project_path, us.cwd, us.title, us.first_at, us.last_at,
           st.id AS story_id, {} AS story_key, st.title AS story_title
      FROM usage_session us
      LEFT JOIN session se ON se.id = (
        SELECT id FROM session WHERE session_id = us.session_id ORDER BY started_at DESC LIMIT 1)
      LEFT JOIN story st ON st.id = se.story_id
     WHERE us.session_id IN (SELECT DISTINCT session_id FROM usage_hour WHERE hour >= ? AND hour < ?)
  ",
                    "CASE WHEN st.key_num < 0 THEN 'K~' || (-st.key_num) ELSE 'K' || st.key_num END"
                ),
                &span,
            ),
            query(&db, "SELECT session_id, at, kind, ms FROM usage_event WHERE at >= ? AND at < ?", &span),
            query(
                &db,
                "
    SELECT * FROM usage_limit WHERE week_pct IS NOT NULL AND at >= ? AND at < ?
    UNION
    SELECT * FROM (
      SELECT * FROM usage_limit WHERE week_pct IS NOT NULL AND at < ? ORDER BY at DESC LIMIT 20
    )
    ORDER BY at
  ",
                &[js::num(from), js::num(to), js::num(from)],
            ),
        )
    };
    let email_of: HashMap<String, Value> = accounts
        .iter()
        .map(|a| (js::str_or_empty(a.get("uuid")), a.get("email").cloned().unwrap_or(Value::Null)))
        .collect();
    // `emailOf.get(uuid) ?? null`.
    let email = |uuid: &str| email_of.get(uuid).cloned().unwrap_or(Value::Null);
    let all: Vec<Hour> = all_rows.iter().map(Hour::of).collect();
    let hours: Vec<&Hour> = all.iter().filter(|h| account.is_none_or(|a| h.account_uuid == a)).collect();
    let sessions_by_id: HashMap<String, &Row> =
        session_rows.iter().map(|s| (js::str_or_empty(s.get("session_id")), s)).collect();
    let ids: std::collections::HashSet<&str> = hours.iter().map(|h| h.session_id.as_str()).collect();
    let events: Vec<&Row> =
        event_rows.iter().filter(|e| ids.contains(js::str_or_empty(e.get("session_id")).as_str())).collect();
    let near: Vec<&Row> = sample_rows.iter().filter(|s| js::f(s, "at") >= from - DAY).collect();
    let shares = week_shares(&near, &all);
    let kind = |e: &Row| js::str_or_empty(e.get("kind"));

    let mut totals_b = Bucket::default();
    for h in &hours {
        totals_b.add(h);
    }
    let mut totals = Map::new();
    totals_b.into_map(&mut totals);
    totals.insert("sessions".into(), ids.len().into());
    totals.insert(
        "work_ms".into(),
        js::num(events.iter().filter(|e| kind(e) == "work").fold(0.0, |x, e| x + js::f(e, "ms"))),
    );
    totals.insert("limits".into(), events.iter().filter(|e| kind(e) == "limit").count().into());

    let mut days: Vec<(f64, Bucket, Ordered<String, f64>)> = vec![];
    let mut at = from;
    while at < to {
        days.push((at, Bucket::default(), Ordered::new()));
        at += DAY;
    }
    for h in &hours {
        let i = ((h.hour - from) / DAY).floor();
        if i < 0.0 || i as usize >= days.len() || !i.is_finite() {
            continue;
        }
        let d = &mut days[i as usize];
        d.1.add(h);
        *d.2.entry(h.model.clone(), || 0.0) += h.cost.unwrap_or(0.0);
    }
    let days: Vec<Value> = days
        .into_iter()
        .map(|(at, b, models)| {
            let mut m = Map::new();
            m.insert("at".into(), js::num(at));
            b.into_map(&mut m);
            m.insert("models".into(), floats(models));
            Value::Object(m)
        })
        .collect();

    struct Per {
        head: Map<String, Value>,
        models: Ordered<String, f64>,
        agents: Ordered<String, f64>,
        accounts: Vec<String>,
        work_ms: f64,
        limits: f64,
        week_pct: Value,
        b: Bucket,
    }
    let mut per: Ordered<String, Per> = Ordered::new();
    for h in &hours {
        let s = per.entry(h.session_id.clone(), || {
            let empty = Row::new();
            let meta = sessions_by_id.get(&h.session_id).copied().unwrap_or(&empty);
            let pick = |k: &str| meta.get(k).filter(|v| js::truthy(v)).cloned();
            let mut head = Map::new();
            head.insert("session_id".into(), h.session_id.clone().into());
            head.insert("title".into(), pick("story_title").or_else(|| pick("title")).unwrap_or(Value::Null));
            head.insert("project".into(), name_of(meta.get("project_path")));
            head.insert(
                "story".into(),
                if js::t(meta, "story_id") {
                    json!({"id": meta["story_id"], "key": js::or_null(meta, "story_key"), "title": js::or_null(meta, "story_title")})
                } else {
                    Value::Null
                },
            );
            let or_hour = |k: &str| meta.get(k).filter(|v| !v.is_null()).cloned().unwrap_or_else(|| js::num(h.hour));
            head.insert("first_at".into(), or_hour("first_at"));
            head.insert("last_at".into(), or_hour("last_at"));
            Per {
                head,
                models: Ordered::new(),
                agents: Ordered::new(),
                accounts: vec![],
                work_ms: 0.0,
                limits: 0.0,
                week_pct: shares.get(&h.session_id).map(|v| js::num(*v)).unwrap_or(Value::Null),
                b: Bucket::default(),
            }
        });
        s.b.add(h);
        let m = if h.effort.is_empty() {
            h.model.clone()
        } else {
            format!("{} · {}{}", h.model, h.effort, if h.speed == "fast" { " · fast" } else { "" })
        };
        *s.models.entry(m, || 0.0) += h.tokens();
        *s.agents.entry(h.agent.clone(), || 0.0) += h.cost.unwrap_or(0.0);
        let who = match email_of.get(&h.account_uuid).filter(|v| !v.is_null()) {
            Some(e) => js::to_string(e),
            None if !h.account_uuid.is_empty() => String::from_utf16_lossy(&h.account_uuid.encode_utf16().take(8).collect::<Vec<_>>()),
            None => "unknown".into(),
        };
        if !s.accounts.contains(&who) {
            s.accounts.push(who);
        }
    }
    for e in &events {
        let sid = js::str_or_empty(e.get("session_id"));
        let Some(i) = per.keys.get(&sid).copied() else { continue };
        let s = &mut per.items[i].1;
        match kind(e).as_str() {
            "work" => s.work_ms += js::f(e, "ms"),
            "limit" => s.limits += 1.0,
            _ => {}
        }
    }
    let mut sessions: Vec<Per> = per.items.into_iter().map(|(_, v)| v).collect();
    sessions.sort_by(|a, b| by_cost(&a.b, &b.b));
    let sessions: Vec<Value> = sessions
        .into_iter()
        .map(|s| {
            let mut m = s.head;
            m.insert("models".into(), floats(s.models));
            m.insert("agents".into(), floats(s.agents));
            m.insert("accounts".into(), json!(s.accounts));
            m.insert("work_ms".into(), js::num(s.work_ms));
            m.insert("limits".into(), js::num(s.limits));
            m.insert("week_pct".into(), s.week_pct);
            s.b.into_map(&mut m);
            Value::Object(m)
        })
        .collect();

    let mut series: Ordered<String, (Value, Vec<Value>)> = Ordered::new();
    for s in &sample_rows {
        let uuid = js::str_or_empty(s.get("account_uuid"));
        if account.is_some_and(|a| a != uuid) {
            continue;
        }
        let e = series.entry(uuid.clone(), || (email(&uuid), vec![]));
        e.1.push(json!({
            "at": js::or_null(s, "at"),
            "five": js::or_null(s, "five_pct"),
            "week": js::or_null(s, "week_pct"),
            "week_resets": js::or_null(s, "week_resets"),
        }));
    }
    let limits: Vec<Value> = series
        .items
        .into_iter()
        .map(|(a, (email, samples))| json!({"account": a, "email": email, "samples": samples}))
        .collect();

    let last_sample = std::fs::metadata(limits_file(app)).ok().map(|m| js::num(mtime_ms(&m))).unwrap_or(Value::Null);
    let project_of = |h: &Hour| sessions_by_id.get(&h.session_id).and_then(|s| s.get("project_path")).cloned();

    let mut out = Map::new();
    out.insert("from".into(), js::num(from));
    out.insert("to".into(), js::num(to));
    out.insert("account".into(), account.map(Value::from).unwrap_or(Value::Null));
    out.insert("totals".into(), Value::Object(totals));
    out.insert("days".into(), Value::Array(days));
    out.insert(
        "models".into(),
        grouped(
            hours.iter().copied(),
            |h| format!("{}|{}|{}", h.model, h.effort, h.speed),
            |h| obj(&[("model", h.model.clone().into()), ("effort", h.effort.clone().into()), ("speed", h.speed.clone().into())]),
        ),
    );
    out.insert("agents".into(), grouped(hours.iter().copied(), |h| h.agent.clone(), |h| obj(&[("agent", h.agent.clone().into())])));
    out.insert(
        "repos".into(),
        grouped(
            hours.iter().copied(),
            |h| match project_of(h) {
                Some(p) if !p.is_null() => js::to_string(&p),
                _ => String::new(),
            },
            |h| obj(&[("project", name_of(project_of(h).as_ref()))]),
        ),
    );
    out.insert(
        "accounts".into(),
        grouped(all.iter(), |h| h.account_uuid.clone(), |h| obj(&[("uuid", h.account_uuid.clone().into()), ("email", email(&h.account_uuid))])),
    );
    out.insert("known".into(), Value::Array(accounts.into_iter().map(Value::Object).collect()));
    out.insert("limits".into(), Value::Array(limits));
    out.insert("sessions".into(), Value::Array(sessions));
    out.insert("k0".into(), crate::services::weight::last(app));
    out.insert("tracking".into(), json!({"statusline": last_sample, "reading": catching_up(app)}));
    Value::Object(out)
}

fn obj(kv: &[(&str, Value)]) -> Map<String, Value> {
    kv.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

/// An ordered map of numbers as a JSON object. JavaScript puts keys that look like array
/// indices first, in numeric order; none of these (model and agent names) ever do.
fn floats(m: Ordered<String, f64>) -> Value {
    Value::Object(m.items.into_iter().map(|(k, v)| (k, js::num(v))).collect())
}

/// `GET /api/usage?from=&to=&account=`: straight out of the database — the reading happens in
/// the background. The span is the page's to choose, because only the browser knows where your
/// week begins.
pub fn api(app: &App, req: &Req) -> Res {
    let num = |k: &str| {
        let n = req.param(k).map(js::str_to_number).unwrap_or(0.0);
        if n != 0.0 && !n.is_nan() { Some(n) } else { None }
    };
    let to = num("to").unwrap_or(js::now() as f64);
    let from = num("from").unwrap_or(to - 7.0 * DAY);
    if !(from < to) || to - from > 366.0 * DAY {
        return send(400, json!({"error": "A span of up to a year, please."}));
    }
    let account = if req.has_param("account") { Some(req.param("account").unwrap_or("")) } else { None };
    send(200, report(app, from, to, account))
}
