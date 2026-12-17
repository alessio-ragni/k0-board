//! The UAT of a story: the product tried for real, one gesture at a time, by Claude or by a person.
//!
//! It belongs to its story and is nobody's file. It is made of parts (1, 2, 3…) and each part of
//! steps (1.1, 1.2…): what to do, what has to be seen, who does it and whether it writes anything.
//! Before Claude does a step that writes, the risks have been read and accepted. Every rule is
//! here, for the API and the `.k0/` copy alike.
//!
//! It stays on this computer: these tables are not among those the cloud keeps a copy of.

use crate::db::{Db, Error, Result};
use crate::js::{self, Row};
use rusqlite::types::Value as SqlV;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// Where a step stands. `blocked` is one for a person: written so, or found so by Claude on the way.
pub const STEP_STATES: [&str; 6] = ["todo", "doing", "pass", "fail", "blocked", "skip"];
/// What a step writes on: nothing, what was made for the trial, or the real thing.
pub const TOUCHES: [&str; 3] = ["nothing", "test", "real"];

pub const SCHEMA: &str = "
  CREATE TABLE IF NOT EXISTS uat (
    id                INTEGER PRIMARY KEY,
    story_id          INTEGER NOT NULL UNIQUE REFERENCES story(id) ON DELETE CASCADE,
    title             TEXT NOT NULL DEFAULT '',
    intro             TEXT NOT NULL DEFAULT '',
    risks             TEXT NOT NULL DEFAULT '',
    risks_accepted_at INTEGER,
    restore           TEXT NOT NULL DEFAULT '',
    state             TEXT NOT NULL DEFAULT 'draft',
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
  );
  CREATE TABLE IF NOT EXISTS uat_part (
    id       INTEGER PRIMARY KEY,
    story_id INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    n        INTEGER NOT NULL,
    title    TEXT NOT NULL,
    about    TEXT NOT NULL DEFAULT '',
    restore  TEXT NOT NULL DEFAULT ''
  );
  CREATE TABLE IF NOT EXISTS uat_step (
    id       INTEGER PRIMARY KEY,
    story_id INTEGER NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    part_id  INTEGER NOT NULL REFERENCES uat_part(id) ON DELETE CASCADE,
    n        INTEGER NOT NULL,
    action   TEXT NOT NULL,
    expect   TEXT NOT NULL DEFAULT '',
    actor    TEXT NOT NULL DEFAULT '',
    touches  TEXT NOT NULL DEFAULT 'nothing',
    state    TEXT NOT NULL DEFAULT 'todo',
    by       TEXT NOT NULL DEFAULT '',
    note     TEXT NOT NULL DEFAULT '',
    shot     TEXT NOT NULL DEFAULT '',
    at       INTEGER
  );
  CREATE INDEX IF NOT EXISTS idx_uat_part ON uat_part(story_id, n);
  CREATE INDEX IF NOT EXISTS idx_uat_step ON uat_step(story_id, part_id, n);
";

/// A refusal is a sentence for whoever asked; the outer error is the database's.
pub type Asked<T> = Result<std::result::Result<T, String>>;

fn int(n: i64) -> SqlV {
    SqlV::Integer(n)
}

fn text(s: &str) -> SqlV {
    SqlV::Text(s.to_string())
}

fn said(v: Option<&Value>) -> String {
    js::trim(&js::str_or_empty(v)).to_string()
}

fn st<'a>(r: &'a Row, k: &str) -> &'a str {
    js::s(r, k).unwrap_or("")
}

fn num(r: &Row, k: &str) -> i64 {
    js::i(r, k).unwrap_or(0)
}

/// Whether a step is over with nothing left to say about it.
fn settled(step: &Row) -> bool {
    matches!(st(step, "state"), "pass" | "skip")
}

