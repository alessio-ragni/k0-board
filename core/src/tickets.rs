//! Tickets: what a client asked for, in a card of its own.
//!
//! A ticket is not a story. It has its own number (`T12`), its own states, in words a client
//! understands, and it points at a story only when there is work to do; from then on it moves with
//! that story, and only ever forwards. Everything that may be done to a ticket is here, for the API
//! and the sync alike, so the rules are the same whoever asks.
//!
//! Nobody outside this machine changes a ticket: a client, or a program with a key, only adds rows
//! (a request, a comment, "it works", "it does not", "close it", "this is what it should say"),
//! which [`Db::settle_tickets`] reads when they come down from the cloud.

use crate::db::{Db, Result, err};
use crate::js::{self, Row};
use regex::Regex;
use rusqlite::types::Value as SqlV;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// The states of a ticket, as a client reads them.
pub const STATUSES: [&str; 11] = [
    "New", "Needs info", "In evaluation", "Accepted", "Blocked", "In progress", "In release", "Online", "Answered",
    "Validated", "Closed",
];
pub const SOURCES: [&str; 4] = ["portal", "api", "claude", "import"];
pub const VOICES: [&str; 3] = ["client", "ai", "owner"];
/// Who a blocking request blocks: everybody, or only the person who wrote it.
pub const SCOPES: [&str; 2] = ["everyone", "requester"];

const TEXT_LIMIT: usize = 50_000;
const LINE_LIMIT: usize = 200;

/// How far along a status is. What moves by itself only ever goes up.
fn rank(status: &str) -> i32 {
    match status {
        "New" => 0,
        "Needs info" => 1,
        "In evaluation" => 2,
        "Accepted" => 3,
        "In progress" => 4,
        "In release" => 5,
        "Online" | "Answered" => 6,
        "Validated" | "Closed" => 7,
        _ => -1,
    }
}

/// What a ticket becomes when its story enters `state`; nothing for a story back in Backlog.
pub fn status_for(state: &str) -> Option<&'static str> {
    Some(match state {
        "Discussed" | "Planned" => "Accepted",
        "Working" | "Review" => "In progress",
        "Done" => "Online",
        "Postponed" => "Blocked",
        "Discarded" => "Closed",
        _ => return None,
    })
}

/// Where a ticket goes when something that is not a person asks for `target`, if it goes anywhere:
/// never back, never out of Validated or Closed, and once the work is out (or the question
/// answered) neither Blocked nor Closed. Out of Blocked it returns at least to where it was.
fn forward(status: &str, held: Option<&str>, target: &str) -> Option<String> {
    let blocked = status == "Blocked";
    let at = if blocked { held.unwrap_or("New") } else { status };
    if rank(at) >= rank("Validated") {
        return None;
    }
    match target {
        "Blocked" => (!blocked && rank(at) < rank("Online")).then(|| "Blocked".into()),
        "Closed" => (rank(at) < rank("Online")).then(|| "Closed".into()),
        _ if rank(target) > rank(at) => Some(target.into()),
        _ if blocked => Some(at.into()),
        _ => None,
    }
}

/// A uid that is the same on every machine for the same text, so that two machines that come to
/// the same conclusion write one row and not two.
pub fn derived_uid(text: &str) -> String {
    let h: String = Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let v = u8::from_str_radix(&h[16..17], 16).unwrap_or(0) % 4;
    format!(
        "{}-{}-5{}-{}{}-{}",
        &h[0..8],
        &h[8..12],
        &h[13..16],
        &"89ab"[v as usize..v as usize + 1],
        &h[17..20],
        &h[20..32]
    )
}

/// The most links one text gives, and the longest one can be: whoever is outside writes these texts.
const LINKS_IN_A_TEXT: usize = 50;
const LONGEST_LINK: usize = 2000;

/// The web addresses in a text, once each, in the order they were written. The punctuation of the
/// sentence around one is not part of it, nor is a bracket it did not open. `k0_links_in` in the cloud
/// (supabase/migrations) has to give the same answer: supabase/tests/links.json is tried on both.
pub fn links_in(text: &str) -> Vec<String> {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:^|[^A-Za-z0-9_])([Hh][Tt][Tt][Pp][Ss]?://[^\t-\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000<>"'`«»“”]+)"#).unwrap()
    });
    let mut out: Vec<String> = vec![];
    for m in URL.captures_iter(text).filter_map(|c| c.get(1)) {
        if m.as_str().chars().count() > LONGEST_LINK {
            continue;
        }
        let u = without_the_sentence(m.as_str());
        if !host_of(u).is_empty() && !out.iter().any(|x| x == u) {
            out.push(u.to_string());
            if out.len() == LINKS_IN_A_TEXT {
                break;
            }
        }
    }
    out
}

