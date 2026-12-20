//! Everything about the board that needs no window: which column a story stands in and in what
//! order, which columns fold into `Old`, what the knife would close, the arrows and the curve
//! between two notes, the finder's ranking, and the words on the buttons. Ported from k0's
//! `web/board.js`, `recency.js`, `knife.js`, `arrows.js`, `finder.js`, `fuzzy.js`, `units.js`
//! and `title.js`, rule for rule.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use crate::model::{Epic, Git, Server, Story};

/// The attention order inside a column: whoever is waiting for you first, backlog at the bottom.
pub const ORDER: [&str; 8] = ["ASK", "PLANNED", "IDLE", "WORKING", "PLANNING", "BACKLOG", "COMPLETED", "OUT"];

pub fn label(status: &str) -> &'static str {
    match status {
        "ASK" => "Needs answer",
        "PLANNED" => "Needs approval",
        "IDLE" => "Your turn",
        "WORKING" => "Working",
        "PLANNING" => "Planning",
        "BACKLOG" => "Backlog",
        "COMPLETED" => "Done",
        "OUT" => "Out",
        "STOPPED" => "Stopped",
        "POSTPONED" => "Postponed",
        "DISCARDED" => "Discarded",
        _ => "Backlog",
    }
}

/// The status of a story the board does not have, from where it stands in the backlog.
pub fn status_of_state(state: &str) -> &'static str {
    match state {
        "Done" => "COMPLETED",
        "Postponed" => "POSTPONED",
        "Discarded" => "DISCARDED",
        "Working" | "Review" => "IDLE",
        _ => "BACKLOG",
    }
}

/// Postponed or discarded: the colour says which, and no word is written beside it.
pub fn put_away(status: &str) -> bool {
    matches!(status, "POSTPONED" | "DISCARDED")
}

/// Somebody mid-thought.
pub fn busy(status: &str) -> bool {
    matches!(status, "WORKING" | "PLANNING")
}

fn rank_of(status: &str) -> usize {
    ORDER.iter().position(|s| *s == status).unwrap_or(ORDER.len())
}

/// How long a story has been where it is: from its last change of status, or from its birth.
pub fn freshness(s: &Story) -> i64 {
    s.status_since.unwrap_or(s.created_at)
}

/// Most urgent status first, and among equals whichever entered it last.
pub fn by_attention(a: &Story, b: &Story) -> std::cmp::Ordering {
    let rank = |s: &Story| if s.stopped { 0 } else { rank_of(&s.status) };
    rank(a).cmp(&rank(b)).then(freshness(b).cmp(&freshness(a)))
}

/// Coarse-grained time: to the second it was only noise.
pub fn since(ts: Option<i64>, now: i64) -> String {
    let Some(ts) = ts.filter(|t| *t != 0) else { return String::new() };
    let m = (now - ts).div_euclid(60_000);
    if m < 1 {
        return "now".into();
    }
    if m < 60 {
        return format!("{m} min");
    }
    let h = m / 60;
    if h < 24 {
        return format!("{h} h");
    }
    let d = h / 24;
    if d == 1 { "yesterday".into() } else { format!("{d} days") }
}

const MB: f64 = 1_048_576.0;
const GB: f64 = 1_073_741_824.0;

/// What a session weighs, rounded in steps: tens of MB below a gigabyte, tenths of a GB above.
pub fn weight(bytes: f64) -> String {
    let mb = bytes / MB;
    if mb >= 1000.0 {
        return format!("{:.1} GB", (mb / 100.0).round() / 10.0);
    }
    let step = (mb / 10.0).round() * 10.0;
    if step == 0.0 { format!("{} MB", mb.round() as i64) } else { format!("{} MB", step as i64) }
}

pub fn gb(bytes: f64) -> String {
    format!("{:.1} GB", bytes / GB)
}

/// A title is a handful of words: at most this many.
pub const TITLE_WORDS: usize = 6;

/// The title rule: every word takes a capital and keeps the rest as written; spaces become dashes.
pub fn title_case(raw: &str) -> String {
    let plain: String = raw
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'À' | 'Á' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'A',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'È' | 'É' | 'Ê' | 'Ë' => 'E',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
            'Ò' | 'Ó' | 'Ô' | 'Ö' | 'Õ' => 'O',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
            'ñ' => 'n',
            'Ñ' => 'N',
            'ç' => 'c',
            'Ç' => 'C',
            c => c,
        })
        .collect();
    let mut dashed = String::new();
    let mut gap = false;
    for c in plain.chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !dashed.is_empty() {
                dashed.push('-');
            }
            gap = false;
            dashed.push(c);
        } else {
            gap = true;
        }
    }
    // A trailing dash stays: it is what lets you type the word after a space.
    if gap && !dashed.is_empty() {
        dashed.push('-');
    }
    let out: String = dashed
        .split('-')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join("-");
    // The word being typed is always finished; it is the next one that does not start.
    let words: Vec<&str> = out.split('-').collect();
    let full = words.iter().filter(|w| !w.is_empty()).count();
    if full >= TITLE_WORDS && out.ends_with('-') || full > TITLE_WORDS {
        return words.into_iter().filter(|w| !w.is_empty()).take(TITLE_WORDS).collect::<Vec<_>>().join("-");
    }
    out
}

