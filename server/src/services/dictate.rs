//! `server/dictate.js`: the dictation trial and k0 Dictate. The helper app records a phrase while
//! Control is held; for the trial Apple's engine transcribes it there and Whisper here, beside
//! Wispr Flow; once an engine is chosen and dictation switched on, the helper asks here for
//! Whisper's text and keeps its last ten phrases here.
//!
//! Nothing goes into the database (which is synced to k0 Cloud): the trials, the recordings and
//! the history live under `<k0 home>/dictate/`. The one thing that leaves the machine is the
//! download of the Whisper model, on a button press, once. Whisper itself runs as `whisper-server`
//! on the loopback interface, spawned through `app.run` on a free port, kept warm, and stopped
//! after fifteen quiet minutes.
//!
//! Node's seams for its tests (`fetch`, `run`) are `app.run` (the `Fake`'s `on_http` and `on_run`)
//! and [`Opts::run`]. The routes are index.js `dictateApi` ([`api`]).

use crate::App;
use crate::api::{Res, body_obj, send};
use crate::http::{Reply, Req};
use crate::services::platform;
use crate::services::run::{Child, Cmd, HttpReq, SpawnOpts};
use k0_core::js::{self, Row};
use k0_core::settings::ENGINES;
use serde_json::{Map, Value, json};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// The one address k0 downloads anything from for dictation: the Whisper model published by the
/// whisper.cpp project on Hugging Face.
pub const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin";
const MODEL: &str = "ggml-large-v3-turbo.bin";
/// Ten phrases and no more.
pub const HISTORY: usize = 10;
const KEEP: usize = 200;
const ALIVE: i64 = 15_000;
const IDLE: i64 = 15 * 60_000;
/// Hands-free closes by itself after ten minutes: older than this, nobody is listening any more and
/// no phrase can still hold the mark.
const LONGEST: i64 = 11 * 60_000;
/// How much nearer (seconds) the end of a sentence counts, and of a part of one, when a number looks
/// for its place: Whisper is less sure of its times beside a pause, and a pause is where one points.
const SENTENCE: f64 = 0.35;
const PART: f64 = 0.15;

/// A nudge, not a setting: a first line in Italian with English in it keeps a short Italian phrase
/// from being heard as Spanish.
pub const PROMPT: &str = "Allora, facciamo il deploy e poi la code review del branch main.";

/// What Whisper says over silence: the ends of the subtitled videos it learned from.
const INVENTED: [&str; 16] = [
    "",
    ".",
    "..",
    "...",
    "thank you",
    "thank you.",
    "thanks for watching",
    "thanks for watching!",
    "you",
    "grazie",
    "grazie.",
    "grazie a tutti",
    "grazie per la visione",
    "sottotitoli creati dalla comunità amara.org",
    "sottotitoli e revisione a cura di qtss",
    "sottotitoli a cura di qtss",
];

/// whisper-server, started: its port, its process once spawned, and whether it came up.
pub struct Whisper {
    pub port: u16,
    child: Mutex<Option<Child>>,
    ready: Mutex<Option<bool>>,
    cv: Condvar,
}

impl Whisper {
    /// `await whisper.ready`.
    fn wait_ready(&self) -> bool {
        let mut r = self.ready.lock().unwrap();
        while r.is_none() {
            r = self.cv.wait(r).unwrap();
        }
        r.unwrap()
    }
    fn set_ready(&self, ok: bool) {
        *self.ready.lock().unwrap() = Some(ok);
        self.cv.notify_all();
    }
}

/// The helper app as it last said hello.
#[derive(Clone, Default)]
struct Seen {
    seen_at: i64,
    accessibility: bool,
    microphone: bool,
    apple: bool,
}

/// `download`: how far the model has got.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub state: String,
    pub received: u64,
    pub total: u64,
    pub error: Option<String>,
}

impl Default for Download {
    fn default() -> Self {
        Download { state: "idle".into(), received: 0, total: 0, error: None }
    }
}

impl Download {
    pub fn to_json(&self) -> Value {
        json!({"state": self.state, "received": self.received, "total": self.total, "error": self.error})
    }
}

/// What dictate.js keeps at module level.
#[derive(Default)]
pub struct State {
    /// `trials`, read from disk on first use.
    trials: Mutex<Option<Vec<Row>>>,
    app: Mutex<Seen>,
    whisper: Mutex<Option<Arc<Whisper>>>,
    /// `idleTimer`: when Whisper stops if nothing warms it again (0: no timer), and whether the
    /// thread that watches it is running.
    idle_at: AtomicI64,
    idle_running: AtomicBool,
    download: Mutex<Download>,
    /// The numbers put on the pictures of a message, and when (milliseconds): those put while
    /// somebody was speaking are written among the words.
    marks: Mutex<Vec<(i64, i64)>>,
    /// Whether the helper is listening, and since when it has or has not been.
    listening: Mutex<(i64, bool)>,
    /// For tests: where `whisper-server` is looked for instead of `PATH` and Homebrew's folders.
    pub search: Mutex<Option<Vec<PathBuf>>>,
}

/// The seam Node's tests use: `run(file)` stands in for whisper-server altogether.
pub type RunFn = Arc<dyn Fn(&Path) -> Result<Value, String> + Send + Sync>;