/// Takes the signs at the end off in one pass, counting the brackets once.
fn without_the_sentence(url: &str) -> &str {
    // How many of each are closed without having been opened.
    let mut extra = [('(', ')'), ('[', ']'), ('{', '}')]
        .map(|(open, close)| (close, url.matches(close).count() as i64 - url.matches(open).count() as i64));
    url.trim_end_matches(|c: char| match extra.iter_mut().find(|(close, _)| *close == c) {
        Some((_, n)) => {
            *n -= 1;
            *n >= 0
        }
        None => ".,;:!?*…".contains(c),
    })
}

fn opens_on_the_web(url: &str) -> bool {
    let start = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (start.starts_with("http://") || start.starts_with("https://")) && !host_of(url).is_empty()
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or("");
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    host.split(':').next().unwrap_or("").to_ascii_lowercase()
}

/// What a link is called in the list: the tool it opens, or just a page.
pub fn link_label(url: &str) -> &'static str {
    let host = host_of(url);
    let is = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    match () {
        _ if is("jam.dev") => "Jam",
        _ if is("loom.com") => "Loom",
        _ if is("figma.com") => "Figma",
        _ if is("docs.google.com") => "Google Docs",
        _ if is("drive.google.com") => "Google Drive",
        _ if is("github.com") => "GitHub",
        _ if is("youtube.com") || is("youtu.be") => "YouTube",
        _ => "Page",
    }
}

/// The first words of what the client wrote, for a ticket nobody has given a title yet.
fn title_from(original: &str) -> String {
    let line = original.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Untitled");
    if line.chars().count() <= 80 {
        return line.into();
    }
    let cut: String = line.chars().take(79).collect();
    format!("{}…", cut.rsplit_once(' ').map(|(a, _)| a).filter(|a| !a.is_empty()).unwrap_or(&cut))
}

fn int(n: i64) -> SqlV {
    SqlV::Integer(n)
}

fn text(s: &str) -> SqlV {
    SqlV::Text(s.into())
}

fn opt(s: Option<&str>) -> SqlV {
    s.filter(|s| !s.is_empty()).map(text).unwrap_or(SqlV::Null)
}

/// `T12`, the number alone, or `T~3` for one the cloud has not numbered yet.
pub fn key_number(key: &str) -> Option<i64> {
    let k = key.trim();
    let k = k.strip_prefix(['T', 't']).unwrap_or(k);
    let (sign, digits) = match k.strip_prefix('~') {
        Some(d) => (-1, d),
        None => (1, k),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i64>().ok().filter(|n| *n > 0).map(|n| sign * n)
}

fn key_of(n: i64) -> String {
    if n < 0 { format!("T~{}", -n) } else { format!("T{n}") }
}

const PROVISIONAL: &str = "~provisional-tickets";
const COUNTER: &str = "~tickets";

const TICKET_ROW: &str = "
  SELECT t.*, s.key_num AS story_num, s.title AS story_title, s.state AS story_state,
         COALESCE(s.project_path, t.project_path) AS repo
  FROM ticket t LEFT JOIN story s ON s.id = t.story_id
";

/// What a new ticket is made from.
#[derive(Default, Clone, Debug)]
pub struct NewTicket {
    pub story_id: Option<i64>,
    pub space_uid: Option<String>,
    pub project_path: Option<String>,
    pub source: String,
    pub requester: String,
    pub requester_id: Option<String>,
    pub title: String,
    pub original: String,
    pub kind: String,
    pub module: String,
    pub blocking: bool,
    pub blocking_scope: String,
    pub status: Option<String>,
    pub requested_at: Option<i64>,
    /// The number the cloud gave, when it gave one.
    pub cloud_key: Option<i64>,
    /// Numbers come from the cloud: without one now, the ticket gets `T~n` until it has.
    pub cloud_keys: bool,
}

fn long(body: &Row, k: &str, limit: usize) -> Option<String> {
    match body.get(k) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.chars().count() <= limit => None,
        Some(Value::String(_)) => Some(format!("`{k}` is too long: at most {limit} characters.")),
        Some(_) => Some(format!("`{k}` has to be text.")),
    }
}

/// Why what a request says about a ticket is refused, if it is. Type, module, story and repository
/// depend on the board, and are checked where it is known.
pub fn refusal(body: &Row) -> Option<String> {
    for (k, limit) in [("title", LINE_LIMIT), ("requester", LINE_LIMIT), ("requester_id", LINE_LIMIT), ("original", TEXT_LIMIT)] {
        if let Some(why) = long(body, k, limit) {
            return Some(why);
        }
    }
    let one_of = |k: &str, list: &[&str], what: &str| match body.get(k) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if list.contains(&s.as_str()) => None,
        Some(v) => Some(format!("{what} is one of {}, not \"{}\".", list.join(", "), js::to_string(v))),
    };
    if let Some(why) = one_of("status", &STATUSES, "A ticket's status").or_else(|| one_of("source", &SOURCES, "A ticket's source")) {
        return Some(why);
    }
    if body.get("blocking").is_some_and(|v| !v.is_boolean()) {
        return Some("`blocking` is true or false.".into());
    }
    if js::opt_truthy(body.get("blocking_scope")) {
        return one_of("blocking_scope", &SCOPES, "Who a ticket blocks");
    }
    None
}