/// The notes, as a list: a dash in front of every line, blank lines gone.
pub fn bulleted(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let rest = l.trim_start_matches(['-', '*', '•']);
            if rest.len() != l.len() { format!("- {}", rest.trim_start()) } else { format!("- {l}") }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What a name's `status` says when it is an epic's: its dot has the epic's own colour.
pub const EPIC: &str = "EPIC";

/// An epic's hue, worked out from its key by the golden angle: nothing stores a colour.
pub fn epic_hue(key: &str) -> f32 {
    let digits: String = key.chars().filter(char::is_ascii_digit).collect();
    let n: f64 = digits.parse().unwrap_or(0.0);
    ((n * 137.508) % 360.0).round() as f32
}

/// Whether there is still something to do in an epic.
pub fn epic_open(e: &Epic) -> bool {
    let (done, total) = e.done_total();
    e.state != "Done" && !(total > 0 && done >= total)
}

pub fn plural(n: i64, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

// ── Which repositories are still warm ─────────────────────────────────────

pub const DAY: i64 = 24 * 60 * 60 * 1000;

fn demanding(status: &str) -> bool {
    matches!(status, "ASK" | "PLANNED" | "WORKING" | "PLANNING")
}

/// The repositories with something going on in them right now.
pub fn busy_repos(stories: &[Story]) -> HashSet<String> {
    stories.iter().filter(|s| demanding(&s.status) && s.alive()).map(|s| s.project_path.clone()).collect()
}

pub struct Split {
    pub open: Vec<String>,
    pub old: Vec<String>,
    pub alive: HashSet<String>,
}

/// Which columns stay open and which fold into `Old`: held this visit, put away by hand, busy, or
/// touched in the day before the freshest thing on the board.
pub fn split(paths: &[String], stories: &[Story], folded: &HashSet<String>, held: &HashSet<String>) -> Split {
    let mut touched: HashMap<&str, i64> = HashMap::new();
    for s in stories {
        let t = touched.entry(&s.project_path).or_default();
        *t = (*t).max(s.updated_at);
    }
    let newest = touched.values().copied().max().unwrap_or(0);
    let line = if newest > 0 { newest - DAY } else { 0 };
    let alive = busy_repos(stories);
    let (mut open, mut old) = (Vec::new(), Vec::new());
    for p in paths {
        let stays = held.contains(p)
            || (!folded.contains(p) && (alive.contains(p) || touched.get(p.as_str()).copied().unwrap_or(0) >= line));
        if stays { open.push(p.clone()) } else { old.push(p.clone()) }
    }
    Split { open, old, alive }
}

/// The terminals of `project` the knife would close: the yellow ones, or with ⌘ every one not working.
pub fn closable<'a>(stories: &'a [Story], project: &str, all: bool) -> Vec<&'a Story> {
    stories
        .iter()
        .filter(|s| {
            s.project_path == project
                && s.alive()
                && !s.keep_alive
                && !busy(&s.status)
                && (all || s.status == "IDLE")
        })
        .collect()
}

// ── Arrows ───────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub from: i64,
    pub to: i64,
    pub faded: bool,
}

/// Every arrow on the board, read off the `deps` each story carries.
pub fn edges_from(stories: &[Story]) -> Vec<Edge> {
    let done: HashMap<i64, bool> = stories.iter().map(|s| (s.id, s.done() || s.state == "Done")).collect();
    stories
        .iter()
        .flat_map(|s| {
            let done = &done;
            s.deps.iter().map(move |d| Edge {
                from: s.id,
                to: d.id,
                faded: done.get(&s.id).copied().unwrap_or(false) || d.state == "Done",
            })
        })
        .collect()
}

fn reach(id: i64, edges: &[Edge], back: bool) -> Vec<i64> {
    let mut next: HashMap<i64, Vec<i64>> = HashMap::new();
    for e in edges {
        next.entry(e.from).or_default().push(e.to);
        if back {
            next.entry(e.to).or_default().push(e.from);
        }
    }
    let mut seen = vec![id];
    let mut queue = VecDeque::from([id]);
    while let Some(n) = queue.pop_front() {
        for m in next.get(&n).into_iter().flatten() {
            if !seen.contains(m) {
                seen.push(*m);
                queue.push_back(*m);
            }
        }
    }
    seen.remove(0);
    seen
}

/// What a story waits on, and what those wait on.
pub fn downstream(id: i64, edges: &[Edge]) -> Vec<i64> {
    reach(id, edges, false)
}

/// Everything a story is joined to, whichever way the arrows point — itself included.
pub fn chain(id: i64, edges: &[Edge]) -> HashSet<i64> {
    let mut all: HashSet<i64> = reach(id, edges, true).into_iter().collect();
    all.insert(id);
    all
}

/// The arrows leaving a story and the arrows arriving at it, as the ids on the other end.
pub fn ties(id: i64, edges: &[Edge]) -> (Vec<i64>, Vec<i64>) {
    (
        edges.iter().filter(|e| e.from == id).map(|e| e.to).collect(),
        edges.iter().filter(|e| e.to == id).map(|e| e.from).collect(),
    )
}