/// The state of the whole: what was written (`draft`, `ready`) until somebody starts it, then
/// `running`; with no step left to try it is `waiting` while some are for a person, or `finished`.
fn state_of(written: &str, steps: &[Row]) -> &'static str {
    let left = |s: &Row| matches!(st(s, "state"), "todo" | "doing");
    if !steps.is_empty() && !steps.iter().any(left) {
        if steps.iter().any(|s| st(s, "state") == "blocked") { "waiting" } else { "finished" }
    } else if steps.iter().any(|s| st(s, "state") != "todo") {
        "running"
    } else if written == "ready" {
        "ready"
    } else {
        "draft"
    }
}

/// The steps in a `uat` as it was sent, checked: the sentence that refuses them, if any.
fn refusal(body: &Row) -> Option<String> {
    let Some(parts) = body.get("parts").and_then(Value::as_array).filter(|p| !p.is_empty()) else {
        return Some("A UAT is sent whole, as `parts`: [{ \"title\": \"…\", \"steps\": [{ \"action\": \"…\", \"expect\": \"…\" }] }].".into());
    };
    if let Some(s) = body.get("state").filter(|v| !v.is_null()) {
        // What comes back from a GET may be sent again as it is.
        if !matches!(s.as_str(), Some("draft" | "ready" | "running" | "waiting" | "finished")) {
            return Some("A UAT is written as draft or ready.".into());
        }
    }
    let mut writes = false;
    for (i, p) in parts.iter().enumerate() {
        let here = i + 1;
        if said(p.get("title")).is_empty() {
            return Some(format!("Part {here} has no title."));
        }
        let Some(steps) = p.get("steps").and_then(Value::as_array).filter(|s| !s.is_empty()) else {
            return Some(format!("Part {here} has no steps."));
        };
        for (j, s) in steps.iter().enumerate() {
            let label = format!("{here}.{}", j + 1);
            if said(s.get("action")).is_empty() {
                return Some(format!("Step {label} does not say what to do: send `action`."));
            }
            if said(s.get("expect")).is_empty() {
                return Some(format!("Step {label} does not say what has to be seen: send `expect`."));
            }
            let touches = said(s.get("touches"));
            if !touches.is_empty() && !TOUCHES.contains(&touches.as_str()) {
                return Some(format!("Step {label} touches nothing, test or real, not \"{touches}\"."));
            }
            let state = said(s.get("state"));
            if !state.is_empty() && !STEP_STATES.contains(&state.as_str()) {
                return Some(format!("Step {label} cannot be \"{state}\"."));
            }
            writes |= matches!(touches.as_str(), "test" | "real");
        }
    }
    if writes && said(body.get("risks")).is_empty() {
        return Some("Some steps write something: say the `risks`, so that they can be accepted first.".into());
    }
    None
}

/// The number a new part or step takes: the one it asks for when that is free, or the next.
fn number(asked: Option<&Value>, used: &mut HashSet<i64>, last: &mut i64) -> i64 {
    let n = asked.and_then(Value::as_i64).filter(|n| *n > 0 && !used.contains(n)).unwrap_or(*last + 1);
    used.insert(n);
    *last = (*last).max(n);
    n
}

impl Db {
    fn uat_row(&self, story: i64) -> Result<Option<Row>> {
        self.get("SELECT * FROM uat WHERE story_id = ?", &[int(story)])
    }

    fn uat_parts(&self, story: i64) -> Result<Vec<Row>> {
        self.all("SELECT * FROM uat_part WHERE story_id = ? ORDER BY n, id", &[int(story)])
    }

    fn uat_steps(&self, story: i64) -> Result<Vec<Row>> {
        self.all(
            "SELECT s.*, p.n AS part_n FROM uat_step s JOIN uat_part p ON p.id = s.part_id
             WHERE s.story_id = ? ORDER BY p.n, p.id, s.n, s.id",
            &[int(story)],
        )
    }