/// Why a comment is refused, if it is. The client's own come from the cloud, never through here.
pub fn comment_refusal(body: &Row) -> Option<String> {
    if let Some(why) = long(body, "text", TEXT_LIMIT).or_else(|| long(body, "author", LINE_LIMIT)) {
        return Some(why);
    }
    if js::trim(js::s(body, "text").unwrap_or("")).is_empty() {
        return Some("A comment has to say something: send `text`.".into());
    }
    match js::s(body, "voice") {
        Some("ai" | "owner") => None,
        None if !js::opt_truthy(body.get("voice")) => None,
        _ => Some("A comment written here is by ai or owner: the client's own come from k0 Cloud.".into()),
    }
}

impl Db {
    // ── Numbers ──────────────────────────────────────────────────────────────

    fn ticket_number(&self, cloud_key: Option<i64>, cloud_keys: bool) -> Result<i64> {
        if let Some(n) = cloud_key.filter(|n| *n > 0) {
            self.set_counter(COUNTER, self.counter(COUNTER)?.max(n + 1))?;
            return Ok(n);
        }
        if cloud_keys {
            let n = self.counter(PROVISIONAL)?;
            self.set_counter(PROVISIONAL, n + 1)?;
            return Ok(-n);
        }
        let n = self.counter(COUNTER)?.max(self.highest_ticket()? + 1);
        self.set_counter(COUNTER, n + 1)?;
        Ok(n)
    }

    pub fn highest_ticket(&self) -> Result<i64> {
        Ok(self.get("SELECT MAX(key_num) AS n FROM ticket", &[])?.and_then(|r| js::i(&r, "n")).unwrap_or(0).max(0))
    }

    /// The tickets still without the cloud's number, oldest first.
    pub fn provisional_tickets(&self) -> Result<Vec<i64>> {
        Ok(self
            .all("SELECT id FROM ticket WHERE key_num <= 0 ORDER BY created_at, id", &[])?
            .iter()
            .filter_map(|r| js::i(r, "id"))
            .collect())
    }

    /// The cloud's number for a ticket that had none; a ticket that has one keeps it.
    pub fn assign_ticket_number(&self, id: i64, n: i64) -> Result<bool> {
        let (changed, _) = self.run("UPDATE ticket SET key_num = ? WHERE id = ? AND key_num <= 0", &[int(n), int(id)])?;
        if changed > 0 {
            self.set_counter(COUNTER, self.counter(COUNTER)?.max(n + 1))?;
        }
        Ok(changed > 0)
    }

    /// Numbers counted on this machine, given back: an account that already has tickets may have
    /// handed out the same ones. Those `there`, by uid, are in the account already: theirs is the
    /// number it has for them.
    pub fn unnumber_tickets(&self, there: &HashMap<String, i64>) -> Result<()> {
        for r in self.all("SELECT id, uid, key_num FROM ticket WHERE key_num > 0 ORDER BY created_at, id", &[])? {
            let n = match js::s(&r, "uid").and_then(|u| there.get(u)) {
                Some(n) if js::i(&r, "key_num") == Some(*n) => continue,
                Some(n) => *n,
                None => self.ticket_number(None, true)?,
            };
            self.run("UPDATE ticket SET key_num = ? WHERE id = ?", &[int(n), int(js::i(&r, "id").unwrap_or(0))])?;
        }
        Ok(())
    }

    // ── Reading ──────────────────────────────────────────────────────────────

    pub fn ticket_row(&self, id: i64) -> Result<Option<Row>> {
        self.get(&format!("{TICKET_ROW} WHERE t.id = ?"), &[int(id)])
    }

    pub fn ticket_by_key(&self, key: &str) -> Result<Option<Row>> {
        let Some(n) = key_number(key) else { return Ok(None) };
        self.get(&format!("{TICKET_ROW} WHERE t.key_num = ?"), &[int(n)])
    }

    /// Every ticket, or those of one repository or one project, the newest request first.
    pub fn list_tickets(&self, repo: Option<&str>, space: Option<&str>) -> Result<Vec<Value>> {
        let rows = self.all(
            &format!(
                "{TICKET_ROW} WHERE (?1 IS NULL OR COALESCE(s.project_path, t.project_path) = ?1)
                 AND (?2 IS NULL OR t.space_uid = ?2) ORDER BY t.requested_at DESC, t.id DESC"
            ),
            &[opt(repo), opt(space)],
        )?;
        rows.iter().map(|r| self.ticket_head(r)).collect()
    }

