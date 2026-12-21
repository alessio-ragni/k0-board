//! The dictation trial and k0 Dictate: `test/dictate.test.mjs` in Rust, plus the routes the helper
//! and the page call. A phrase never lands anywhere but the folders k0 hands out; what the app and
//! the page send is cut down to a text and a time; the model download is the only thing that
//! reaches outside and goes exactly where the page says; Whisper is asked on the loopback interface
//! and nowhere else. Every process and request goes to the `Fake` runner.

use k0_server::services::dictate::{self, Opts};
use k0_server::services::platform;
use k0_server::services::run::{Call, HttpResp, Output};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn wait_for(mut f: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !f() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn trial_of(app: &k0_server::App, id: &str) -> Value {
    dictate::state(app)["trials"].as_array().unwrap().iter().find(|t| t["id"] == id).cloned().unwrap_or(Value::Null)
}

fn ok(status: u16, body: Value) -> Option<Result<HttpResp, String>> {
    Some(Ok(HttpResp { status, headers: vec![], body: serde_json::to_vec(&body).unwrap() }))
}

fn arg_after(args: &[String], flag: &str) -> PathBuf {
    PathBuf::from(&args[args.iter().position(|a| a == flag).unwrap() + 1])
}

#[test]
fn the_dictation_trial() {
    let s = k0_server::testing::scratch("dictate");
    let app = &s.app;
    let home = s.home();
    // Nothing on this Mac is looked for in place of the stand-ins below.
    let bin = s.dir.join("bin");
    *app.svc.dictate.search.lock().unwrap() = Some(vec![bin.clone()]);

    // ── Where a phrase may be ──
    let dir = PathBuf::from(dictate::hello(app, &json!({"accessibility": true, "microphone": true, "apple": true}))["dir"].as_str().unwrap());
    assert_eq!(dir, s.dir.join("k0/dictate/trial"), "the app is told the trial folder inside k0 home");
    assert_eq!(dictate::state(app)["app"]["alive"], true, "after hello the app counts as alive");
    let w = |p: &Path| p.to_string_lossy().into_owned();
    assert!(dictate::add_trial(app, &json!({"id": "../x", "wav": w(&dir.join("x.wav"))}), Opts::default())["error"].is_string(), "a trial needs a numeric id");
    assert!(dictate::add_trial(app, &json!({"id": "1", "wav": w(&home.join("1.wav"))}), Opts::default())["error"].is_string(), "a recording outside the trial folder is refused");
    assert!(dictate::add_trial(app, &json!({"id": "1", "wav": w(&dir.join("2.wav"))}), Opts::default())["error"].is_string(), "a recording whose name is not its id is refused");
    assert!(dictate::add_trial(app, &json!({"id": "1", "wav": w(&dir.join("../trial/../1.wav"))}), Opts::default())["error"].is_string(), "nor a way out of it");

    // ── What comes back from the engines ──
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("100.wav"), "RIFF").unwrap();
    let heard = Arc::new(Mutex::new(vec![]));
    let h2 = heard.clone();
    let run: dictate::RunFn = Arc::new(move |f: &Path| {
        h2.lock().unwrap().push(f.to_path_buf());
        Ok(json!({"text": "  ciao mondo  ", "lang": "it"}))
    });
    let released = k0_core::js::now() - 500;
    let trial = dictate::add_trial(
        app,
        &json!({"id": "100", "releasedAt": released, "durationMs": 1234.4, "wav": w(&dir.join("100.wav"))}),
        Opts { run: Some(run) },
    );
    wait_for(|| !trial_of(app, "100")["whisper"].is_null());
    let t = trial_of(app, "100");
    assert_eq!(heard.lock().unwrap()[0], dir.join("100.wav"), "Whisper is handed the recording itself");
    assert_eq!(t["whisper"]["text"], "ciao mondo", "the text is trimmed");
    assert!(t["whisper"]["ms"].as_f64().unwrap() >= 500.0, "the time is counted from letting go");
    assert_eq!(t["whisper"]["lang"], "it", "the language is kept");
    assert_eq!(trial["durationMs"], 1234, "the length of the phrase is whole milliseconds");
    let again = dictate::add_trial(app, &json!({"id": "100", "wav": w(&dir.join("100.wav"))}), Opts::default());
    assert_eq!(again, t, "the same phrase twice is one trial");

    let candidates = json!([{"lang": "en-US", "text": "chow"}]);
    dictate::update(app, "100", &json!({"apple": {"text": "x".repeat(6000), "ms": 812.7, "lang": "it-IT", "candidates": candidates}}));
    let t = trial_of(app, "100");
    assert_eq!(t["apple"]["text"].as_str().unwrap().len(), 5000, "a text is cut to 5000 characters");
    assert_eq!(t["apple"]["ms"], 813, "a time is whole milliseconds");
    assert_eq!(t["apple"]["candidates"][0]["text"], "chow", "what the other language heard is kept");
    let t = dictate::update(app, "100", &json!({"wispr": {"text": "Ciao mondo.", "ms": -4, "extra": "ignored"}})).unwrap();
    assert_eq!(t["wispr"]["ms"], 0, "a negative time becomes zero");
    assert!(t["wispr"].get("extra").is_none(), "fields nobody asked for are dropped");
    assert_eq!(dictate::update(app, "999", &json!({"wispr": {"text": "x"}})), None, "an unknown trial is not updated");
    assert_eq!(dictate::audio(app, "100"), Some(dir.join("100.wav")), "its recording can be played back");
    assert_eq!(dictate::audio(app, "999"), None, "an unknown trial has no recording");
    assert!(s.dir.join("k0/dictate/trials.json").exists(), "the trials are written to k0 home, not the database");
    assert_eq!(dictate::state(app)["trials"][0]["id"], "100", "the newest comes first");

    // ── Whisper, on the loopback interface ──
    std::fs::create_dir_all(&bin).unwrap();
    let server = bin.join("whisper-server");
    std::fs::write(&server, "#!/bin/sh\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cached = home.join(".cache/whisper-models/ggml-large-v3-turbo.bin");
    std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
    std::fs::write(&cached, "model").unwrap();
    assert_eq!(dictate::find_model(app), Some(w(&cached)), "a model already on the Mac is used, not downloaded again");
    assert_eq!(dictate::find_whisper(app), Some(w(&server)), "whisper-server is found where it was looked for");

    s.fake.on_http(|r| {
        if r.url.ends_with("/inference") {
            ok(200, json!({"text": "hello there", "language": "en"}))
        } else if r.url.starts_with("http://127.0.0.1:") {
            ok(404, json!({}))
        } else {
            None
        }
    });
    std::fs::write(dir.join("200.wav"), "RIFF").unwrap();
    dictate::add_trial(app, &json!({"id": "200", "releasedAt": k0_core::js::now(), "wav": w(&dir.join("200.wav"))}), Opts::default());
    wait_for(|| !trial_of(app, "200")["whisper"].is_null());
    assert_eq!(trial_of(app, "200")["whisper"]["text"], "hello there", "Whisper answers through whisper-server");
    let asked: Vec<String> = s.fake.calls().iter().filter_map(|c| if let Call::Http(r) = c { Some(r.url.clone()) } else { None }).collect();
    assert!(!asked.is_empty() && asked.iter().all(|u| u.starts_with("http://127.0.0.1:")), "every request stays on 127.0.0.1");
    assert!(asked.iter().any(|u| u.ends_with("/inference")), "the phrase goes to /inference");
    let spawned = s.fake.calls().into_iter().find_map(|c| if let Call::Spawn(c, _) = c { Some(c) } else { None }).unwrap();
    assert_eq!(spawned.program, w(&server));
    assert_eq!(spawned.args[..4], ["-m".to_string(), w(&cached), "--host".into(), "127.0.0.1".into()], "with the model, on the loopback address");
    dictate::stop(app);

    // Found, and gone before it could be started: a phrase with an error, not a crash.
    let p = w(&server);
    let gone = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let g2 = gone.clone();
    s.fake.on_run(move |c| {
        (c.program == p && g2.load(std::sync::atomic::Ordering::SeqCst)).then(|| Output { error: Some(format!("spawn {} ENOENT", c.program)), ..Default::default() })
    });
    std::fs::write(dir.join("201.wav"), "RIFF").unwrap();
    dictate::add_trial(app, &json!({"id": "201", "releasedAt": k0_core::js::now(), "wav": w(&dir.join("201.wav"))}), Opts::default());
    wait_for(|| !trial_of(app, "201")["whisper"].is_null());
    assert_eq!(trial_of(app, "201")["whisper"]["error"], "whisper-server did not start.");
    dictate::stop(app);
    gone.store(false, std::sync::atomic::Ordering::SeqCst);

    // ── The model, the one download ──
    let model = s.dir.join("k0/dictate/models/ggml-large-v3-turbo.bin");
    std::fs::remove_dir_all(home.join(".cache")).unwrap();
    let answer_with = Arc::new(Mutex::new(("404", None::<&str>)));
    let a2 = answer_with.clone();
    s.fake.on_run(move |c| {
        if !c.program.ends_with("curl") {
            return None;
        }
        let (status, body) = *a2.lock().unwrap();
        if let Some(b) = body {
            std::fs::write(arg_after(&c.args, "-o"), b).unwrap();
            std::fs::write(arg_after(&c.args, "-D"), format!("HTTP/2 200\r\ncontent-length: {}\r\n\r\n", b.len())).unwrap();
        }
        Some(Output::success(status))
    });
    let failed = dictate::download_model(app);
    assert_eq!(failed.state, "error", "a failed download says so");
    assert_eq!(failed.error.as_deref(), Some("The model's address answered 404."));
    assert!(!PathBuf::from(format!("{}.part", w(&model))).exists(), "and leaves nothing half-written");
    let curls: Vec<Vec<String>> = s.fake.calls().iter().filter_map(|c| match c {
        Call::Spawn(c, _) if c.program.ends_with("curl") => Some(c.args.clone()),
        _ => None,
    }).collect();
    assert_eq!(curls.len(), 1);
    assert_eq!(curls[0].last().unwrap(), dictate::MODEL_URL, "it asked the address the page shows, and only that");
    assert!(curls[0].iter().any(|a| a == "user-agent: k0-board"));
    *answer_with.lock().unwrap() = ("200", Some("the model"));
    let done = dictate::download_model(app);
    assert_eq!(done.state, "done", "a good download is done");
    assert_eq!((done.received, done.total), (9, 9), "it counts what arrived");
    assert_eq!(std::fs::read_to_string(&model).unwrap(), "the model", "the model lands in k0 home");
    *answer_with.lock().unwrap() = ("404", None);
    assert_eq!(dictate::download_model(app).state, "done", "it is not downloaded a second time");

    // ── The verdict and the switch ──
    assert!(!app.settings.read().dictation, "dictation starts off");
    assert_eq!(app.settings.read().dictation_engine, "", "no engine is chosen to begin with");
    assert_eq!(dictate::hello(app, &json!({}))["mode"], "trial", "the app is told to be the trial");
    assert!(dictate::why_not_on(app, "").is_some(), "without an engine it cannot be switched on, and says why");
    assert!(dictate::choose(app, &json!("siri"))["error"].is_string(), "an engine nobody offered is refused");
    dictate::choose(app, &json!("apple"));
    assert_eq!(app.settings.read().dictation_engine, "apple", "the verdict is kept in the settings file");
    assert_eq!(dictate::why_not_on(app, "apple"), None, "Apple can be switched on with nothing else to fetch");
    let mut on = serde_json::Map::new();
    on.insert("dictation".into(), true.into());
    app.settings.write(&on);
    let told = dictate::hello(app, &json!({}));
    assert_eq!(told["mode"], "dictate", "with the switch on the app is told to dictate");
    assert_eq!(told["engine"], "apple", "and which engine to use");
    assert_eq!(told["liveDir"], w(&s.dir.join("k0/dictate/live")), "and where its recordings go");
    assert_eq!(dictate::state(app)["dictation"]["on"], true, "the page sees it on");
    on.insert("dictation".into(), false.into());
    app.settings.write(&on);
    dictate::stop(app);

    // ── A phrase of real dictation ──
    let live = s.dir.join("k0/dictate/live");
    std::fs::create_dir_all(&live).unwrap();
    assert!(dictate::transcribe_live(app, &json!({"wav": w(&home.join("1.wav"))}), Opts::default())["error"].is_string(), "a recording outside the live folder is refused");
    let phrase = live.join("300.wav");
    std::fs::write(&phrase, "RIFF").unwrap();
    let run: dictate::RunFn = Arc::new(|_: &Path| Ok(json!({"text": "ciao", "lang": "it"})));
    let got = dictate::transcribe_live(app, &json!({"wav": w(&phrase)}), Opts { run: Some(run) });
    assert_eq!(got["text"], "ciao", "Whisper gives back the text");
    assert!(!phrase.exists(), "and the recording is gone once heard");
    let silent = live.join("301.wav");
    std::fs::write(&silent, "RIFF").unwrap();
    let run: dictate::RunFn = Arc::new(|_: &Path| Ok(json!({"text": " Thank you."})));
    let got = dictate::transcribe_live(app, &json!({"wav": w(&silent)}), Opts { run: Some(run) });
    assert_eq!(got["text"], "", "an invented phrase comes back empty, so nothing is pasted");
    assert_eq!(got["dropped"], "Thank you.", "and says what was thrown away");
    // Through whisper-server, with the prompt.
    std::fs::write(&silent, "RIFF").unwrap();
    let got = dictate::transcribe_live(app, &json!({"wav": w(&silent)}), Opts::default());
    assert_eq!(got["text"], "hello there");
    assert_eq!(got["lang"], "en");
    let form = s.fake.calls().iter().rev().find_map(|c| match c {
        Call::Http(r) if r.url.ends_with("/inference") => Some(String::from_utf8_lossy(r.body.as_ref().unwrap()).into_owned()),
        _ => None,
    }).unwrap();
    assert!(form.contains("name=\"prompt\"\r\n\r\nAllora, facciamo il deploy"), "the Italian nudge goes with a live phrase");
    dictate::stop(app);

    // ── The last ten ──
    assert!(dictate::remember(app, &json!({"text": "   "}))["error"].is_string(), "nothing said, nothing kept");
    for i in 1..=12 {
        dictate::remember(app, &json!({"text": format!("phrase {i}")}));
    }
    let h = dictate::history(app);
    assert_eq!(h.len(), dictate::HISTORY, "only ten are kept");
    assert_eq!(h[0]["text"], "phrase 12", "the newest comes first");
    assert!(!h.iter().any(|x| x["text"] == "phrase 2"), "the oldest have gone");
    assert!(s.dir.join("k0/dictate/history.json").exists(), "they live in k0 home, not the database");
    assert_eq!(dictate::state(app)["history"].as_array().unwrap().len(), 10, "the page has them too");

    // ── Clearing up, and what each platform says ──
    dictate::clear(app);
    assert!(dictate::state(app)["trials"].as_array().unwrap().is_empty(), "throwing away empties the list");
    assert!(!dir.exists(), "and removes the recordings");
    let caps = platform::capabilities(app);
    assert!(caps["dictation"].is_boolean(), "dictation is a yes or a no");
    assert!(caps["dictation"] == true || platform::why(app, "dictation").is_some(), "where it is a no, the board is told why");

    // Nothing outside the machine was ever asked but the model's address, through curl.
    for c in s.fake.calls() {
        match c {
            Call::Http(r) => assert!(r.url.starts_with("http://127.0.0.1:"), "{}", r.url),
            Call::Run(c) | Call::Spawn(c, _) => assert!(c.program == w(&server) || c.program.ends_with("curl"), "{}", c.line()),
            Call::Signal(..) => {}
        }
    }
}

#[test]
fn spoken_text() {
    assert_eq!(dictate::spoken(&json!({"text": "si mu\noveva e l'\nultima\n volta"})), "si muoveva e l'ultima volta", "a word cut between two segments is put back together");
    assert_eq!(dictate::spoken(&json!({"text": "x", "segments": [{"text": " Ciao,"}, {"text": " come va"}]})), "Ciao, come va", "the segments win over the text");
    assert_eq!(dictate::spoken(&json!({})), "", "nothing heard is an empty phrase");
}

/// A whisper-server answer with its pieces of words and their times, as one really came back.
fn pointed_at() -> Value {
    json!({"language": "it", "segments": [
        {"text": " Questo header?", "start": 0.0, "end": 0.6, "words": [
            {"word": " Questo", "start": 0.04, "end": 0.13}, {"word": " header", "start": 0.25, "end": 0.48}, {"word": "?", "start": 0.48, "end": 0.6}]},
        {"text": " Lo voglio più basso, e qui?", "start": 0.6, "end": 3.12, "words": [
            {"word": " Lo", "start": 0.64, "end": 0.73}, {"word": " vog", "start": 0.85, "end": 1.1}, {"word": "lio", "start": 1.1, "end": 1.24},
            {"word": " più", "start": 1.24, "end": 1.81}, {"word": " bas", "start": 2.05, "end": 2.11}, {"word": "so", "start": 2.11, "end": 2.31},
            {"word": ",", "start": 2.31, "end": 2.47}, {"word": " e", "start": 2.57, "end": 2.64}, {"word": " qui", "start": 2.64, "end": 2.88},
            {"word": "?", "start": 2.88, "end": 3.12}]},
        {"text": " Lascia solo l'icona.", "start": 3.12, "end": 4.41}]})
}

#[test]
fn speaking_and_pointing() {
    let s = k0_server::testing::scratch("dictate-marks");
    let app = &s.app;
    let live = s.dir.join("k0/dictate/live");
    std::fs::create_dir_all(&live).unwrap();
    let from = k0_core::js::now() - 5000;
    let mark = |body: Value| s.call("POST", "/api/dictate/marks", Some(body));
    let phrase = |from: Option<i64>| {
        let wav = live.join("400.wav");
        std::fs::write(&wav, "RIFF").unwrap();
        let mut body = json!({"wav": wav.to_string_lossy()});
        if let Some(from) = from {
            body["from"] = from.into();
            body["seconds"] = 4.5.into();
        }
        let run: dictate::RunFn = Arc::new(|_: &Path| Ok(pointed_at()));
        dictate::transcribe_live(app, &body, Opts { run: Some(run) })["text"].as_str().unwrap().to_string()
    };
    let plain = "Questo header? Lo voglio più basso, e qui? Lascia solo l'icona.";
    assert_eq!(phrase(Some(from)), plain, "nothing pointed at: the text as ever");

    // ── Whether somebody is speaking ──
    assert_eq!(mark(json!({"n": 1, "at": from + 1000})), (200, json!({"listening": false})));
    let listen = |on: bool, at: i64| s.call("POST", "/api/dictate/listening", Some(json!({"on": on, "at": at})));
    listen(true, from);
    assert_eq!(mark(json!({"n": 2, "at": from + 2950})).1["listening"], true);
    listen(false, from + 20);
    listen(true, from + 10);
    assert_eq!(mark(json!({"n": 2, "at": from + 2950})).1["listening"], false, "told in the wrong order, the last thing that happened counts");

    // ── The numbers among the words ──
    mark(json!({"n": 3, "at": from + 2960}));
    mark(json!({"n": 4, "at": from + 4400}));
    mark(json!({"n": 5, "at": from + 3000}));
    mark(json!({"n": 5, "gone": true}));
    mark(json!({"n": 6, "at": from - 3000}));
    mark(json!({"n": 7, "at": from}));
    mark(json!({"n": 4, "at": from + 100, "fresh": false}));
    assert_eq!(
        phrase(Some(from)),
        "(7) Questo header? (1) Lo voglio più basso, e qui? (2) (3) Lascia solo l'icona. (4)",
        "in the pause, two at once, at both ends; not the one taken away, nor the one put before speaking"
    );
    assert_eq!(phrase(Some(from)), plain, "each number is written once");
    mark(json!({"n": 8, "at": from + 1000}));
    assert_eq!(phrase(None), plain, "a helper that does not say when: the text as ever");

    // ── A sentence Whisper got stuck on takes no number away ──
    let many: Vec<(String, f64)> = (0..5).flat_map(|i| ["go", "right", "there."].iter().enumerate().map(move |(k, w)| (w.to_string(), (i * 3 + k + 1) as f64))).collect();
    assert_eq!(dictate::placed(&many, &[(1, 2.1), (2, 14.9)]), "(1) go right there. (2)");

    // ── Apple's engine: its words come to have the numbers put among them ──
    let words = json!([{"word": "Questo ", "end": 0.4}, {"word": "header ", "end": 1.0}, {"word": "più basso", "end": 2.0}]);
    let place = |from: i64| s.call("POST", "/api/dictate/place", Some(json!({"words": words, "from": from, "seconds": 2.5})));
    assert_eq!(place(from), (200, json!({"text": "Questo header (8) più basso"})));
    assert_eq!(place(from), (200, json!({"text": null})), "no number: the helper keeps its own text");
}

#[test]
fn a_sentence_whisper_got_stuck_on() {
    let lp = "So you need to do each time a different way.";
    let many = vec![lp; 50].join(" ");
    assert_eq!(
        dictate::unloop(&format!("It will break something. {many} So once again, I would love to.")),
        format!("It will break something. {lp} So once again, I would love to."),
        "fifty copies in a row become one, and what is around them stays"
    );
    assert_eq!(dictate::unloop(&format!("{lp} {lp}")), format!("{lp} {lp}"), "a sentence said twice is left alone");
    assert_eq!(dictate::unloop("go on and on, Go on and on go on and on. done"), "go on and on. done", "copies that differ in case or stop still count");
    assert_eq!(dictate::unloop("Allora, facciamo il deploy e poi la review."), "Allora, facciamo il deploy e poi la review.", "ordinary text is untouched");
    assert_eq!(dictate::unloop("no no no, ho detto"), "no no no, ho detto", "a short word repeated is not a loop");
    let mut segs = vec![json!({"text": " Ciao."})];
    segs.extend(std::iter::repeat_n(json!({"text": " Questa frase si ripete."}), 5));
    segs.push(json!({"text": " Fine."}));
    assert_eq!(dictate::spoken(&json!({"segments": segs})), "Ciao. Questa frase si ripete. Fine.", "the loop is undone across segments too");
}

#[test]
fn what_whisper_invents_over_silence() {
    assert!(dictate::invented("Thank you."), "\"Thank you.\" on its own is invented");
    assert!(dictate::invented("."), "so is a lone full stop");
    assert!(dictate::invented("Sottotitoli creati dalla comunità Amara.org"), "and the subtitle credits");
    assert!(dictate::invented(dictate::PROMPT), "and the prompt read back");
    assert!(!dictate::invented("Thank you for the review, ship it."), "a real sentence with thanks in it is not");
    assert!(!dictate::invented("Allora."), "nor is a word somebody said");
}

#[test]
fn the_routes_the_helper_and_the_page_call() {
    let s = k0_server::testing::scratch("dictate-routes");
    let app = &s.app;
    *app.svc.dictate.search.lock().unwrap() = Some(vec![]);
    let (code, st) = s.call("GET", "/api/dictate", None);
    assert_eq!(code, 200);
    let keys: Vec<&str> = st.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["available", "why", "dictation", "history", "app", "whisper", "trials"], "Node's shape, in Node's order");
    assert_eq!(st["whisper"]["problem"], "whisper-server was not found. Install it with `brew install whisper-cpp`.");
    if st["available"] != true {
        let (code, body) = s.call("POST", "/api/dictate/hello", Some(json!({})));
        assert_eq!((code, body["error"].is_string()), (400, true), "where dictation cannot be, every other route says why");
        return;
    }
    let (code, hi) = s.call("POST", "/api/dictate/hello", Some(json!({"microphone": true})));
    assert_eq!((code, hi["mode"].clone()), (200, json!("trial")));
    let dir = PathBuf::from(hi["dir"].as_str().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("7.wav"), "RIFF").unwrap();
    let (code, t) = s.call("POST", "/api/dictate/trial", Some(json!({"id": 7, "wav": dir.join("7.wav")})));
    assert_eq!((code, t["id"].clone()), (200, json!("7")));
    assert_eq!(s.call("POST", "/api/dictate/trial", Some(json!({"id": "x"}))).0, 400);
    let (code, t) = s.call("POST", "/api/dictate/trial/7", Some(json!({"wispr": {"text": "hi", "ms": 3}})));
    assert_eq!((code, t["wispr"]["text"].clone()), (200, json!("hi")));
    assert_eq!(s.call("POST", "/api/dictate/trial/8", Some(json!({}))), (404, json!({"error": "No such trial."})));
    assert_eq!(s.call("GET", "/api/dictate/trial/7/audio", None), (200, json!("RIFF")));
    assert_eq!(s.call("GET", "/api/dictate/trial/8/audio", None), (404, json!({"error": "No recording for that trial."})));
    assert_eq!(s.call("DELETE", "/api/dictate/trial", None), (200, json!({"ok": true})));

    let (code, body) = s.call("POST", "/api/dictate/switch", Some(json!({"on": true})));
    assert_eq!((code, body["error"].as_str().unwrap()), (400, "Choose the engine first: try both on this page, then press the one you want to keep."));
    assert_eq!(s.call("POST", "/api/dictate/engine", Some(json!({"engine": "siri"}))), (400, json!({"error": "The engine is one of: apple, whisper."})));
    assert_eq!(s.call("POST", "/api/dictate/engine", Some(json!({"engine": "apple"}))), (200, json!({"on": false, "engine": "apple", "why": null})));
    assert_eq!(s.call("POST", "/api/dictate/switch", Some(json!({"on": true}))), (200, json!({"on": true, "engine": "apple", "why": null})));
    assert!(app.settings.read().dictation, "the switch is the setting; the k0 app registers the helper");
    assert_eq!(s.call("POST", "/api/dictate/switch", Some(json!({"on": false}))).1["on"], false);
    assert_eq!(s.call("POST", "/api/dictate/engine", Some(json!({"engine": "whisper"}))).0, 200);
    let (code, body) = s.call("POST", "/api/dictate/switch", Some(json!({"on": true})));
    assert_eq!((code, body["error"].as_str().unwrap()), (400, "whisper-server was not found. Install it with `brew install whisper-cpp`."));

    assert_eq!(s.call("POST", "/api/dictate/history", Some(json!({"text": " "}))), (400, json!({"error": "Nothing was said."})));
    let (code, list) = s.call("POST", "/api/dictate/history", Some(json!({"text": "uno"})));
    assert_eq!((code, list[0]["text"].clone()), (200, json!("uno")));
    assert_eq!(s.call("GET", "/api/dictate/history", None).1.as_array().unwrap().len(), 1);
    let (code, heard) = s.call("POST", "/api/dictate/transcribe", Some(json!({"wav": "/tmp/1.wav"})));
    assert_eq!((code, heard["error"].as_str().unwrap()), (400, "The recording must be in the folder k0 handed out."));
    let (code, w) = s.call("POST", "/api/dictate/model", None);
    assert_eq!(code, 200);
    assert_eq!(w["modelUrl"], dictate::MODEL_URL);
    let (code, launched) = s.call("POST", "/api/dictate/app", None);
    let keys: Vec<&str> = launched.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!((code, keys), (200, vec!["app"]), "Node's {{app}}, nothing started");
    assert_eq!(s.call("GET", "/api/dictate/nope", None), (404, json!({"error": "No such endpoint"})));
    wait_for(|| dictate::state(app)["whisper"]["download"]["state"] != "running");
    assert!(
        s.fake.calls().iter().all(|c| matches!(c, Call::Spawn(c, _) if c.program.ends_with("curl"))),
        "nothing but the (fake) download was started: no launchctl, no open"
    );
}