    /// The whole UAT of a story, or null.
    pub fn uat(&self, story: i64) -> Result<Value> {
        let Some(u) = self.uat_row(story)? else { return Ok(Value::Null) };
        let steps = self.uat_steps(story)?;
        let parts: Vec<Value> = self
            .uat_parts(story)?
            .iter()
            .map(|p| {
                let own: Vec<&Row> = steps.iter().filter(|s| num(s, "part_id") == num(p, "id")).collect();
                json!({
                    "id": num(p, "id"), "n": num(p, "n"), "title": st(p, "title"), "about": st(p, "about"), "restore": st(p, "restore"),
                    "done": !own.is_empty() && own.iter().all(|s| settled(s)),
                    "steps": own.iter().map(|s| step_view(s)).collect::<Vec<_>>(),
                })
            })
            .collect();
        Ok(json!({
            "story_id": story,
            "title": st(&u, "title"), "intro": st(&u, "intro"), "risks": st(&u, "risks"), "restore": st(&u, "restore"),
            "risks_accepted_at": js::or_null(&u, "risks_accepted_at"),
            "counts": counts(st(&u, "state"), &steps),
            "state": state_of(st(&u, "state"), &steps),
            "parts": parts,
            "updated_at": js::or_null(&u, "updated_at"),
        }))
    }

    /// How a story's UAT is going, in a few figures; null when it has none.
    pub fn uat_summary(&self, story: i64) -> Result<Value> {
        let Some(u) = self.uat_row(story)? else { return Ok(Value::Null) };
        Ok(counts(st(&u, "state"), &self.uat_steps(story)?))
    }