    /// The tickets a story does the work for.
    pub fn tickets_of_story(&self, story_id: i64) -> Result<Vec<Value>> {
        let rows = self.all(&format!("{TICKET_ROW} WHERE t.story_id = ? ORDER BY t.requested_at, t.id"), &[int(story_id)])?;
        rows.iter().map(|r| self.ticket_head(r)).collect()
    }

    fn ticket_parts(&self, table: &str, columns: &str, id: i64) -> Result<Vec<Row>> {
        self.all(&format!("SELECT {columns} FROM {table} WHERE ticket_id = ? ORDER BY at, id"), &[int(id)])
    }

    /// A ticket as a list shows it.
    fn ticket_head(&self, r: &Row) -> Result<Value> {
        let id = js::i(r, "id").unwrap_or(0);
        let links = self.ticket_parts("ticket_link", "url, label", id)?;
        let comments = self.ticket_parts("ticket_comment", "voice, author, text, at", id)?;
        let story = js::i(r, "story_id").map(|sid| {
            let n = js::i(r, "story_num").unwrap_or(0);
            json!({"id": sid, "key": if n < 0 { format!("K~{}", -n) } else { format!("K{n}") },
                   "title": js::or_null(r, "story_title"), "state": js::or_null(r, "story_state")})
        });
        let title = js::s(r, "title").filter(|t| !t.is_empty()).map(String::from);
        Ok(json!({
            "id": id,
            "key": key_of(js::i(r, "key_num").unwrap_or(0)),
            "title": title.unwrap_or_else(|| title_from(js::s(r, "original").unwrap_or(""))),
            "status": js::or_null(r, "status"),
            "source": js::or_null(r, "source"),
            "requester": js::or_null(r, "requester"),
            "requested_at": js::or_null(r, "requested_at"),
            "type": js::or_null(r, "type"),
            "module": js::or_null(r, "module"),
            "blocking": js::t(r, "blocking"),
            "blocking_scope": js::or_null(r, "blocking_scope"),
            "project_path": js::or_null(r, "repo"),
            "space_uid": js::or_null(r, "space_uid"),
            "story": story,
            "links": links,
            "comments": comments.len(),
            "last_comment": comments.last(),
            "updated_at": js::or_null(r, "updated_at"),
        }))
    }

    /// A ticket with everything on it.
    pub fn ticket_view(&self, id: i64) -> Result<Value> {
        let Some(r) = self.ticket_row(id)? else { return Ok(Value::Null) };
        let mut v = self.ticket_head(&r)?;
        let events = self.ticket_parts("ticket_event", "kind, status, by, who, at", id)?;
        let comments = self.ticket_parts("ticket_comment", "voice, author, text, at", id)?;
        v["times"] = times(&r, &events, &comments);
        v["original"] = js::or_null(&r, "original");
        v["comments"] = json!(comments);
        v["attachments"] = json!(self.ticket_parts("ticket_attachment", "name, mime, size, at, local_path, trouble", id)?);
        v["events"] = json!(events);
        Ok(v)
    }

    // ── Writing ──────────────────────────────────────────────────────────────