/// Whether an arrow from `from` to `to` would leave stories waiting on each other for ever.
pub fn hits_loop(from: i64, to: i64, edges: &[Edge]) -> bool {
    from == to || downstream(to, edges).contains(&from)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Drop {
    Link(i64),
    New(String),
}

/// What letting go of an arrow means: a note is an arrow to it, a repository a new story there.
pub fn drop_of(note: Option<i64>, repo: Option<&str>, from: i64) -> Option<Drop> {
    if let Some(n) = note {
        return (n != from).then_some(Drop::Link(n));
    }
    repo.map(|r| Drop::New(r.to_string()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The curve from one note to another: start, two controls, end. Side to side between columns;
/// out by the right and back in by the right inside one column. `b` with no size is a point.
pub fn route(a: Rect, b: Rect) -> [(f32, f32); 4] {
    let (ax, bx) = (a.x + a.w / 2.0, b.x + b.w / 2.0);
    let (sy, ey) = (a.y + a.h / 2.0, b.y + b.h / 2.0);
    let apart = (bx - ax).abs() > (a.w + b.w) / 2.0;
    if !apart {
        let (sx, ex) = (a.x + a.w, b.x + b.w);
        let bow = 36.0 + ((ey - sy).abs() / 4.0).min(90.0);
        let out = sx.max(ex) + bow;
        return [(sx, sy), (out, sy), (out, ey), (ex, ey)];
    }
    let right = bx > ax;
    let sx = if right { a.x + a.w } else { a.x };
    let ex = if right { b.x } else { b.x + b.w };
    let k = ((ex - sx).abs() / 2.0).max(30.0) * if right { 1.0 } else { -1.0 };
    [(sx, sy), (sx + k, sy), (ex - k, ey), (ex, ey)]
}

/// A point on the curve, `t` from 0 to 1.
pub fn bezier(c: &[(f32, f32); 4], t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let (a, b, cc, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        a * c[0].0 + b * c[1].0 + cc * c[2].0 + d * c[3].0,
        a * c[0].1 + b * c[1].1 + cc * c[2].1 + d * c[3].1,
    )
}

/// How far a point is from the curve, the wide invisible twin of the web board's arrow.
pub fn distance(c: &[(f32, f32); 4], p: (f32, f32)) -> f32 {
    let mut best = f32::MAX;
    let mut last = bezier(c, 0.0);
    for i in 1..=48 {
        let next = bezier(c, i as f32 / 48.0);
        best = best.min(segment(last, next, p));
        last = next;
    }
    best
}

fn segment(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0) };
    let (x, y) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - x).powi(2) + (p.1 - y).powi(2)).sqrt()
}

// ── Git, the dev server, the weight ───────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GitKind {
    None,
    Dirty,
    Push,
    Ok,
}

/// Which of the three marks, and the number beside it.
pub fn git_kind(g: Option<&Git>) -> (GitKind, Option<i64>) {
    match g {
        None => (GitKind::None, None),
        Some(g) if g.dirty > 0 => (GitKind::Dirty, Some(g.dirty)),
        Some(g) if g.unpushed > 0 => (GitKind::Push, Some(g.unpushed)),
        Some(_) => (GitKind::Ok, None),
    }
}

pub fn git_detail(g: Option<&Git>) -> String {
    let open = "click to see the files";
    let Some(g) = g else { return open.into() };
    let mut bits = vec![if !g.r#where.is_empty() {
        format!("worktree {}", g.r#where)
    } else if !g.branch.is_empty() {
        g.branch.clone()
    } else {
        "detached HEAD".into()
    }];
    bits.push(if g.dirty > 0 { format!("{} not committed", plural(g.dirty, "file")) } else { "nothing to commit".into() });
    if !g.remote {
        bits.push("no remote".into());
    } else if g.unpushed > 0 {
        let mine = if g.own {
            ", all from this session".to_string()
        } else if g.mine.unwrap_or(0) > 0 {
            format!(", {} from this session", g.mine.unwrap_or(0))
        } else {
            String::new()
        };
        bits.push(format!("{} not pushed{mine}", plural(g.unpushed, "commit")));
    } else {
        bits.push("everything pushed".into());
    }
    format!("{} · {open}", bits.join(" · "))
}

pub fn server_detail(s: &Server, state: &str) -> String {
    let mut bits = Vec::new();
    let port = s.port.map(|p| p.to_string()).unwrap_or_default();
    match state {
        "up" if s.adopted => bits.push(format!("up on port {port}, started outside k0")),
        "up" => bits.push(format!("up on port {port}")),
        "starting" => bits.push("starting…".into()),
        "failed" if !s.error.is_empty() => bits.push(format!("it did not come up: {}", s.error)),
        "failed" => bits.push("it did not come up".into()),
        _ => bits.push("the server is off".into()),
    }
    if !s.command.is_empty() {
        bits.push(s.command.clone());
    }
    if state == "up" {
        bits.push("click to stop, double-click to restart".into());
    } else if state != "starting" {
        bits.push("click to start".into());
    }
    if state == "failed" && !s.log.is_empty() {
        bits.push(s.log.clone());
    }
    bits.join(" · ")
}

/// The tooltip of a session's weight.
pub fn load_detail(l: &crate::model::Load) -> String {
    let mut bits: Vec<String> = l.top.iter().map(|(n, rss)| format!("{n} {} MB", (rss / MB).round() as i64)).collect();
    if let Some(cpu) = l.cpu {
        bits.push(format!("{}% CPU", (cpu * 100.0).round() as i64));
    }
    bits.push(format!("{} process{}", l.procs, if l.procs == 1 { "" } else { "es" }));
    bits.join(" · ")
}

// ── The finder ────────────────────────────────────────────────────────────

const NUMBER: u8 = 0;
const WORD: u8 = 1;
const PIECE: u8 = 2;
const NOTES: u8 = 3;
const CLOSE: u8 = 4;
const LOOSE: u8 = 5;

fn boundary(c: char) -> bool {
    c.is_whitespace() || "-_./:,;()[]'\"`".contains(c)
}

fn letter(c: char) -> bool {
    c.is_alphanumeric()
}

fn words(q: &str) -> Vec<String> {
    q.trim().to_lowercase().split_whitespace().map(str::to_string).collect()
}

struct Hit {
    group: u8,
    at: Vec<usize>,
    notes: bool,
}

/// Where `w` is in `text` as a whole word or a piece of one. Positions are in chars.
fn whole(text: &str, w: &str) -> Option<(u8, Vec<usize>)> {
    let low: Vec<char> = text.to_lowercase().chars().collect();
    let wc: Vec<char> = w.chars().collect();
    if wc.is_empty() || wc.len() > low.len() {
        return None;
    }
    let mut best: Option<(u8, usize)> = None;
    for i in 0..=low.len() - wc.len() {
        if low[i..i + wc.len()] != wc[..] {
            continue;
        }
        let start = i == 0 || !letter(low[i - 1]);
        let end = i + wc.len() >= low.len() || !letter(low[i + wc.len()]);
        let s = if start && end { 3 } else if start { 2 } else { 1 };
        if best.is_none_or(|(b, _)| s > b) {
            best = Some((s, i));
        }
        if s == 3 {
            break;
        }
    }
    best.map(|(s, i)| (if s == 3 { WORD } else { PIECE }, (i..i + wc.len()).collect()))
}