    /// Writes the whole UAT. A step that was there already, found by its `id` or by its words, keeps
    /// its number and how it went; one whose words changed is to be tried again. Once the UAT has
    /// begun no number ever moves: what is added goes at the end of its part. How a step that is
    /// already there went is never taken from here: it may have been ticked since it was read.
    pub fn set_uat(&self, story: i64, body: &Row) -> Asked<Value> {
        if let Some(why) = refusal(body) {
            return Ok(Err(why));
        }
        let empty = vec![];
        let sent = body.get("parts").and_then(Value::as_array).unwrap_or(&empty);
        let before = self.uat_row(story)?;
        let (old_parts, old_steps) = (self.uat_parts(story)?, self.uat_steps(story)?);
        let begun = old_steps.iter().any(|s| st(s, "state") != "todo");
        let t = js::now();
        let risks = said(body.get("risks"));
        let written = match (body.get("state").and_then(Value::as_str), &before) {
            (Some("draft"), _) => "draft".to_string(),
            (Some(_), _) => "ready".to_string(),
            (None, Some(b)) => st(b, "state").to_string(),
            (None, None) => "draft".to_string(),
        };
        self.atomically(|| {
            let (mut kept_parts, mut kept_steps): (HashSet<i64>, HashSet<i64>) = Default::default();
            let mut part_used: HashSet<i64> = if begun { old_parts.iter().map(|p| num(p, "n")).collect() } else { HashSet::new() };
            let mut part_last = part_used.iter().copied().max().unwrap_or(0);
            let mut more_real = false;
            for p in sent {
                let title = said(p.get("title"));
                let found = old_parts.iter().filter(|o| !kept_parts.contains(&num(o, "id"))).find(|o| {
                    p.get("id").and_then(Value::as_i64) == Some(num(o, "id"))
                });
                let found = found.or_else(|| {
                    old_parts.iter().find(|o| !kept_parts.contains(&num(o, "id")) && p.get("id").is_none_or(Value::is_null) && st(o, "title") == title)
                });
                let n = match found {
                    Some(o) if begun => num(o, "n"),
                    // Written again from scratch before anybody tried it: numbered as it comes.
                    _ if before.is_some() && !begun => number(None, &mut part_used, &mut part_last),
                    _ => number(p.get("n"), &mut part_used, &mut part_last),
                };
                let (about, restore) = (said(p.get("about")), said(p.get("restore")));
                let part_id = match found {
                    Some(o) => {
                        self.run(
                            "UPDATE uat_part SET n = ?, title = ?, about = ?, restore = ? WHERE id = ?",
                            &[int(n), text(&title), text(&about), text(&restore), int(num(o, "id"))],
                        )?;
                        num(o, "id")
                    }
                    None => {
                        self.run(
                            "INSERT INTO uat_part (story_id, n, title, about, restore) VALUES (?, ?, ?, ?, ?)",
                            &[int(story), int(n), text(&title), text(&about), text(&restore)],
                        )?
                        .1
                    }
                };
                kept_parts.insert(part_id);

                let mut used: HashSet<i64> =
                    if begun { old_steps.iter().filter(|s| num(s, "part_id") == part_id).map(|s| num(s, "n")).collect() } else { HashSet::new() };
                let mut last = used.iter().copied().max().unwrap_or(0);
                for s in p.get("steps").and_then(Value::as_array).unwrap_or(&empty) {
                    let (action, expect, actor) = (said(s.get("action")), said(s.get("expect")), said(s.get("actor")));
                    let touches = Some(said(s.get("touches"))).filter(|t| !t.is_empty()).unwrap_or_else(|| "nothing".into());
                    let free = |o: &&Row| !kept_steps.contains(&num(o, "id"));
                    let same_words = |o: &Row| st(o, "action") == action && st(o, "expect") == expect;
                    let found = match s.get("id").and_then(Value::as_i64) {
                        Some(id) => old_steps.iter().filter(free).find(|o| num(o, "id") == id),
                        None => old_steps.iter().filter(free).find(|o| same_words(o)),
                    };
                    more_real |= touches == "real" && found.is_none_or(|o| st(o, "touches") != "real");
                    let n = match found {
                        Some(o) if begun && num(o, "part_id") == part_id => num(o, "n"),
                        _ if before.is_some() => number(None, &mut used, &mut last),
                        _ => number(s.get("n"), &mut used, &mut last),
                    };
                    let id = match found {
                        Some(o) => {
                            let id = num(o, "id");
                            self.run(
                                "UPDATE uat_step SET part_id = ?, n = ?, action = ?, expect = ?, actor = ?, touches = ? WHERE id = ?",
                                &[int(part_id), int(n), text(&action), text(&expect), text(&actor), text(&touches), int(id)],
                            )?;
                            if !same_words(o) {
                                self.run("UPDATE uat_step SET state = 'todo', by = '', note = '', shot = '', at = NULL WHERE id = ?", &[int(id)])?;
                            }
                            id
                        }
                        None => {
                            let state = Some(said(s.get("state"))).filter(|x| !x.is_empty() && x != "doing").unwrap_or_else(|| "todo".into());
                            let todo = state == "todo";
                            let by = if todo { String::new() } else { who(s.get("by")).into() };
                            let note = if todo { String::new() } else { said(s.get("note")) };
                            let at = if todo { SqlV::Null } else { int(s.get("at").and_then(Value::as_i64).unwrap_or(t)) };
                            self.run(
                                "INSERT INTO uat_step (story_id, part_id, n, action, expect, actor, touches, state, by, note, at)
                                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                                &[int(story), int(part_id), int(n), text(&action), text(&expect), text(&actor), text(&touches), text(&state), text(&by), text(&note), at],
                            )?
                            .1
                        }
                    };
                    kept_steps.insert(id);
                }
            }
            for s in old_steps.iter().filter(|s| !kept_steps.contains(&num(s, "id"))) {
                self.run("DELETE FROM uat_step WHERE id = ?", &[int(num(s, "id"))])?;
            }
            for p in old_parts.iter().filter(|p| !kept_parts.contains(&num(p, "id"))) {
                self.run("DELETE FROM uat_part WHERE id = ?", &[int(num(p, "id"))])?;
            }
            // Accepted is what was read: other risks, or one more step on the real thing, are not.
            let accepted = before
                .as_ref()
                .filter(|b| st(b, "risks") == risks && !more_real)
                .and_then(|b| js::i(b, "risks_accepted_at"))
                .map(int)
                .unwrap_or(SqlV::Null);
            self.run(
                "INSERT INTO uat (story_id, title, intro, risks, risks_accepted_at, restore, state, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(story_id) DO UPDATE SET title = excluded.title, intro = excluded.intro, risks = excluded.risks,
                   risks_accepted_at = excluded.risks_accepted_at, restore = excluded.restore, state = excluded.state, updated_at = excluded.updated_at",
                &[
                    int(story), text(&said(body.get("title"))), text(&said(body.get("intro"))), text(&risks), accepted,
                    text(&said(body.get("restore"))), text(&written), int(t), int(t),
                ],
            )?;
            Ok(())
        })?;
        Ok(Ok(self.uat(story)?))
    }