#[derive(Default, Clone)]
pub struct Opts {
    pub run: Option<RunFn>,
}

// ── Where things are ─────────────────────────────────────────────────────────

/// `DIR`: `<k0 home>/dictate`.
pub fn dir(app: &App) -> PathBuf {
    app.cfg.k0_home.join("dictate")
}
/// `TRIAL_DIR`.
pub fn trial_dir(app: &App) -> PathBuf {
    dir(app).join("trial")
}
/// `LIVE_DIR`: a phrase of real dictation lives here only until it is transcribed.
pub fn live_dir(app: &App) -> PathBuf {
    dir(app).join("live")
}
fn model_dir(app: &App) -> PathBuf {
    dir(app).join("models")
}
fn trials_file(app: &App) -> PathBuf {
    dir(app).join("trials.json")
}
fn history_file(app: &App) -> PathBuf {
    dir(app).join("history.json")
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `path.resolve(p)`: absolute, with `.` and `..` worked out, no trailing slash.
pub fn resolve(p: &str) -> PathBuf {
    let base = if p.starts_with('/') { PathBuf::from("/") } else { std::env::current_dir().unwrap_or_else(|_| "/".into()) };
    let mut out = PathBuf::from("/");
    for c in base.join(p).components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
            _ => {}
        }
    }
    out
}

/// `str.slice(0, n)` in UTF-16 units.
fn slice16(t: &str, n: usize) -> String {
    let mut units = 0;
    let mut end = t.len();
    for (i, c) in t.char_indices() {
        if units + c.len_utf16() > n {
            end = i;
            break;
        }
        units += c.len_utf16();
    }
    t[..end].to_string()
}

/// `Math.round(x)`.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `Number(v) || 0`.
fn num_or_zero(v: Option<&Value>) -> f64 {
    let n = v.map(js::to_number).unwrap_or(f64::NAN);
    if n.is_nan() { 0.0 } else { n }
}

// ── Finding Whisper ──────────────────────────────────────────────────────────

/// `findModel()`: k0's own copy first, then where whisper.cpp's own scripts put it.
pub fn find_model(app: &App) -> Option<String> {
    let cache = app.cfg.home.join(".cache");
    for d in [model_dir(app), cache.join("whisper-models"), cache.join("whisper")] {
        let f = d.join(MODEL);
        if std::fs::metadata(&f).map(|m| m.len() > 0).unwrap_or(false) {
            return Some(s(&f));
        }
    }
    None
}

/// `findWhisper()`: on `PATH` first, then where Homebrew puts it (launchd's `PATH` has neither).
pub fn find_whisper(app: &App) -> Option<String> {
    let dirs: Vec<PathBuf> = match app.svc.dictate.search.lock().unwrap().clone() {
        Some(d) => d,
        None => std::env::var("PATH")
            .unwrap_or_default()
            .split(if cfg!(windows) { ';' } else { ':' })
            .map(PathBuf::from)
            .chain(["/opt/homebrew/bin".into(), "/usr/local/bin".into()])
            .collect(),
    };
    let name = if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" };
    dirs.iter()
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.join(name))
        .find(|f| crate::services::run::is_executable(f))
        .map(|f| s(&f))
}

// ── What has been said ───────────────────────────────────────────────────────

fn with_trials<T>(app: &App, f: impl FnOnce(&mut Vec<Row>) -> T) -> T {
    let mut t = app.svc.dictate.trials.lock().unwrap();
    let list = t.get_or_insert_with(|| {
        match std::fs::read_to_string(trials_file(app)).ok().and_then(|x| serde_json::from_str::<Value>(&x).ok()) {
            Some(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_object().cloned()).collect(),
            _ => vec![],
        }
    });
    f(list)
}

fn save(app: &App, list: &[Row]) {
    let _ = std::fs::create_dir_all(dir(app));
    let keep = &list[list.len().saturating_sub(KEEP)..];
    let v = Value::Array(keep.iter().cloned().map(Value::Object).collect());
    let _ = std::fs::write(trials_file(app), js::stringify(&v));
}

fn find(list: &[Row], id: &str) -> Option<usize> {
    list.iter().position(|t| t.get("id").and_then(Value::as_str) == Some(id))
}

/// `clean(answer)`: a text and a time, from a caller not trusted to send either.
pub fn clean(answer: &Value) -> Value {
    if !answer.is_object() && !answer.is_array() {
        return Value::Null;
    }
    let get = |k: &str| answer.get(k);
    let mut m = Map::new();
    m.insert("text".into(), slice16(&js::str_or_empty(get("text")), 5000).into());
    m.insert("ms".into(), js::num(js_round(num_or_zero(get("ms"))).max(0.0)));
    m.insert("lang".into(), slice16(&js::str_or_empty(get("lang")), 16).into());
    if let Some(e) = get("error").filter(|v| js::truthy(v)) {
        m.insert("error".into(), slice16(&js::to_string(e), 500).into());
    }
    if let Some(Value::Array(c)) = get("candidates") {
        let list: Vec<Value> = c
            .iter()
            .take(4)
            .map(|c| {
                json!({
                    "lang": slice16(&js::str_or_empty(c.get("lang")), 16),
                    "text": slice16(&js::str_or_empty(c.get("text")), 5000),
                    "confidence": js::num(num_or_zero(c.get("confidence"))),
                })
            })
            .collect();
        m.insert("candidates".into(), Value::Array(list));
    }
    Value::Object(m)
}