fn scattered(text: &str, w: &str) -> Option<(f32, Vec<usize>)> {
    let orig: Vec<char> = text.chars().collect();
    let low: Vec<char> = text.to_lowercase().chars().collect();
    let mut at = Vec::new();
    let (mut from, mut last, mut points) = (0usize, -2i64, 0f32);
    for ch in w.chars() {
        let hit = (from..low.len()).find(|&i| low[i] == ch)?;
        let mut p = 1.0;
        if hit as i64 == last + 1 {
            p += 4.0;
        }
        if hit == 0 || orig.get(hit - 1).is_some_and(|c| boundary(*c)) {
            p += 3.0;
        }
        points += p;
        at.push(hit);
        last = hit as i64;
        from = hit + 1;
    }
    Some((points / (w.chars().count() as f32 * 8.0), at))
}

fn in_one_word(text: &str, w: &str) -> Option<f32> {
    text.split_whitespace()
        .filter(|word| word.chars().count() >= w.chars().count())
        .filter_map(|word| scattered(word, w).map(|(s, _)| s))
        .fold(None, |best: Option<f32>, s| Some(best.map_or(s, |b| b.max(s))))
}

fn word_on(title: &str, notes: &str, w: &str) -> Option<Hit> {
    if let Some((group, at)) = whole(title, w) {
        return Some(Hit { group, at, notes: false });
    }
    if whole(notes, w).is_some() {
        return Some(Hit { group: NOTES, at: vec![], notes: true });
    }
    let n = w.chars().count();
    let ts = if n > 1 { scattered(title, w) } else { None };
    if let Some((s, at)) = &ts
        && *s >= 0.4
    {
        return Some(Hit { group: CLOSE, at: at.clone(), notes: false });
    }
    if n > 2 && in_one_word(notes, w).is_some_and(|s| s >= 0.5) {
        return Some(Hit { group: LOOSE, at: vec![], notes: true });
    }
    ts.map(|(_, at)| Hit { group: LOOSE, at, notes: false })
}

fn word_on_repo(name: &str, w: &str) -> Option<Hit> {
    if let Some((group, at)) = whole(name, w) {
        return Some(Hit { group, at, notes: false });
    }
    let ts = if w.chars().count() > 1 { scattered(name, w) } else { None };
    ts.filter(|(s, _)| *s >= 0.4).map(|(_, at)| Hit { group: CLOSE, at, notes: false })
}

fn words_on(look: impl Fn(&str) -> Option<Hit>, ws: &[String]) -> Option<Hit> {
    let mut out = Hit { group: NUMBER, at: vec![], notes: false };
    for w in ws {
        let hit = look(w)?;
        out.group = out.group.max(hit.group);
        out.at.extend(hit.at);
        out.notes |= hit.notes;
    }
    let set: BTreeSet<usize> = out.at.into_iter().collect();
    out.at = set.into_iter().collect();
    Some(out)
}