    /// The stories closed before `when` whose UAT still has pictures.
    pub fn uats_with_old_pictures(&self, when: i64) -> Result<Vec<i64>> {
        let rows = self.all(
            "SELECT DISTINCT s.story_id AS id FROM uat_step s JOIN story t ON t.id = s.story_id WHERE s.shot <> '' AND t.completed_at IS NOT NULL AND t.completed_at < ?",
            &[int(when)],
        )?;
        Ok(rows.iter().filter_map(|r| js::i(r, "id")).collect())
    }

    /// The pictures are gone: the steps, and how they went, stay.
    pub fn forget_uat_pictures(&self, story: i64) -> Result<()> {
        self.run("UPDATE uat_step SET shot = '' WHERE story_id = ?", &[int(story)])?;
        Ok(())
    }

    pub fn remove_uat(&self, story: i64) -> Result<()> {
        self.atomically(|| {
            for table in ["uat_step", "uat_part", "uat"] {
                self.run(&format!("DELETE FROM {table} WHERE story_id = ?"), &[int(story)])?;
            }
            Ok(())
        })
    }

    /// Written to the end and waiting for somebody (`ready`), or still being written (`draft`).
    pub fn set_uat_state(&self, story: i64, state: &str) -> Asked<Value> {
        if !matches!(state, "draft" | "ready") {
            return Ok(Err("A UAT is written as draft or ready; the rest comes from its steps.".into()));
        }
        self.run("UPDATE uat SET state = ?, updated_at = ? WHERE story_id = ?", &[text(state), int(js::now()), int(story)])?;
        Ok(Ok(self.uat(story)?))
    }

    /// The risks read and accepted at `at`, or taken back.
    pub fn accept_uat(&self, story: i64, at: Option<i64>) -> Result<Value> {
        let when = at.map(int).unwrap_or(SqlV::Null);
        self.run("UPDATE uat SET risks_accepted_at = ?, updated_at = ? WHERE story_id = ?", &[when, int(js::now()), int(story)])?;
        self.uat(story)
    }

    pub fn uat_step_story(&self, step: i64) -> Result<Option<i64>> {
        Ok(self.get("SELECT story_id FROM uat_step WHERE id = ?", &[int(step)])?.and_then(|r| js::i(&r, "story_id")))
    }