/// `hello(body)`: the helper says it is alive, and is told what to be — the trial, which only
/// listens beside Wispr, or dictation, which pastes; never both.
pub fn hello(app: &App, body: &Value) -> Value {
    *app.svc.dictate.app.lock().unwrap() = Seen {
        seen_at: js::now(),
        accessibility: body.get("accessibility") == Some(&Value::Bool(true)),
        microphone: body.get("microphone") == Some(&Value::Bool(true)),
        apple: body.get("apple") == Some(&Value::Bool(true)),
    };
    let v = app.settings.read();
    let on = v.dictation && !v.dictation_engine.is_empty();
    if !on || v.dictation_engine == "whisper" {
        warm(app);
    }
    json!({
        "dir": s(&trial_dir(app)),
        "liveDir": s(&live_dir(app)),
        "mode": if on { "dictate" } else { "trial" },
        "engine": v.dictation_engine,
    })
}

/// `addTrial(body, options)`: a phrase has just been dictated, recorded with the moment Control
/// was let go. Whisper is asked on a thread of its own; the trial is answered at once.
pub fn add_trial(app: &App, body: &Value, opts: Opts) -> Value {
    let id = js::str_or_empty(body.get("id"));
    if id.is_empty() || id.len() > 16 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return json!({"error": "A trial needs a numeric id."});
    }
    let wav = resolve(&js::str_or_empty(body.get("wav")));
    if wav.parent() != Some(trial_dir(app).as_path())
        || wav.file_name().map(|n| n.to_string_lossy().into_owned()) != Some(format!("{id}.wav"))
    {
        return json!({"error": "The recording must be in the trial folder k0 handed out."});
    }
    let made = with_trials(app, |list| {
        if let Some(i) = find(list, &id) {
            return Err(Value::Object(list[i].clone()));
        }
        let released = num_or_zero(body.get("releasedAt"));
        let mut t = Row::new();
        t.insert("id".into(), id.clone().into());
        t.insert("releasedAt".into(), if released == 0.0 { json!(js::now()) } else { js::num(released) });
        t.insert("durationMs".into(), js::num(js_round(num_or_zero(body.get("durationMs")))));
        t.insert("apple".into(), Value::Null);
        t.insert("whisper".into(), Value::Null);
        t.insert("wispr".into(), Value::Null);
        list.push(t.clone());
        save(app, list);
        Ok(t)
    });
    let trial = match made {
        Ok(t) => t,
        Err(existing) => return existing,
    };
    let me = app.arc();
    let tid = id.clone();
    let released = js::f(&trial, "releasedAt");
    std::thread::spawn(move || transcribe(&me, &tid, released, opts));
    Value::Object(trial)
}

/// `transcribe(trial)`: Whisper's answer for a trial, timed from the moment Control was let go.
fn transcribe(app: &App, id: &str, released_at: f64, opts: Opts) {
    let wav = trial_dir(app).join(format!("{id}.wav"));
    let answer: Value = (|| -> Result<Value, String> {
        if let Some(run) = &opts.run {
            return run(&wav);
        }
        let Some(w) = warm(app) else { return Ok(json!({"error": why_no_whisper(app)})) };
        if !w.wait_ready() {
            return Ok(json!({"error": "whisper-server did not start."}));
        }
        let json = inference(app, &w, &wav, false, None)?;
        Ok(json!({"text": spoken(&json), "lang": json.get("language").filter(|v| !v.is_null()).cloned().unwrap_or("".into())}))
    })()
    .unwrap_or_else(|e| json!({"error": e}));
    let mut a = match answer {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    a.insert("text".into(), js::trim(&js::str_or_empty(a.get("text"))).into());
    a.insert("ms".into(), js::num(js::now() as f64 - released_at));
    let cleaned = clean(&Value::Object(a));
    with_trials(app, |list| {
        if let Some(i) = find(list, id) {
            list[i].insert("whisper".into(), cleaned);
        }
        save(app, list);
    });
}

/// The recording, posted to whisper-server's `/inference` as a form, the way Node's `FormData`
/// sends it.
fn inference(app: &App, w: &Whisper, wav: &Path, with_prompt: bool, lang: Option<&str>) -> Result<Value, String> {
    let audio = std::fs::read(wav).map_err(|e| e.to_string())?;
    let boundary = format!("----k0FormBoundary{}", crate::services::cloud::random_uuid().replace('-', ""));
    let mut body = Vec::new();
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    };
    let mut parts = vec![];
    parts.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    parts.extend_from_slice(&audio);
    parts.extend_from_slice(b"\r\n");
    field("response_format", "verbose_json");
    field("temperature", "0");
    if with_prompt {
        field("prompt", PROMPT);
    }
    if let Some(lang) = lang {
        field("language", lang);
    }
    let mut all = parts;
    all.extend_from_slice(&body);
    all.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let req = HttpReq::new("POST", format!("http://127.0.0.1:{}/inference", w.port))
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(all)
        .timeout(Duration::from_secs(300));
    let res = app.run.http(&req)?;
    res.json()
}