    pub fn create_ticket(&self, n: NewTicket) -> Result<i64> {
        let now = js::now();
        let at = n.requested_at.unwrap_or(now);
        let key = self.ticket_number(n.cloud_key, n.cloud_keys)?;
        let title = js::trim(&n.title).to_string();
        let by = if n.source == "portal" { "client" } else { "ai" };
        let (_, id) = self.run(
            "INSERT INTO ticket (key_num, space_uid, project_path, status, source, requester, requester_id, title, original,
                                 type, module, blocking, blocking_scope, requested_at, created_at, updated_at, settled_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                int(key),
                opt(n.space_uid.as_deref()),
                opt(n.project_path.as_deref()),
                text("New"),
                text(if n.source.is_empty() { "claude" } else { &n.source }),
                text(&n.requester),
                opt(n.requester_id.as_deref()),
                text(&if title.is_empty() { title_from(&n.original) } else { title }),
                text(&n.original),
                text(&n.kind),
                text(&n.module),
                int(n.blocking as i64),
                text(if n.blocking { &n.blocking_scope } else { "" }),
                int(at),
                int(now),
                int(now),
                int(now),
            ],
        )?;
        self.ticket_event(id, "status", "New", (by, ""), at, None)?;
        // Asked for then, but where it stands is said now: the client's week, and how long the first
        // reply took, are counted from here and not from a request that may be months old.
        if let Some(status) = n.status.as_deref() {
            self.move_ticket(id, status, (by, ""), now, None)?;
        }
        self.keep_links(id, &n.original, at)?;
        if n.story_id.is_some() {
            self.link_ticket(id, n.story_id)?;
        }
        Ok(id)
    }

    /// A change asked for on purpose, which may go any way, back included. What the client wrote is
    /// never one of them. `story_id` is `Some(None)` to take the ticket off its story.
    pub fn patch_ticket(&self, id: i64, fields: &Row, story_id: Option<Option<i64>>) -> Result<()> {
        if let Some(why) = refusal(fields) {
            return err(why);
        }
        let Some(now) = self.ticket_row(id)? else { return Ok(()) };
        for k in ["title", "type", "module", "blocking_scope"] {
            if let Some(v) = fields.get(k) {
                let v = js::trim(&js::str_or_empty(Some(v))).to_string();
                if k == "title" && v.is_empty() {
                    continue;
                }
                self.run(&format!("UPDATE ticket SET {k} = ? WHERE id = ?"), &[text(&v), int(id)])?;
            }
        }
        if let Some(b) = fields.get("blocking") {
            let yes = js::truthy(b);
            self.run("UPDATE ticket SET blocking = ? WHERE id = ?", &[int(yes as i64), int(id)])?;
            if !yes {
                self.run("UPDATE ticket SET blocking_scope = '' WHERE id = ?", &[int(id)])?;
            }
        }
        self.run("UPDATE ticket SET updated_at = ? WHERE id = ?", &[int(js::now()), int(id)])?;
        if story_id.is_some() {
            // Said on purpose: the story the cloud had for it is no longer waited for.
            self.run("DELETE FROM ticket_early WHERE kind = 'ticket' AND uid = ?", &[text(&self.ticket_uid(id)?)])?;
        }
        if let Some(s) = story_id.filter(|s| *s != js::i(&now, "story_id")) {
            self.link_ticket(id, s)?;
        }
        // After the story, whose own state may have moved it: what was asked for has the last word.
        if let Some(s) = js::s(fields, "status") {
            self.move_ticket(id, s, ("ai", ""), js::now(), None)?;
        }
        Ok(())
    }

    /// Ties a ticket to a story, or to none, and brings it to where that story already is.
    fn link_ticket(&self, id: i64, story_id: Option<i64>) -> Result<()> {
        let s = story_id.map(int).unwrap_or(SqlV::Null);
        self.run("UPDATE ticket SET story_id = ?, updated_at = ? WHERE id = ?", &[s, int(js::now()), int(id)])?;
        let state = match story_id {
            Some(sid) => self.get("SELECT state FROM story WHERE id = ?", &[int(sid)])?,
            None => None,
        };
        if let Some(state) = state.as_ref().and_then(|r| js::s(r, "state")) {
            self.ticket_follows(id, state)?;
        }
        Ok(())
    }

    pub fn comment_ticket(&self, id: i64, voice: &str, author: &str, said: &str) -> Result<()> {
        let now = js::now();
        self.run(
            "INSERT INTO ticket_comment (ticket_id, voice, author, text, at, settled_at) VALUES (?, ?, ?, ?, ?, ?)",
            &[int(id), text(voice), text(author), text(js::trim(said)), int(now), int(now)],
        )?;
        self.run("UPDATE ticket SET updated_at = ? WHERE id = ?", &[int(now), int(id)])?;
        Ok(())
    }

    fn ticket_uid(&self, id: i64) -> Result<String> {
        Ok(self.get("SELECT uid FROM ticket WHERE id = ?", &[int(id)])?.and_then(|r| js::s(&r, "uid").map(String::from)).unwrap_or_default())
    }

    /// `by` is which side did it and the name of whoever it was, empty when nobody said.
    fn ticket_event(&self, id: i64, kind: &str, status: &str, by: (&str, &str), at: i64, uid: Option<&str>) -> Result<()> {
        self.run(
            "INSERT OR IGNORE INTO ticket_event (uid, ticket_id, kind, status, by, who, at, settled_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            &[opt(uid), int(id), text(kind), text(status), text(by.0), text(by.1), int(at), int(js::now())],
        )?;
        Ok(())
    }

    /// The links in what a client wrote, added to the ticket's list. A link already there is not
    /// added twice, whichever machine found it.
    fn keep_links(&self, id: i64, said: &str, at: i64) -> Result<()> {
        for url in links_in(said) {
            self.keep_link(id, &url, at)?;
        }
        Ok(())
    }

    /// The queue for the cloud has one line for each row number, and SQLite gives a new row the number
    /// of the last one deleted. A link often goes as another comes, before either has left: so a new
    /// one never takes a number still queued, and one that comes back takes its own deletion away.
    fn keep_link(&self, id: i64, url: &str, at: i64) -> Result<()> {
        let uid = derived_uid(&format!("ticket-link:{}:{url}", self.ticket_uid(id)?));
        if self.get("SELECT 1 FROM ticket_link WHERE uid = ?", &[text(&uid)])?.is_some() {
            return Ok(());
        }
        self.run("DELETE FROM outbox WHERE tbl = 'ticket_link' AND uid = ?", &[text(&uid)])?;
        self.run(
            "INSERT INTO ticket_link (id, uid, ticket_id, url, label, at)
             SELECT 1 + MAX(COALESCE((SELECT MAX(id) FROM ticket_link), 0),
                            COALESCE((SELECT MAX(row_id) FROM outbox WHERE tbl = 'ticket_link'), 0)), ?, ?, ?, ?, ?",
            &[text(&uid), int(id), text(url), text(link_label(url)), int(at)],
        )?;
        Ok(())
    }

    /// Writes a status and its line in the history; nothing when the ticket is there already.
    /// `cause` names what made it move when another machine may see the same thing and act on it.
    fn move_ticket(&self, id: i64, status: &str, by: (&str, &str), at: i64, cause: Option<&str>) -> Result<bool> {
        let Some(t) = self.ticket_row(id)? else { return Ok(false) };
        let was = js::s(&t, "status").unwrap_or("New").to_string();
        if was == status || !STATUSES.contains(&status) {
            return Ok(false);
        }
        let held = if status == "Blocked" { text(&was) } else { SqlV::Null };
        self.run(
            "UPDATE ticket SET status = ?, held_status = ?, updated_at = ? WHERE id = ?",
            &[text(status), held, int(js::now()), int(id)],
        )?;
        let uid = match cause {
            Some(c) => Some(derived_uid(&format!("ticket-event:{}:{status}:{c}", self.ticket_uid(id)?))),
            None => None,
        };
        self.ticket_event(id, "status", status, by, at, uid.as_deref())?;
        Ok(true)
    }

    // ── What moves by itself ─────────────────────────────────────────────────

    /// The story entered `state`: its tickets go along.
    pub(crate) fn tickets_follow(&self, story_id: i64, state: &str) -> Result<()> {
        for t in self.all("SELECT id FROM ticket WHERE story_id = ?", &[int(story_id)])? {
            self.ticket_follows(js::i(&t, "id").unwrap_or(0), state)?;
        }
        Ok(())
    }

    fn ticket_follows(&self, id: i64, state: &str) -> Result<()> {
        let (Some(target), Some(t)) = (status_for(state), self.ticket_row(id)?) else { return Ok(()) };
        if let Some(to) = forward(js::s(&t, "status").unwrap_or("New"), js::s(&t, "held_status"), target) {
            self.move_ticket(id, &to, ("k0", ""), js::now(), None)?;
        }
        Ok(())
    }

    /// Tickets Online or Answered that the client has said nothing about for long enough become
    /// Validated. Answers the stories whose copy in `.k0/` now says something else.
    pub fn validate_quiet_tickets(&self, now: i64) -> Result<Vec<i64>> {
        let rows = self.all(
            "SELECT t.id, t.story_id, t.space_uid,
               MAX(COALESCE((SELECT MAX(e.at) FROM ticket_event e WHERE e.ticket_id = t.id AND e.status = t.status), t.updated_at),
                   COALESCE((SELECT MAX(c.at) FROM ticket_comment c WHERE c.ticket_id = t.id AND c.voice = 'client'), 0)) AS since
             FROM ticket t WHERE t.status IN ('Online', 'Answered')",
            &[],
        )?;
        let mut stories = vec![];
        for r in rows {
            let since = js::i(&r, "since").unwrap_or(now);
            if now - since < self.validate_after(js::s(&r, "space_uid"))? {
                continue;
            }
            if self.move_ticket(js::i(&r, "id").unwrap_or(0), "Validated", ("k0", ""), now, Some(&format!("quiet:{since}")))? {
                stories.extend(js::i(&r, "story_id"));
            }
        }
        Ok(stories)
    }

    /// Applies the rules to what came down from the cloud and nobody has looked at yet: a request
    /// gets its links and its title, a comment its links, "it works" validates the ticket, "it does
    /// not" makes it New again, for the AI to look at first, "close it" closes it and a correction
    /// is written on it. Each row is done once. `k0_ticket_now` in the cloud follows the same rules
    /// (supabase/migrations). Answers the stories whose copy in `.k0/` now says something else.
    pub fn settle_tickets(&self) -> Result<Vec<i64>> {
        let now = int(js::now());
        let mut stories = HashSet::new();
        for t in self.all("SELECT id, original, title, requested_at, key_num FROM ticket WHERE settled_at IS NULL ORDER BY id", &[])? {
            let id = js::i(&t, "id").unwrap_or(0);
            let original = js::s(&t, "original").unwrap_or("");
            let at = js::i(&t, "requested_at").filter(|n| *n > 0).unwrap_or_else(js::now);
            self.keep_links(id, original, at)?;
            if js::s(&t, "title").unwrap_or("").is_empty() {
                self.run("UPDATE ticket SET title = ? WHERE id = ?", &[text(&title_from(original)), int(id)])?;
            }
            if js::i(&t, "key_num").unwrap_or(0) == 0 {
                self.run("UPDATE ticket SET key_num = ? WHERE id = ?", &[int(self.ticket_number(None, true)?), int(id)])?;
            }
            let uid = derived_uid(&format!("ticket-event:{}:New:asked", self.ticket_uid(id)?));
            if self.get("SELECT 1 FROM ticket_event WHERE ticket_id = ? AND kind = 'status' AND status = 'New'", &[int(id)])?.is_none() {
                self.ticket_event(id, "status", "New", ("client", ""), at, Some(&uid))?;
            }
            self.run(
                "UPDATE ticket SET settled_at = ?, requested_at = ?, created_at = CASE WHEN created_at = 0 THEN ?2 ELSE created_at END WHERE id = ?",
                &[now.clone(), int(at), int(id)],
            )?;
        }
        for c in self.all("SELECT id, ticket_id, voice, text, at FROM ticket_comment WHERE settled_at IS NULL ORDER BY at, id", &[])? {
            if js::s(&c, "voice") == Some("client") {
                self.keep_links(js::i(&c, "ticket_id").unwrap_or(0), js::s(&c, "text").unwrap_or(""), js::i(&c, "at").unwrap_or(0))?;
            }
            self.run("UPDATE ticket_comment SET settled_at = ? WHERE id = ?", &[now.clone(), int(js::i(&c, "id").unwrap_or(0))])?;
        }
        for e in self.all("SELECT * FROM ticket_event WHERE settled_at IS NULL ORDER BY at, id", &[])? {
            let id = js::i(&e, "ticket_id").unwrap_or(0);
            if let Some(t) = self.ticket_row(id)? {
                let at = js::i(&e, "at").unwrap_or_else(js::now);
                let cause = js::s(&e, "uid").map(String::from);
                let by = (js::s(&e, "by").unwrap_or("client"), js::s(&e, "who").unwrap_or(""));
                let status = js::s(&t, "status").unwrap_or("New");
                let there = rank(status);
                let to = match js::s(&e, "kind") {
                    Some("validated") if there == rank("Online") => Some("Validated"),
                    Some("reopened") if there >= rank("Online") => Some("New"),
                    Some("closed") if may_close(status, js::s(&t, "held_status"), by.0) => Some("Closed"),
                    Some("closed") if there < rank("Closed") => {
                        let uid = cause.as_ref().map(|c| derived_uid(&format!("ticket-event:{}:close_refused:{c}", js::s(&t, "uid").unwrap_or(""))));
                        self.ticket_event(id, "close_refused", "", ("k0", by.1), at, uid.as_deref())?;
                        None
                    }
                    Some("edited") => {
                        self.correct_ticket(id, js::s(&e, "data").unwrap_or(""), at)?;
                        None
                    }
                    _ => None,
                };
                if let Some(to) = to {
                    if self.move_ticket(id, to, by, at, cause.as_deref())? {
                        stories.extend(js::i(&t, "story_id"));
                    }
                }
            }
            self.run("UPDATE ticket_event SET settled_at = ? WHERE id = ?", &[now.clone(), int(js::i(&e, "id").unwrap_or(0))])?;
        }
        Ok(stories.into_iter().collect())
    }

    /// Writes a correction that came from the cloud: the fields that may be corrected from there and
    /// no others. The door it came through has checked the type and the module against the project.
    fn correct_ticket(&self, id: i64, data: &str, at: i64) -> Result<()> {
        let Ok(Value::Object(said)) = serde_json::from_str::<Value>(data) else { return Ok(()) };
        let fields: Row = said
            .iter()
            .filter(|(k, _)| ["title", "type", "module", "blocking", "blocking_scope"].contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !fields.is_empty() && refusal(&fields).is_none() {
            self.patch_ticket(id, &fields, None)?;
        }
        if let Some(links) = said.get("links").and_then(Value::as_array) {
            let wanted: Vec<&str> = links.iter().filter_map(Value::as_str).filter(|u| opens_on_the_web(u)).collect();
            // One that came in a later comment was not there to be left out.
            for l in self.all("SELECT id, url FROM ticket_link WHERE ticket_id = ? AND at <= ?", &[int(id), int(at)])? {
                if !wanted.contains(&js::s(&l, "url").unwrap_or("")) {
                    self.run("DELETE FROM ticket_link WHERE id = ?", &[int(js::i(&l, "id").unwrap_or(0))])?;
                }
            }
            for url in wanted {
                self.keep_link(id, url, at)?;
            }
            self.run("UPDATE ticket SET updated_at = ? WHERE id = ?", &[int(js::now()), int(id)])?;
        }
        Ok(())
    }
}