    /// How a step went: `state`, with `by`, `note` and `shot` (a picture k0 keeps). Claude does not
    /// start one that writes until the risks are accepted; a person may, they have read them.
    pub fn patch_uat_step(&self, step: i64, fields: &Row) -> Asked<Value> {
        let Some(old) = self.get("SELECT * FROM uat_step WHERE id = ?", &[int(step)])? else {
            return Ok(Err("That step is in no UAT".into()));
        };
        let story = num(&old, "story_id");
        let state = match fields.get("state") {
            None | Some(Value::Null) => st(&old, "state").to_string(),
            Some(v) => js::to_string(v),
        };
        if !STEP_STATES.contains(&state.as_str()) {
            return Ok(Err(format!("A step is {}, not \"{state}\".", STEP_STATES.join(", "))));
        }
        let by = who(fields.get("by"));
        let accepted = self.uat_row(story)?.is_some_and(|u| js::t(&u, "risks_accepted_at"));
        let does = matches!(state.as_str(), "doing" | "pass" | "fail");
        if does && by == "claude" && st(&old, "touches") != "nothing" && !accepted {
            return Ok(Err("This step writes something and nobody has accepted the risks of this UAT yet. Show them, and wait for a yes.".into()));
        }
        let todo = state == "todo";
        // What was written about another outcome does not stay beside this one.
        let stays = !todo && (state == st(&old, "state") || st(&old, "state") == "doing");
        let field = |k: &str| match fields.get(k) {
            Some(v) if !v.is_null() && !todo => said(Some(v)),
            _ if stays => st(&old, k).to_string(),
            _ => String::new(),
        };
        let t = js::now();
        self.atomically(|| {
            if state == "doing" {
                // One at a time: a run that was cut short leaves nothing behind.
                self.run("UPDATE uat_step SET state = 'todo', by = '', at = NULL WHERE story_id = ? AND state = 'doing' AND id <> ?", &[int(story), int(step)])?;
            }
            self.run(
                "UPDATE uat_step SET state = ?, by = ?, note = ?, shot = ?, at = ? WHERE id = ?",
                &[text(&state), text(if todo { "" } else { by }), text(&field("note")), text(&field("shot")), if todo { SqlV::Null } else { int(t) }, int(step)],
            )?;
            self.run("UPDATE uat SET updated_at = ? WHERE story_id = ?", &[int(t), int(story)])?;
            Ok(())
        })?;
        let now = self.uat_steps(story)?.into_iter().find(|s| num(s, "id") == step).ok_or_else(|| Error("The step went away".into()))?;
        Ok(Ok(step_view(&now)))
    }
}

fn who(v: Option<&Value>) -> &'static str {
    if v.and_then(Value::as_str) == Some("user") { "user" } else { "claude" }
}

fn step_view(s: &Row) -> Value {
    json!({
        "id": num(s, "id"), "n": num(s, "n"), "label": format!("{}.{}", num(s, "part_n"), num(s, "n")),
        "action": st(s, "action"), "expect": st(s, "expect"), "actor": st(s, "actor"), "touches": st(s, "touches"),
        "state": st(s, "state"), "by": st(s, "by"), "note": st(s, "note"), "shot": st(s, "shot"), "at": js::or_null(s, "at"),
    })
}

fn counts(written: &str, steps: &[Row]) -> Value {
    let many = |state: &str| steps.iter().filter(|s| st(s, "state") == state).count();
    // With nothing left to try, what comes next is what waits for a person.
    let next = steps.iter().find(|s| matches!(st(s, "state"), "todo" | "doing")).or_else(|| steps.iter().find(|s| st(s, "state") == "blocked"));
    json!({
        "state": state_of(written, steps), "total": steps.len(),
        "passed": many("pass"), "failed": many("fail"), "blocked": many("blocked"), "skipped": many("skip"),
        "doing": many("doing"), "todo": many("todo"),
        "pictures": steps.iter().filter(|s| !st(s, "shot").is_empty()).count(),
        "next": next.map(|s| format!("{}.{}", num(s, "part_n"), num(s, "n"))),
    })
}

// ── The copy in the story's file ─────────────────────────────────────────────

/// A text on one line of markdown, its own lines kept apart by `<br>`.
fn one_line(v: &Value) -> String {
    js::trim(v.as_str().unwrap_or("")).lines().map(str::trim).collect::<Vec<_>>().join("<br>")
}

fn lines_again(s: &str) -> String {
    js::trim(s).replace("<br>", "\n")
}

const HEAD: [(&str, &str); 5] = [("Title", "title"), ("State", "state"), ("About", "intro"), ("Risks", "risks"), ("Restore", "restore")];