/// `update(id, body)`: Apple's answer from the app, or Wispr's from the page.
pub fn update(app: &App, id: &str, body: &Value) -> Option<Value> {
    with_trials(app, |list| {
        let i = find(list, id)?;
        if let Some(a) = body.get("apple").filter(|v| js::truthy(v)) {
            list[i].insert("apple".into(), clean(a));
        }
        if let Some(a) = body.get("wispr").filter(|v| js::truthy(v)) {
            list[i].insert("wispr".into(), clean(a));
        }
        save(app, list);
        Some(Value::Object(list[i].clone()))
    })
}

/// `audio(id)`: a trial's recording, when there is one.
pub fn audio(app: &App, id: &str) -> Option<PathBuf> {
    with_trials(app, |list| find(list, id))?;
    let f = trial_dir(app).join(format!("{id}.wav"));
    f.exists().then_some(f)
}

/// `clear()`: every trial thrown away, recordings included.
pub fn clear(app: &App) {
    with_trials(app, |list| {
        list.clear();
        let _ = std::fs::remove_dir_all(trial_dir(app));
        save(app, list);
    });
}

// ── Whisper, kept warm ───────────────────────────────────────────────────────

/// A port nothing listens on right now, for whisper-server: asked of the kernel by binding port 0
/// on the loopback address and letting it go again, as `freePort` does with `net.createServer`.
fn free_port() -> Result<u16, String> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    l.local_addr().map(|a| a.port()).map_err(|e| e.to_string())
}

/// `warm()`: starts whisper-server unless it runs, and (re)sets the idle timer. `None` when there
/// is no binary or no model. The answer is at once; `wait_ready` says when the model is loaded.
pub fn warm(app: &App) -> Option<Arc<Whisper>> {
    let st = &app.svc.dictate;
    st.idle_at.store(js::now() + IDLE, Ordering::SeqCst);
    idle_timer(app);
    let mut slot = st.whisper.lock().unwrap();
    if let Some(w) = slot.as_ref() {
        // Node forgets it on the child's `exit`; here the exit is noticed on the next look.
        let gone = w.child.lock().unwrap().as_ref().map(|c| c.try_wait().is_some()).unwrap_or(false);
        if !gone {
            return Some(w.clone());
        }
        *slot = None;
    }
    let bin = find_whisper(app)?;
    let model = find_model(app)?;
    let port = free_port().unwrap_or(0);
    let w = Arc::new(Whisper { port, child: Mutex::new(None), ready: Mutex::new(None), cv: Condvar::new() });
    *slot = Some(w.clone());
    drop(slot);
    let me = app.arc();
    let started = w.clone();
    std::thread::spawn(move || {
        let ok = start_whisper(&me, &started, &bin, &model);
        if !ok {
            let mut slot = me.svc.dictate.whisper.lock().unwrap();
            if slot.as_ref().is_some_and(|x| Arc::ptr_eq(x, &started)) {
                *slot = None;
            }
        }
        started.set_ready(ok);
    });
    Some(w)
}

/// The `ready` promise of `warm`: spawned, then asked on its port until it answers (two minutes at
/// most). A binary that cannot be started at all is a phrase with no text, never a crash.
fn start_whisper(app: &App, w: &Whisper, bin: &str, model: &str) -> bool {
    if w.port == 0 {
        return false;
    }
    let cmd = Cmd::new(bin).args(["-m", model, "--host", "127.0.0.1", "--port", &w.port.to_string(), "-l", "auto"]);
    match app.run.spawn(&cmd, &SpawnOpts::default()) {
        Ok(child) => *w.child.lock().unwrap() = Some(child),
        Err(_) => return false,
    }
    let until = js::now() + 120_000;
    while js::now() < until && !app.stopping.load(Ordering::SeqCst) {
        let probe = HttpReq::new("GET", format!("http://127.0.0.1:{}/", w.port)).timeout(Duration::from_secs(2));
        if app.run.http(&probe).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

/// `idleTimer`: Whisper stops after fifteen quiet minutes. One thread, latched, watching a
/// deadline every `warm` pushes back.
fn idle_timer(app: &App) {
    if app.svc.dictate.idle_running.swap(true, Ordering::SeqCst) {
        return;
    }
    let weak = app.weak();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let Some(app) = weak.upgrade() else { return };
            let st = &app.svc.dictate;
            let at = st.idle_at.load(Ordering::SeqCst);
            if app.stopping.load(Ordering::SeqCst) || at == 0 {
                st.idle_running.store(false, Ordering::SeqCst);
                return;
            }
            if js::now() >= at {
                stop(&app);
                st.idle_running.store(false, Ordering::SeqCst);
                return;
            }
        }
    });
}

/// `stop()`: whisper-server goes, and the idle timer with it.
pub fn stop(app: &App) {
    let st = &app.svc.dictate;
    st.idle_at.store(0, Ordering::SeqCst);
    if let Some(w) = st.whisper.lock().unwrap().take() {
        if let Some(c) = w.child.lock().unwrap().as_ref() {
            c.kill();
        }
    }
}