/// Whether "close it" counts where the ticket stands. A program's does until the ticket is over; a
/// person's only until somebody has started working on it, and one Blocked halfway has been started:
/// `held` is where it was. `k0_may_close` in supabase/migrations says the same.
fn may_close(status: &str, held: Option<&str>, by: &str) -> bool {
    let at = if status == "Blocked" { held.unwrap_or("New") } else { status };
    match by {
        "api" => rank(status) < rank("Closed"),
        _ => (0..rank("In progress")).contains(&rank(at)),
    }
}

/// When the client first heard back, when the work was taken on and when it was over, each with how
/// long it took from the request; `null` for what has not happened. A ticket reopened is not over.
fn times(t: &Row, events: &[Row], comments: &[Row]) -> Value {
    let from = js::i(t, "requested_at").unwrap_or(0);
    let status_at = |want: fn(&str) -> bool| {
        events
            .iter()
            .filter(move |e| js::s(e, "kind") == Some("status") && js::s(e, "status").is_some_and(want))
            .filter_map(|e| js::i(e, "at"))
    };
    let spoken = comments.iter().filter(|c| js::s(c, "voice") != Some("client")).filter_map(|c| js::i(c, "at"));
    // What the client did themselves, such as closing it, is no answer.
    let answered = events
        .iter()
        .filter(|e| js::s(e, "kind") == Some("status") && js::s(e, "status") != Some("New") && js::s(e, "by") != Some("client"))
        .filter_map(|e| js::i(e, "at"));
    let first = spoken.chain(answered).min();
    let taken = status_at(|s| s == "In progress").min();
    let over = if rank(js::s(t, "status").unwrap_or("New")) == 7 { status_at(|s| rank(s) == 7).max() } else { None };
    let one = |at: Option<i64>| at.map(|at| json!({"at": at, "after": (at - from).max(0)}));
    json!({"first_reply": one(first), "taken_on": one(taken), "closed": one(over)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_found_without_the_sentence_around_them() {
        let said = "Guarda qui: https://jam.dev/c/abc, poi (https://example.com/a_(b)) e HTTPS://Example.com/x?y=1.\nDi nuovo https://jam.dev/c/abc! http:// no";
        assert_eq!(links_in(said), ["https://jam.dev/c/abc", "https://example.com/a_(b)", "HTTPS://Example.com/x?y=1"]);
        assert!(links_in("javascript:alert(1) ftp://x.y file:///etc/passwd").is_empty());
        assert_eq!(link_label("https://jam.dev/c/abc"), "Jam");
        assert_eq!(link_label("https://jam.dev.evil.com/c"), "Page", "a name that only begins like it");
        assert_eq!(link_label(&format!("https://jam.dev{}evil.com/c", '@')), "Page");
    }

    #[test]
    fn the_cloud_finds_the_same_links() {
        let examples: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../supabase/tests/links.json")).unwrap();
        assert!(examples.len() > 20);
        for e in examples {
            // Pieces, each a text or a text and how many times it is written.
            let piece = |p: &serde_json::Value| match p.as_str() {
                Some(s) => s.to_string(),
                None => p[0].as_str().unwrap().repeat(p[1].as_u64().unwrap() as usize),
            };
            let join = |v: &serde_json::Value| v.as_array().unwrap().iter().map(piece).collect::<String>();
            let links: Vec<String> = e["links"].as_array().unwrap().iter().map(|l| if l.is_array() { join(l) } else { piece(l) }).collect();
            assert_eq!(links_in(&join(&e["said"])), links, "{}", e["what"]);
        }
        let many: String = (0..900).map(|n| format!("https://a.test/{n} ")).collect();
        assert_eq!(links_in(&many).len(), 50);
    }

    #[test]
    fn what_moves_by_itself_only_goes_forward() {
        let f = |s: &str, h: Option<&str>, t: &str| forward(s, h, t);
        assert_eq!(f("New", None, "Accepted").as_deref(), Some("Accepted"));
        assert_eq!(f("In progress", None, "Accepted"), None);
        assert_eq!(f("Online", None, "Blocked"), None);
        assert_eq!(f("Online", None, "Closed"), None);
        assert_eq!(f("Validated", None, "In progress"), None);
        assert_eq!(f("Closed", None, "Online"), None);
        assert_eq!(f("Blocked", Some("In progress"), "Accepted").as_deref(), Some("In progress"), "back to where it was");
        assert_eq!(f("Blocked", Some("Accepted"), "In progress").as_deref(), Some("In progress"));
        assert_eq!(f("Blocked", Some("Accepted"), "Closed").as_deref(), Some("Closed"));
        assert_eq!(f("Blocked", Some("Accepted"), "Blocked"), None);
    }

    #[test]
    fn keys_and_titles() {
        assert_eq!(key_number("T12"), Some(12));
        assert_eq!(key_number(" t~3 "), Some(-3));
        assert_eq!(key_number("K12"), None);
        assert_eq!(key_number("T0"), None);
        assert_eq!(title_from("\n  La mappa non si apre\nda ieri"), "La mappa non si apre");
        assert!(title_from(&"parola ".repeat(40)).chars().count() <= 80);
        assert_eq!(title_from(""), "Untitled");
    }
}