/// The section `## UAT` of a story's file: everything but the pictures, which stay on the computer.
pub fn written(uat: &Value) -> String {
    if !uat.is_object() {
        return String::new();
    }
    let line = |name: &str, v: &Value| Some(one_line(v)).filter(|t| !t.is_empty()).map(|t| format!("- **{name}** {t}"));
    let mut head: Vec<String> = HEAD.iter().filter_map(|(name, key)| line(name, &uat[*key])).collect();
    if let Some(at) = uat["risks_accepted_at"].as_i64() {
        head.push(format!("- **Accepted** {}", js::iso(at)));
    }
    let mut blocks = vec![head.join("\n")];
    for p in uat["parts"].as_array().into_iter().flatten() {
        let mut lines = vec![format!("### {}. {}", p["n"], one_line(&p["title"])), String::new()];
        let notes: Vec<String> = [("About", "about"), ("Restore", "restore")].iter().filter_map(|(name, key)| line(name, &p[*key])).collect();
        if !notes.is_empty() {
            lines.extend(notes);
            lines.push(String::new());
        }
        for s in p["steps"].as_array().into_iter().flatten() {
            let mark = match s["state"].as_str() {
                Some("pass") => "x",
                Some("fail") => "!",
                Some("blocked") => "?",
                Some("skip") => "-",
                _ => " ",
            };
            lines.push(format!("- [{mark}] {} {}", s["label"].as_str().unwrap_or(""), one_line(&s["action"])));
            for (name, key) in [("expect", "expect"), ("as", "actor"), ("touches", "touches"), ("by", "by"), ("note", "note")] {
                let t = one_line(&s[key]);
                if !t.is_empty() && t != "nothing" && (mark != " " || !matches!(key, "by" | "note")) {
                    lines.push(format!("  - {name}: {t}"));
                }
            }
        }
        blocks.push(lines.join("\n"));
    }
    blocks.join("\n\n")
}

/// That section read back: what [`Db::set_uat`] takes, and when the risks were accepted.
pub fn read_back(lines: &[String]) -> Option<(Row, Option<i64>)> {
    let mut top: HashMap<&str, String> = HashMap::new();
    let mut accepted = None;
    let mut parts: Vec<Value> = vec![];
    for line in lines {
        if let Some((n, title)) = line.strip_prefix("### ").and_then(|h| h.split_once(". ")) {
            parts.push(json!({"n": n.trim().parse::<i64>().ok(), "title": lines_again(title), "steps": []}));
        } else if let Some((name, rest)) = line.strip_prefix("- **").and_then(|l| l.split_once("**")) {
            match parts.last_mut() {
                Some(p) if matches!(name, "About" | "Restore") => p[name.to_lowercase()] = lines_again(rest).into(),
                Some(_) => {}
                None if name == "Accepted" => accepted = js::parse_date(js::trim(rest)),
                None => {
                    if let Some((_, key)) = HEAD.iter().find(|(n, _)| *n == name) {
                        top.insert(key, lines_again(rest));
                    }
                }
            }
        } else if let Some((mark, rest)) = line.strip_prefix("- [").and_then(|l| l.split_once("] ")) {
            let Some(p) = parts.last_mut() else { continue };
            let state = match mark {
                "x" | "X" => "pass",
                "!" => "fail",
                "?" => "blocked",
                "-" => "skip",
                _ => "todo",
            };
            // "1.2 what to do"; a step added by hand may have no number.
            let label = rest.split_once(' ').and_then(|(l, t)| {
                let (a, b) = l.split_once('.')?;
                a.parse::<i64>().ok()?;
                Some((b.parse::<i64>().ok()?, t))
            });
            let (n, action) = label.map(|(n, t)| (Some(n), t)).unwrap_or((None, rest));
            if let Some(steps) = p["steps"].as_array_mut() {
                steps.push(json!({"n": n, "action": lines_again(action), "state": state}));
            }
        } else if let Some((name, rest)) = line.strip_prefix("  - ").and_then(|l| l.split_once(": ")) {
            let key = match name {
                "as" => "actor",
                "expect" | "touches" | "by" | "note" => name,
                _ => continue,
            };
            if let Some(s) = parts.last_mut().and_then(|p| p["steps"].as_array_mut()).and_then(|s| s.last_mut()) {
                s[key] = lines_again(rest).into();
            }
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut body = Row::new();
    for (k, v) in top {
        body.insert(k.into(), v.into());
    }
    body.insert("parts".into(), Value::Array(parts));
    Some((body, accepted))
}