fn key_group(key: &str, q: &str) -> Option<u8> {
    let q = q.to_lowercase();
    let body = q.strip_prefix('k').unwrap_or(&q);
    let (tilde, digits) = match body.strip_prefix('~') {
        Some(d) => ("~", d),
        None => ("", body),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let want = format!("k{tilde}{digits}");
    let key = key.to_lowercase();
    if key == want {
        Some(NUMBER)
    } else if key.starts_with(&want) {
        Some(PIECE)
    } else {
        None
    }
}

fn touched(s: &Story) -> i64 {
    if s.updated_at != 0 { s.updated_at } else { s.status_since.unwrap_or(s.created_at) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Story(i64),
    Epic(i64, String),
    Repo(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub found: Found,
    /// Which letters of the title made it match, in chars.
    pub at: Vec<usize>,
    /// It matched in the notes: the row shows the line that did.
    pub notes: bool,
}

/// Everything that matches, best first: the group, and inside it the last touched.
pub fn rank(
    stories: &[Story],
    columns: &[(String, String)],
    epics: &[Epic],
    epics_only: bool,
    query: &str,
    limit: usize,
) -> Vec<Row> {
    let ws = words(query);
    let offered: Vec<&Epic> = if epics_only { epics.iter().filter(|e| epic_open(e)).collect() } else { epics.iter().collect() };
    let epic_key = |e: &Epic| Found::Epic(e.id, e.project_path.clone());
    if ws.is_empty() {
        if epics_only {
            return offered.iter().take(limit).map(|e| Row { found: epic_key(e), at: vec![], notes: false }).collect();
        }
        let mut open: Vec<&Story> = stories.iter().filter(|s| !s.done()).collect();
        open.sort_by_key(|s| std::cmp::Reverse(touched(s)));
        return open.iter().take(limit).map(|s| Row { found: Found::Story(s.id), at: vec![], notes: false }).collect();
    }
    let mut last: HashMap<String, i64> = HashMap::new();
    for s in stories {
        let t = touched(s);
        for place in [s.epic_key.clone().map(|k| format!("{}|{k}", s.project_path)), Some(s.project_path.clone())]
            .into_iter()
            .flatten()
        {
            let e = last.entry(place).or_default();
            *e = (*e).max(t);
        }
    }
    let numbered = |key: &str, title: &str, notes: &str| {
        let hit = words_on(|w| word_on(title, notes, w), &ws);
        let k = if ws.len() == 1 { key_group(key, &ws[0]) } else { None };
        match (k, hit) {
            (None, hit) => hit,
            (Some(k), Some(hit)) if hit.group < k => Some(hit),
            (Some(k), _) => Some(Hit { group: k, at: vec![], notes: false }),
        }
    };
    let mut found: Vec<(u8, i64, Row)> = Vec::new();
    for e in &offered {
        if let Some(h) = numbered(&e.key, &e.title, "") {
            let date = last.get(&format!("{}|{}", e.project_path, e.key)).copied().unwrap_or(0);
            found.push((h.group, date, Row { found: epic_key(e), at: h.at, notes: h.notes }));
        }
    }
    if !epics_only {
        for s in stories {
            if let Some(h) = numbered(&s.key, &s.title, &s.description) {
                found.push((h.group, touched(s), Row { found: Found::Story(s.id), at: h.at, notes: h.notes }));
            }
        }
        for (path, name) in columns {
            if let Some(h) = words_on(|w| word_on_repo(name, w), &ws) {
                let date = last.get(path).copied().unwrap_or(0);
                found.push((h.group, date, Row { found: Found::Repo(path.clone()), at: h.at, notes: false }));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    found.into_iter().take(limit).map(|(_, _, r)| r).collect()
}

/// A line of the notes that holds the first word that matched there, cut down to fit a row.
pub fn snippet(notes: &str, query: &str, size: usize) -> String {
    let text: String = notes.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = text.to_lowercase().chars().collect();
    let low_s: String = low.iter().collect();
    let mut at = None;
    for w in words(query) {
        if let Some(b) = low_s.find(&w) {
            at = Some(low_s[..b].chars().count());
            break;
        }
    }
    if chars.len() <= size {
        return text;
    }
    let Some(at) = at else { return chars[..size - 1].iter().collect::<String>() + "…" };
    let from = at.saturating_sub(size / 3);
    let to = (from + size).min(chars.len());
    format!(
        "{}{}{}",
        if from > 0 { "…" } else { "" },
        chars[from..to].iter().collect::<String>(),
        if to < chars.len() { "…" } else { "" }
    )
}

/// The repository picker's search: the letters typed, in order, scattered through the name.
pub fn fuzzy_score(text: &str, query: &str) -> Option<f32> {
    let q: String = query.trim().to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some(0.0);
    }
    let name: Vec<char> = text.rsplit(|c: char| c == '/' || cfg!(windows) && c == '\\').next().unwrap_or(text).chars().collect();
    let low: Vec<char> = name.iter().flat_map(|c| c.to_lowercase()).collect();
    let (mut total, mut from, mut last) = (0f32, 0usize, -2i64);
    for ch in q.chars() {
        let hit = (from..low.len()).find(|&i| low[i] == ch)?;
        let mut p = 1.0;
        if hit as i64 == last + 1 {
            p += 4.0;
        }
        if hit == 0 || matches!(name.get(hit - 1), Some('-' | '_' | '.' | ' ')) {
            p += 3.0;
        } else if name.get(hit).is_some_and(|c| c.is_ascii_uppercase()) {
            p += 2.0;
        }
        total += p;
        last = hit as i64;
        from = hit + 1;
    }
    Some(total - name.len() as f32 * 0.01)
}

/// The rows that match, most alike first.
pub fn fuzzy<T: Clone>(items: &[T], query: &str, key: impl Fn(&T) -> String) -> Vec<T> {
    if query.trim().is_empty() {
        return items.to_vec();
    }
    let mut hits: Vec<(f32, T)> = items.iter().filter_map(|i| fuzzy_score(&key(i), query).map(|s| (s, i.clone()))).collect();
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    hits.into_iter().map(|(_, i)| i).collect()
}

// ── The list ─────────────────────────────────────────────────────────────

/// How deep in the tree a story sits: a task under a story is one.
pub fn depth(s: &Story, parents: &HashMap<i64, Option<i64>>) -> usize {
    let mut seen = HashSet::new();
    let mut at = s.parent_story_id;
    let mut deep = 0;
    while let Some(id) = at {
        if !seen.insert(id) {
            break;
        }
        deep += 1;
        at = parents.get(&id).copied().flatten();
    }
    deep
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The epic's key, or empty for the stories of no epic.
    pub key: String,
    pub epic: Option<Epic>,
    pub title: String,
    pub stories: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepoGroup {
    pub path: String,
    pub name: String,
    pub groups: Vec<Group>,
    pub loose: Vec<i64>,
}

/// The rows of the list, in its three levels: repository, epic, story.
pub fn grouped(stories: &[Story], epics: &[Epic]) -> Vec<RepoGroup> {
    let mut repos: Vec<RepoGroup> = Vec::new();
    fn of<'a>(repos: &'a mut Vec<RepoGroup>, path: &str, name: &str) -> &'a mut RepoGroup {
        let i = match repos.iter().position(|r| r.path == path) {
            Some(i) => i,
            None => {
                repos.push(RepoGroup { path: path.into(), name: name.into(), groups: vec![], loose: vec![] });
                repos.len() - 1
            }
        };
        &mut repos[i]
    }
    for e in epics {
        let r = of(&mut repos, &e.project_path, &e.project_name);
        if !r.groups.iter().any(|g| g.key == e.key) {
            r.groups.push(Group { key: e.key.clone(), epic: Some(e.clone()), title: e.title.clone(), stories: vec![] });
        }
    }
    for s in stories {
        let r = of(&mut repos, &s.project_path, &s.project_name);
        match &s.epic_key {
            None => r.loose.push(s.id),
            Some(k) => {
                if !r.groups.iter().any(|g| &g.key == k) {
                    r.groups.push(Group {
                        key: k.clone(),
                        epic: None,
                        title: s.epic_title.clone().unwrap_or_default(),
                        stories: vec![],
                    });
                }
                r.groups.iter_mut().find(|g| &g.key == k).unwrap().stories.push(s.id);
            }
        }
    }
    repos.retain(|r| !r.loose.is_empty() || !r.groups.is_empty());
    repos.sort_by_key(|r| r.name.to_lowercase());
    repos
}

/// Where a story dropped in the list is written down: the whole destination group renumbered,
/// and only the rows whose number changes sent. `(id, new sort_hint, new epic key if it moved)`.
pub fn reorder(group: &[(i64, i64)], moving: i64, moving_epic: Option<&str>, to_epic: &str, at: usize) -> Vec<(i64, Option<i64>, Option<Option<String>>)> {
    let changes_epic = moving_epic.unwrap_or("") != to_epic;
    let mut list: Vec<(i64, i64)> = group.iter().copied().filter(|(id, _)| *id != moving).collect();
    let at = at.min(list.len());
    list.insert(at, (moving, i64::MIN));
    let mut writes = Vec::new();
    for (i, (id, hint)) in list.iter().enumerate() {
        let want = (i as i64 + 1) * 10;
        let sort = (*hint != want).then_some(want);
        let epic = (*id == moving && changes_epic).then(|| (!to_epic.is_empty()).then(|| to_epic.to_string()));
        if sort.is_some() || epic.is_some() {
            writes.push((*id, sort, epic));
        }
    }
    writes
}

/// What became of the others, in the words of the toast.
pub fn group_said(verb: &str, done: usize, skipped: &[(String, String)]) -> String {
    let left: Vec<String> = skipped.iter().map(|(k, why)| format!("{k} ({why})")).collect();
    let tail = if left.is_empty() { String::new() } else { format!(" Left alone: {}.", left.join(", ")) };
    format!("{verb} this one and {done} more.{tail}")
}

/// The mode's tooltip, and whether the lit button wears the amber ring.
pub fn mode_title(mode: &str, lit: bool, reason: &str) -> String {
    let what = match mode {
        "sleep" => "Sleep — let the machine fall asleep as it normally would",
        "away" => "Away — you are not here, but the machine keeps working. The screen may sleep",
        "nerd" => "Nerd — the machine and the screen both stay on",
        _ => "Driving — screen always on, and everything in large type",
    };
    if !lit {
        return what.into();
    }
    match reason {
        "sleep" => "Sleep — the machine may fall asleep and stop what it is doing".into(),
        "full" => "Holds even with the lid closed".into(),
        "battery" => "On, but sleeping is allowed again: the battery is nearly flat".into(),
        "no-permission" => "On, but only with the lid open. Run `k0-board install` to cover the lid too".into(),
        "unsupported" => "On, but this system does not let k0 control what the lid does".into(),
        _ => what.into(),
    }
}

pub fn partial(reason: &str) -> bool {
    !reason.is_empty() && reason != "full" && reason != "sleep"
}

/// Whether a story gets past the type pills and the module menu. `hidden_types` holds the pills
/// switched off (`""` is "no type"); `module` is `None` for every module, `Some("")` for none.
pub fn labels_pass(s: &Story, hidden_types: &HashSet<String>, module: Option<&str>) -> bool {
    !hidden_types.contains(&s.kind) && module.is_none_or(|m| s.module == m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Dep;

    #[test]
    fn the_type_pills_and_the_module_menu() {
        let bug = Story { kind: "Bug".into(), module: "Billing".into(), ..Default::default() };
        let bare = Story::default();
        let none = HashSet::new();
        assert!(labels_pass(&bug, &none, None) && labels_pass(&bare, &none, None));
        let no_bugs = HashSet::from(["Bug".to_string()]);
        assert!(!labels_pass(&bug, &no_bugs, None) && labels_pass(&bare, &no_bugs, None));
        let no_untyped = HashSet::from([String::new()]);
        assert!(labels_pass(&bug, &no_untyped, None) && !labels_pass(&bare, &no_untyped, None));
        assert!(labels_pass(&bug, &none, Some("Billing")) && !labels_pass(&bare, &none, Some("Billing")));
        assert!(!labels_pass(&bug, &none, Some("")) && labels_pass(&bare, &none, Some("")));
    }

    fn story(id: i64, path: &str, status: &str) -> Story {
        Story { id, key: format!("K{id}"), title: format!("Story-{id}"), project_path: path.into(), status: status.into(), ..Default::default() }
    }

    #[test]
    fn attention_puts_questions_first_and_the_newest_first_among_equals() {
        let mut a = story(1, "/r", "BACKLOG");
        let mut b = story(2, "/r", "ASK");
        let mut c = story(3, "/r", "IDLE");
        let mut d = story(4, "/r", "IDLE");
        a.created_at = 1;
        b.created_at = 1;
        c.status_since = Some(10);
        d.status_since = Some(20);
        let mut all = [a, b, c, d];
        all.sort_by(by_attention);
        assert_eq!(all.iter().map(|s| s.id).collect::<Vec<_>>(), [2, 4, 3, 1]);
    }

    #[test]
    fn labels_match_the_web_board() {
        assert_eq!(label("PLANNED"), "Needs approval");
        assert_eq!(label("IDLE"), "Your turn");
        assert_eq!(label("ASK"), "Needs answer");
    }

    #[test]
    fn time_is_coarse() {
        assert_eq!(since(Some(1000), 1000 + 30_000), "now");
        assert_eq!(since(Some(0), 5), "");
        assert_eq!(since(Some(1), 1 + 5 * 60_000), "5 min");
        assert_eq!(since(Some(1), 1 + 3 * 3_600_000), "3 h");
        assert_eq!(since(Some(1), 1 + DAY), "yesterday");
        assert_eq!(since(Some(1), 1 + 3 * DAY), "3 days");
    }

    #[test]
    fn weights_round_in_steps() {
        assert_eq!(weight(254.0 * MB), "250 MB");
        assert_eq!(weight(3.0 * MB), "3 MB");
        assert_eq!(weight(1536.0 * MB), "1.5 GB");
    }

    #[test]
    fn titles_follow_the_rule() {
        assert_eq!(title_case("claude code"), "Claude-Code");
        assert_eq!(title_case("Fix-API"), "Fix-API");
        assert_eq!(title_case("fix api"), "Fix-Api");
        assert_eq!(title_case("this and that"), "This-And-That");
        assert_eq!(title_case("perché sì"), "Perche-Si");
        assert_eq!(title_case("fix "), "Fix-");
        assert_eq!(title_case(&"a".repeat(80)).len(), 80, "a long word is never cut");
        assert_eq!(title_case("one two three four five six"), "One-Two-Three-Four-Five-Six", "six words");
        assert_eq!(title_case("one two three four five six "), "One-Two-Three-Four-Five-Six", "the seventh does not start");
        assert_eq!(title_case("one two three four five six seven"), "One-Two-Three-Four-Five-Six");
        assert_eq!(title_case("one two thr"), "One-Two-Thr", "the word being typed goes on");
    }

    #[test]
    fn notes_become_a_list() {
        assert_eq!(bulleted("one\n\n* two\n- three\n•four"), "- one\n- two\n- three\n- four");
    }

    #[test]
    fn old_columns_fold_and_busy_ones_stay() {
        let mut fresh = story(1, "/a", "BACKLOG");
        fresh.updated_at = 10 * DAY;
        let mut stale = story(2, "/b", "BACKLOG");
        stale.updated_at = 2 * DAY;
        let mut asking = story(3, "/c", "ASK");
        asking.updated_at = DAY;
        asking.session_id = Some("s".into());
        asking.session_alive = true;
        let mut away = story(4, "/d", "BACKLOG");
        away.updated_at = 10 * DAY;
        let paths: Vec<String> = ["/a", "/b", "/c", "/d", "/e"].map(String::from).to_vec();
        let folded: HashSet<String> = ["/d".to_string()].into();
        let held: HashSet<String> = ["/e".to_string()].into();
        let s = split(&paths, &[fresh, stale, asking, away], &folded, &held);
        assert_eq!(s.open, ["/a", "/c", "/e"]);
        assert_eq!(s.old, ["/b", "/d"]);
        assert!(s.alive.contains("/c"));
    }

    #[test]
    fn the_knife_takes_the_yellow_ones_and_with_command_the_rest() {
        let live = |id, status: &str, keep| {
            let mut s = story(id, "/r", status);
            s.session_id = Some(format!("s{id}"));
            s.session_alive = true;
            s.keep_alive = keep;
            s
        };
        let all = vec![live(1, "IDLE", false), live(2, "ASK", false), live(3, "WORKING", false), live(4, "IDLE", true), story(5, "/r", "IDLE")];
        assert_eq!(closable(&all, "/r", false).iter().map(|s| s.id).collect::<Vec<_>>(), [1]);
        assert_eq!(closable(&all, "/r", true).iter().map(|s| s.id).collect::<Vec<_>>(), [1, 2]);
    }

    fn linked() -> Vec<Story> {
        let mut a = story(1, "/r", "BACKLOG");
        let b = story(2, "/r", "BACKLOG");
        let mut c = story(3, "/s", "BACKLOG");
        a.deps = vec![Dep { id: 2, key: "K2".into(), title: String::new(), state: "Backlog".into() }];
        c.deps = vec![Dep { id: 1, key: "K1".into(), title: String::new(), state: "Done".into() }];
        vec![a, b, c]
    }

    #[test]
    fn arrows_are_read_off_the_dependencies() {
        let e = edges_from(&linked());
        assert_eq!(e.len(), 2);
        assert!(!e[0].faded && e[1].faded, "an arrow to something done is history");
        assert_eq!(downstream(3, &e), [1, 2]);
        assert_eq!(chain(2, &e), HashSet::from([1, 2, 3]));
        assert_eq!(ties(1, &e), (vec![2], vec![3]));
        assert!(hits_loop(2, 3, &e), "2 waiting on 3 closes the loop");
        assert!(hits_loop(1, 1, &e));
        assert!(!hits_loop(2, 4, &e));
    }

    #[test]
    fn letting_go_means_what_is_under_the_pointer() {
        assert_eq!(drop_of(Some(2), Some("/r"), 1), Some(Drop::Link(2)));
        assert_eq!(drop_of(Some(1), None, 1), None);
        assert_eq!(drop_of(None, Some("/r"), 1), Some(Drop::New("/r".into())));
        assert_eq!(drop_of(None, None, 1), None);
    }

    #[test]
    fn curves_leave_by_the_facing_edge_or_bow_out_on_the_right() {
        let a = Rect { x: 0.0, y: 0.0, w: 100.0, h: 50.0 };
        let b = Rect { x: 300.0, y: 100.0, w: 100.0, h: 50.0 };
        let c = route(a, b);
        assert_eq!(c[0], (100.0, 25.0));
        assert_eq!(c[3], (300.0, 125.0));
        assert_eq!(c[1], (200.0, 25.0));
        let back = route(b, a);
        assert_eq!(back[0], (300.0, 125.0));
        assert_eq!(back[3], (100.0, 25.0));
        let below = Rect { x: 0.0, y: 200.0, w: 100.0, h: 50.0 };
        let same = route(a, below);
        assert_eq!(same[0], (100.0, 25.0));
        assert_eq!(same[1].0, 100.0 + 36.0 + 50.0);
        assert!(distance(&c, (200.0, 75.0)) < 2.0, "the middle of the curve is on it");
        assert!(distance(&c, (200.0, 300.0)) > 50.0);
    }

    #[test]
    fn the_finder_ranks_numbers_then_words_then_guesses() {
        let mut a = story(42, "/r", "BACKLOG");
        a.title = "Office-Rent".into();
        a.updated_at = 1;
        let mut b = story(7, "/r", "BACKLOG");
        b.title = "Current-State".into();
        b.updated_at = 5;
        let mut c = story(8, "/r", "BACKLOG");
        c.title = "Other".into();
        c.description = "about the rent".into();
        c.updated_at = 9;
        let all = vec![a, b, c];
        let ids = |rows: Vec<Row>| rows.into_iter().map(|r| r.found).collect::<Vec<_>>();
        assert_eq!(ids(rank(&all, &[], &[], false, "rent", 50)), [Found::Story(42), Found::Story(7), Found::Story(8)]);
        assert_eq!(ids(rank(&all, &[], &[], false, "k42", 50))[0], Found::Story(42));
        assert_eq!(ids(rank(&all, &[], &[], false, "", 50)), [Found::Story(8), Found::Story(7), Found::Story(42)]);
        let repos = vec![("/r".to_string(), "shop-import".to_string())];
        assert_eq!(ids(rank(&all, &repos, &[], false, "import", 50)), [Found::Repo("/r".into())]);
        let rows = rank(&all, &[], &[], false, "rent", 50);
        assert_eq!(rows[0].at, vec![7, 8, 9, 10]);
        assert!(rows[2].notes);
    }

    #[test]
    fn the_finder_on_a_column_shows_only_unfinished_epics() {
        let open = Epic { id: 1, key: "K1".into(), title: "Open".into(), state: "Open".into(), progress: Some((1, 3)), ..Default::default() };
        let full = Epic { id: 2, key: "K2".into(), title: "Full".into(), state: "Open".into(), progress: Some((3, 3)), ..Default::default() };
        let rows = rank(&[], &[], &[open, full], true, "", 50);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn snippets_cut_around_the_word() {
        let long = format!("{} needle {}", "a ".repeat(80), "b ".repeat(80));
        let s = snippet(&long, "needle", 90);
        assert!(s.starts_with('…') && s.contains("needle") && s.ends_with('…'));
        assert_eq!(snippet("short", "x", 90), "short");
    }

    #[test]
    fn fuzzy_finds_scattered_letters_in_the_name() {
        let names = vec!["audit-report.md".to_string(), "other".to_string()];
        assert_eq!(fuzzy(&names, "audrep", |s| s.clone()), ["audit-report.md"]);
        assert!(fuzzy_score("docs/x", "do").is_none(), "the folder is not searched");
    }

    #[test]
    fn epic_hues_follow_the_golden_angle() {
        assert_eq!(epic_hue("K0"), 0.0);
        assert_eq!(epic_hue("K1"), 138.0);
        assert_eq!(epic_hue("K7"), ((7.0f64 * 137.508) % 360.0).round() as f32);
    }

    #[test]
    fn the_list_groups_by_repository_then_epic() {
        let e = Epic { key: "K9".into(), title: "Big".into(), project_path: "/b".into(), project_name: "beta".into(), progress: Some((0, 1)), ..Default::default() };
        let mut s1 = story(1, "/b", "BACKLOG");
        s1.project_name = "beta".into();
        s1.epic_key = Some("K9".into());
        let mut s2 = story(2, "/a", "BACKLOG");
        s2.project_name = "alpha".into();
        let mut s3 = story(3, "/b", "BACKLOG");
        s3.project_name = "beta".into();
        s3.epic_key = Some("K5".into());
        s3.epic_title = Some("Named only".into());
        let g = grouped(&[s1, s2, s3], &[e]);
        assert_eq!(g.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["alpha", "beta"]);
        assert_eq!(g[1].groups.len(), 2);
        assert_eq!(g[1].groups[1].title, "Named only");
        assert!(g[1].groups[1].epic.is_none());
        let parents = HashMap::from([(10, None), (11, Some(10)), (12, Some(11))]);
        let task = Story { parent_story_id: Some(11), ..Default::default() };
        assert_eq!(depth(&task, &parents), 2);
    }

    #[test]
    fn a_drop_renumbers_the_group_and_sends_only_what_changed() {
        let group = [(1, 10), (2, 20), (3, 30)];
        let w = reorder(&group, 3, None, "", 0);
        assert_eq!(w, vec![(3, Some(10), None), (1, Some(20), None), (2, Some(30), None)]);
        let into = reorder(&[(5, 10)], 3, Some("K1"), "K2", 1);
        assert_eq!(into, vec![(3, Some(20), Some(Some("K2".into())))]);
        let out = reorder(&[], 3, Some("K1"), "", 0);
        assert_eq!(out, vec![(3, Some(10), Some(None))]);
    }

    #[test]
    fn git_says_the_worst_first() {
        let g = Git { dirty: 2, unpushed: 1, remote: true, branch: "main".into(), ..Default::default() };
        assert_eq!(git_kind(Some(&g)), (GitKind::Dirty, Some(2)));
        assert_eq!(git_detail(Some(&g)), "main · 2 files not committed · 1 commit not pushed · click to see the files");
        let clean = Git { remote: false, branch: "main".into(), ..Default::default() };
        assert_eq!(git_kind(Some(&clean)), (GitKind::Ok, None));
        assert!(git_detail(Some(&clean)).contains("no remote"));
        assert_eq!(git_kind(None).0, GitKind::None);
    }

    #[test]
    fn modes_say_whether_they_hold() {
        assert!(partial("no-permission"));
        assert!(!partial("full"));
        assert!(mode_title("away", true, "battery").contains("battery"));
        assert!(mode_title("nerd", false, "").starts_with("Nerd"));
    }
}