/// `spoken(json)`: a whisper-server answer as one phrase. Its segments can end in the middle of a
/// word; a segment that starts a new word starts with a space, so they are simply put together.
pub fn spoken(json: &Value) -> String {
    let parts: Vec<String> = match json.get("segments") {
        Some(Value::Array(a)) if !a.is_empty() => a.iter().map(|s| js::str_or_empty(s.get("text"))).collect(),
        _ => js::str_or_empty(json.get("text")).split('\n').map(String::from).collect(),
    };
    let joined = parts.join("");
    let mut out = String::new();
    let mut space = false;
    for c in joined.chars() {
        if js::is_js_space_pub(c) {
            space = true;
        } else {
            if space {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    unloop(js::trim(&out))
}

/// `unloop(text)`: a sentence Whisper got stuck on, said three or more times in a row, said once
/// (the last copy, whose punctuation leads into what follows). Twice is left alone.
pub fn unloop(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    unlooped(&words).into_iter().map(|i| words[i]).collect::<Vec<_>>().join(" ")
}

/// The words `unloop` keeps, by their place.
fn unlooped(all: &[&str]) -> Vec<usize> {
    let mut words: Vec<usize> = (0..all.len()).collect();
    let key = |w: &str| {
        let l = w.to_lowercase();
        l.trim_end_matches(['.', ',', ';', ':', '!', '?', '…', '"', '\'', '«', '»', ')']).to_string()
    };
    for n in 3..=40usize {
        let mut i: isize = 0;
        while (i as usize) + 3 * n <= words.len() {
            let iu = i as usize;
            let same = |words: &Vec<usize>, a: usize, b: usize| (0..n).all(|k| key(all[words[a + k]]) == key(all[words[b + k]]));
            let mut copies = 1;
            while iu + (copies + 1) * n <= words.len() && same(&words, iu, iu + copies * n) {
                copies += 1;
            }
            if copies >= 3 {
                words.drain(iu..iu + (copies - 1) * n);
                i = (i - 1).max(-1);
            }
            i += 1;
        }
    }
    words
}

// ── Speaking and pointing ────────────────────────────────────────────────────

/// A word, and when its end was said, in seconds from the start of the recording.
type Said = (String, f64);

/// The words of a whisper-server answer with their times: from its own `words`, which are pieces of
/// words, or, without them, spread over the segment by their length.
fn timed(json: &Value) -> Vec<Said> {
    let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64);
    let mut letters: Vec<(char, f64)> = Vec::new();
    for seg in json.get("segments").and_then(Value::as_array).into_iter().flatten() {
        let pieces = seg.get("words").and_then(Value::as_array).filter(|w| !w.is_empty());
        if let Some(pieces) = pieces {
            for p in pieces {
                let end = num(p, "end").unwrap_or(0.0);
                letters.extend(js::str_or_empty(p.get("word")).chars().map(|c| (c, end)));
            }
        } else {
            let text: Vec<char> = js::str_or_empty(seg.get("text")).chars().collect();
            let (start, end) = (num(seg, "start").unwrap_or(0.0), num(seg, "end").unwrap_or(0.0));
            let each = (end - start) / text.len().max(1) as f64;
            letters.extend(text.into_iter().enumerate().map(|(i, c)| (c, start + each * (i + 1) as f64)));
        }
    }
    let mut words: Vec<Said> = Vec::new();
    let mut open = false;
    for (c, at) in letters {
        if js::is_js_space_pub(c) {
            open = false;
        } else if open {
            let last = words.last_mut().unwrap();
            last.0.push(c);
            last.1 = at;
        } else {
            words.push((c.to_string(), at));
            open = true;
        }
    }
    words
}

/// The phrase with each number after the word that was being said when it was put: `marks` are the
/// numbers with their seconds from the start of the recording.
pub fn placed(words: &[Said], marks: &[(i64, f64)]) -> String {
    let all: Vec<&str> = words.iter().map(|(w, _)| w.as_str()).collect();
    let kept = unlooped(&all);
    let mut marks = marks.to_vec();
    marks.sort_by(|a, b| a.1.total_cmp(&b.1));
    // How many of the words kept come before each number.
    let after = |at: f64| -> usize {
        std::iter::once((0, at - SENTENCE))
            .chain(kept.iter().enumerate().map(|(i, w)| {
                let word = all[*w];
                let pause = if word.ends_with(['.', '?', '!', '…']) {
                    SENTENCE
                } else if word.ends_with([',', ';', ':']) {
                    PART
                } else {
                    0.0
                };
                (i + 1, (words[*w].1 - at).abs() - pause)
            }))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0, |(i, _)| i)
    };
    let places: Vec<(usize, i64)> = marks.iter().map(|(n, at)| (after(*at), *n)).collect();
    let mut out: Vec<String> = Vec::new();
    for i in 0..=kept.len() {
        out.extend(places.iter().filter(|(p, _)| *p == i).map(|(_, n)| format!("({n})")));
        if let Some(w) = kept.get(i) {
            out.push(all[*w].to_string());
        }
    }
    out.join(" ")
}

/// The numbers put during this phrase, taken out of the list: `from` is when the microphone opened,
/// `seconds` how long it stayed open.
fn marks_during(app: &App, body: &Value) -> Vec<(i64, f64)> {
    let (Some(from), Some(seconds)) = (body.get("from").and_then(Value::as_f64), body.get("seconds").and_then(Value::as_f64)) else {
        return vec![];
    };
    let mut list = app.svc.dictate.marks.lock().unwrap();
    let mut during = vec![];
    list.retain(|(n, at)| {
        let when = (*at as f64 - from) / 1000.0;
        let inside = (-0.5..=seconds + 0.5).contains(&when);
        if inside {
            during.push((*n, when.max(0.0)));
        }
        !inside
    });
    during
}

/// A number put on a picture, or taken off it. The answer says whether somebody is speaking.
fn mark(app: &App, body: &Value) -> Value {
    let state = &app.svc.dictate;
    let now = js::now();
    if let Some(n) = body.get("n").and_then(Value::as_i64).filter(|n| *n > 0) {
        let mut list = state.marks.lock().unwrap();
        list.retain(|(_, at)| now - at < LONGEST);
        let gone = body.get("gone") == Some(&Value::Bool(true));
        let fresh = body.get("fresh") != Some(&Value::Bool(false));
        if gone || fresh {
            list.retain(|(m, _)| *m != n);
        }
        if fresh && !gone {
            list.push((n, body.get("at").and_then(Value::as_i64).unwrap_or(now)));
        }
    }
    let (since, on) = *state.listening.lock().unwrap();
    json!({"listening": on && now - since < LONGEST})
}

/// Apple's engine hears in the helper: its words come here only to have the numbers put among them.
fn place(app: &App, body: &Value) -> Value {
    let marks = marks_during(app, body);
    if marks.is_empty() {
        return json!({"text": null});
    }
    json!({"text": placed(&timed(&json!({"segments": [{"words": body.get("words")}]})), &marks)})
}

/// `invented(text)`: what Whisper says over silence, on its own. Inside a real sentence it stays.
pub fn invented(text: &str) -> bool {
    let t = js::trim(text).to_lowercase();
    let only_marks = t.chars().all(|c| js::is_js_space_pub(c) || ".,!?…-".contains(c));
    let subtitles = t
        .strip_prefix("sottotitoli")
        .map(|rest| rest.chars().next().map(|c| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(true))
        .unwrap_or(false);
    INVENTED.contains(&t.as_str()) || t == PROMPT.to_lowercase() || only_marks || subtitles
}

/// `transcribeLive(body)`: one phrase of real dictation. Awaited, unlike the trial: the app waits
/// for the text to paste it. The recording is deleted once heard, whatever happened to it.
pub fn transcribe_live(app: &App, body: &Value, opts: Opts) -> Value {
    let wav = resolve(&js::str_or_empty(body.get("wav")));
    let name = wav.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let digits = name.strip_suffix(".wav").unwrap_or("");
    if wav.parent() != Some(live_dir(app).as_path())
        || digits.is_empty()
        || digits.len() > 16
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return json!({"error": "The recording must be in the folder k0 handed out."});
    }
    let started = js::now();
    let out = (|| -> Result<Value, String> {
        let marks = marks_during(app, body);
        if let Some(run) = &opts.run {
            return Ok(heard(&run(&wav)?, started, &marks));
        }
        let Some(w) = warm(app) else { return Ok(json!({"error": why_no_whisper(app)})) };
        if !w.wait_ready() {
            return Ok(json!({"error": "whisper-server did not start."}));
        }
        Ok(heard(&inference(app, &w, &wav, true, body["lang"].as_str())?, started, &marks))
    })()
    .unwrap_or_else(|e| json!({"error": e}));
    let _ = std::fs::remove_file(&wav);
    out
}

fn heard(json: &Value, started: i64, marks: &[(i64, f64)]) -> Value {
    let mut text = spoken(json);
    let inv = invented(&text);
    if !inv && !marks.is_empty() {
        let words = timed(json);
        // No times at all: the numbers after everything, rather than lost.
        text = if words.is_empty() { placed(&[(text, 0.0)], &marks.iter().map(|(n, _)| (*n, 1.0)).collect::<Vec<_>>()) } else { placed(&words, marks) };
    }
    let mut m = Map::new();
    m.insert("text".into(), if inv { String::new() } else { text.clone() }.into());
    if inv && !text.is_empty() {
        m.insert("dropped".into(), text.into());
    }
    let lang = [json.get("language"), json.get("lang")].into_iter().flatten().find(|v| !v.is_null()).cloned();
    m.insert("lang".into(), lang.unwrap_or("".into()));
    m.insert("ms".into(), json!(js::now() - started));
    Value::Object(m)
}

// ── The history ──────────────────────────────────────────────────────────────

/// `history()`: the last ten phrases, newest first.
pub fn history(app: &App) -> Vec<Value> {
    match std::fs::read_to_string(history_file(app)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(Value::Array(a)) => a.into_iter().take(HISTORY).collect(),
        _ => vec![],
    }
}

/// `remember(body)`: written before the paste is tried, so a paste that fails loses nothing.
pub fn remember(app: &App, body: &Value) -> Value {
    let text = slice16(js::trim(&js::str_or_empty(body.get("text"))), 20_000);
    if text.is_empty() {
        return json!({"error": "Nothing was said."});
    }
    let mut list = vec![json!({"text": text, "at": js::now()})];
    list.extend(history(app));
    list.truncate(HISTORY);
    let _ = std::fs::create_dir_all(dir(app));
    let v = Value::Array(list);
    let _ = std::fs::write(history_file(app), js::stringify(&v));
    v
}

// ── The switch ───────────────────────────────────────────────────────────────

/// `whyNotOn(engine)`: why dictation cannot be switched on with this engine; `None` if it can.
pub fn why_not_on(app: &App, engine: &str) -> Option<String> {
    if !ENGINES.contains(&engine) {
        return Some("Choose the engine first: try both on this page, then press the one you want to keep.".into());
    }
    if engine == "whisper" {
        return why_no_whisper(app);
    }
    None
}

/// `choose(engine)`: the verdict of the trial, kept in the settings file.
pub fn choose(app: &App, engine: &Value) -> Value {
    match engine.as_str().filter(|e| ENGINES.contains(e)) {
        Some(e) => {
            let mut patch = Map::new();
            patch.insert("dictationEngine".into(), e.into());
            app.settings.write(&patch).to_json()
        }
        None => json!({"error": format!("The engine is one of: {}.", ENGINES.join(", "))}),
    }
}

fn why_no_whisper(app: &App) -> Option<String> {
    if find_whisper(app).is_none() {
        return Some("whisper-server was not found. Install it with `brew install whisper-cpp`.".into());
    }
    if find_model(app).is_none() {
        return Some("The Whisper model is not on this Mac yet: download it from the trial page.".into());
    }
    None
}

// ── The model ────────────────────────────────────────────────────────────────

/// What `downloadModel` does before its first `await`: nothing when it runs already, `done` when a
/// model is on the Mac, otherwise `running`. True when the download itself is still to be done.
fn begin_download(app: &App) -> bool {
    let mut d = app.svc.dictate.download.lock().unwrap();
    if d.state == "running" {
        return false;
    }
    if find_model(app).is_some() {
        *d = Download { state: "done".into(), ..Default::default() };
        return false;
    }
    *d = Download { state: "running".into(), ..Default::default() };
    true
}

/// `downloadModel()`: fetches the model, once, and says how it went — it never fails. The one GET
/// to [`MODEL_URL`], with the fixed user-agent `k0-board`.
///
/// Through `curl`, spawned with `app.run`, rather than `app.run.http`: the model is 1.6 GB, and
/// the runner's HTTP answers in memory (and stops at 64 MB). curl writes `<model>.part`, whose
/// size is what has arrived; its headers file gives the length; `-w %{http_code}` the status.
pub fn download_model(app: &App) -> Download {
    if begin_download(app) {
        fetch_model(app);
    }
    app.svc.dictate.download.lock().unwrap().clone()
}

fn fetch_model(app: &App) {
    let target = model_dir(app).join(MODEL);
    let part = PathBuf::from(format!("{}.part", s(&target)));
    let headers = PathBuf::from(format!("{}.headers", s(&target)));
    let dl = &app.svc.dictate.download;
    let result = (|| -> Result<(), String> {
        std::fs::create_dir_all(model_dir(app)).map_err(|e| e.to_string())?;
        let curl = crate::services::run::which("curl", &["/usr/bin/curl"]).unwrap_or_else(|| "curl".into());
        let cmd = Cmd::new(curl).args([
            "-sS",
            "-L",
            "-o",
            &s(&part),
            "-D",
            &s(&headers),
            "-w",
            "%{http_code}",
            "-H",
            "user-agent: k0-board",
            MODEL_URL,
        ]);
        let child = app.run.spawn(&cmd, &SpawnOpts { capture: true, ..Default::default() })?;
        let out = loop {
            if let Some(o) = child.wait_timeout(Duration::from_millis(500)) {
                break o;
            }
            let mut d = dl.lock().unwrap();
            d.received = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            d.total = content_length(&headers);
            drop(d);
            if app.stopping.load(Ordering::SeqCst) {
                child.kill();
            }
        };
        let status = js::trim(&out.text()).to_string();
        {
            let mut d = dl.lock().unwrap();
            d.received = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            d.total = content_length(&headers);
        }
        if out.code != Some(0) || !status.starts_with('2') || status.len() != 3 {
            return Err(format!("The model's address answered {}.", if status.is_empty() { "0" } else { &status }));
        }
        std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&headers);
    let mut d = dl.lock().unwrap();
    match result {
        Ok(()) => d.state = "done".into(),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            d.state = "error".into();
            d.error = Some(e);
        }
    }
}

/// The `content-length` of the last answer curl wrote headers for (after redirects).
fn content_length(headers: &Path) -> u64 {
    let text = std::fs::read_to_string(headers).unwrap_or_default();
    let last = text.split("\r\n\r\n").filter(|b| !b.trim().is_empty()).last().unwrap_or("");
    last.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0)
}

// ── What the page reads ──────────────────────────────────────────────────────

/// `state()`.
pub fn state(app: &App) -> Value {
    let v = app.settings.read();
    let seen = app.svc.dictate.app.lock().unwrap().clone();
    let trials: Vec<Value> = with_trials(app, |l| l.iter().rev().cloned().map(Value::Object).collect());
    json!({
        "dictation": {
            "on": v.dictation,
            "engine": v.dictation_engine,
            "why": if v.dictation { None } else { why_not_on(app, &v.dictation_engine) },
        },
        "history": history(app),
        "app": {
            "seenAt": seen.seen_at,
            "accessibility": seen.accessibility,
            "microphone": seen.microphone,
            "apple": seen.apple,
            "alive": js::now() - seen.seen_at < ALIVE,
        },
        "whisper": {
            "binary": find_whisper(app),
            "model": find_model(app),
            "modelUrl": MODEL_URL,
            "download": app.svc.dictate.download.lock().unwrap().to_json(),
            "problem": why_no_whisper(app),
        },
        "trials": trials,
    })
}

// ── The routes ───────────────────────────────────────────────────────────────

fn did_not_start(e: String) -> Res {
    send(500, json!({"error": format!("k0 Dictate did not start: {}", js::trim(&e))}))
}

/// `dictateApi`: `/api/dictate/...`. The helper says hello and posts each phrase; the page reads
/// the lot and adds Wispr's answer.
pub fn api(app: &App, req: &Req, seg: &[&str]) -> Res {
    let what = seg.get(2).copied();
    let id = seg.get(3).copied();
    let extra = seg.get(4).copied();
    let m = req.method.as_str();
    let available = platform::can(app, "dictation");
    if what.is_none() && m == "GET" {
        let mut out = Map::new();
        out.insert("available".into(), available.into());
        out.insert("why".into(), json!(platform::why(app, "dictation")));
        if let Value::Object(s) = state(app) {
            out.extend(s);
        }
        return send(200, Value::Object(out));
    }
    if !available {
        let why = platform::why(app, "dictation").unwrap_or_else(|| "Dictation is not available on this machine.".into());
        return send(400, json!({"error": why}));
    }
    if what == Some("hello") && m == "POST" {
        return send(200, hello(app, &req.body()?));
    }
    if what == Some("trial") && id.is_none() && m == "POST" {
        let trial = add_trial(app, &req.body()?, Opts::default());
        return send(if trial.get("error").is_some() { 400 } else { 200 }, trial);
    }
    if what == Some("trial") && id.is_none() && m == "DELETE" {
        clear(app);
        return send(200, json!({"ok": true}));
    }
    if what == Some("trial") && id.is_some() && extra.is_none() && m == "POST" {
        return match update(app, id.unwrap(), &req.body()?) {
            Some(t) => send(200, t),
            None => send(404, json!({"error": "No such trial."})),
        };
    }
    if what == Some("trial") && id.is_some() && extra == Some("audio") && m == "GET" {
        let Some(file) = audio(app, id.unwrap()) else {
            return send(404, json!({"error": "No recording for that trial."}));
        };
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        return Ok(Reply::raw(
            200,
            vec![("content-type".into(), "audio/wav".into()), ("cache-control".into(), "no-store".into())],
            bytes,
        ));
    }
    // Not waited for: the page asks again every second and shows how far it has got.
    if what == Some("model") && m == "POST" {
        if begin_download(app) {
            let me = app.arc();
            std::thread::spawn(move || fetch_model(&me));
        }
        return send(200, state(app).get("whisper").cloned().unwrap_or(Value::Null));
    }
    // The verdict of the trial, and the switch it unlocks.
    if what == Some("engine") && m == "POST" {
        let body = body_obj(&req.body()?, "engine")?;
        let done = choose(app, body.get("engine").unwrap_or(&Value::Null));
        return if done.get("error").is_some() {
            send(400, done)
        } else {
            send(200, state(app).get("dictation").cloned().unwrap_or(Value::Null))
        };
    }
    if what == Some("switch") && m == "POST" {
        let body = body_obj(&req.body()?, "on")?;
        let on = body.get("on") == Some(&Value::Bool(true));
        let mut patch = Map::new();
        if on {
            if let Some(reason) = why_not_on(app, &app.settings.read().dictation_engine) {
                return send(400, json!({"error": reason}));
            }
            patch.insert("dictation".into(), true.into());
            app.settings.write(&patch);
            if let Err(e) = platform::dictate::enable(app) {
                return did_not_start(e);
            }
        } else {
            patch.insert("dictation".into(), false.into());
            app.settings.write(&patch);
            if let Err(e) = platform::dictate::disable(app) {
                return did_not_start(e);
            }
        }
        return send(200, state(app).get("dictation").cloned().unwrap_or(Value::Null));
    }
    // Speaking and pointing: the window says when a number was put on a picture, the helper when
    // somebody is speaking.
    if what == Some("marks") && m == "POST" {
        return send(200, mark(app, &req.body()?));
    }
    if what == Some("listening") && m == "POST" {
        let body = req.body()?;
        let at = body.get("at").and_then(Value::as_f64).map_or_else(js::now, |v| v as i64);
        let mut listening = app.svc.dictate.listening.lock().unwrap();
        // A key tapped sends two of these at once, and they can arrive the wrong way round.
        if at >= listening.0 {
            *listening = (at, body.get("on") == Some(&Value::Bool(true)));
        }
        return send(200, json!({"ok": true}));
    }
    if what == Some("place") && m == "POST" {
        return send(200, place(app, &req.body()?));
    }
    if what == Some("transcribe") && m == "POST" {
        let heard = transcribe_live(app, &req.body()?, Opts::default());
        return send(if heard.get("error").is_some() { 400 } else { 200 }, heard);
    }
    if what == Some("history") && m == "GET" {
        return send(200, Value::Array(history(app)));
    }
    if what == Some("history") && m == "POST" {
        let list = remember(app, &req.body()?);
        return send(if list.get("error").is_some() { 400 } else { 200 }, list);
    }
    if what == Some("app") && m == "POST" {
        return match platform::dictate::launch(app) {
            Ok(v) => send(200, v),
            Err(e) => did_not_start(e),
        };
    }
    send(404, json!({"error": "No such endpoint"}))
}
