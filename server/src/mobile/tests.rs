use super::*;
use crate::services::run::Output;
use crate::testing::{Scratch, scratch};
use k0_core::db::NewStory;

const HERE: &str = "https://mac.tail1.ts.net";

fn device() -> Device {
    let devices = devices::Devices::default();
    let file = crate::testing::temp_dir("mobile-device").join("mobile.json");
    let (code, _) = devices.new_code(0);
    devices.pair(&file, &code, "iPhone", "iphone", 1).unwrap().1
}

fn ask(s: &Scratch, method: &str, path: &str, body: Value) -> (u16, Value) {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let asked = Asked {
        method: method.into(),
        path: path.into(),
        query: http::parse_query(query),
        body: body.to_string().into_bytes(),
        device: device(),
    };
    let r = answer(&s.app, &asked).unwrap();
    (r.code, serde_json::from_slice(&r.body).unwrap())
}

fn story(s: &Scratch, session: &str) -> i64 {
    let repo = s.repo("shop");
    let db = s.app.db.lock().unwrap();
    let made = db.create_story(NewStory { title: "Refunds".into(), project_path: repo, ..Default::default() }).unwrap();
    let id = js::i(&made, "id").unwrap();
    db.attach_session(id, session, None).unwrap();
    id
}

#[test]
fn only_this_address_and_its_own_pages() {
    assert!(at_the_door(HERE, Some("mac.tail1.ts.net"), None));
    assert!(at_the_door(HERE, Some("mac.tail1.ts.net"), Some(HERE)));
    assert!(!at_the_door(HERE, Some("mac.tail1.ts.net"), Some("https://evil.com")));
    assert!(!at_the_door(HERE, Some("mac.tail1.ts.net"), Some("http://mac.tail1.ts.net")));
    assert!(!at_the_door(HERE, Some("127.0.0.1:4320"), None));
    assert!(!at_the_door(HERE, Some("mac.tail1.ts.net.evil.com"), None));
    assert!(!at_the_door(HERE, None, None));
}

#[test]
fn what_a_device_shows() {
    assert_eq!(secret(Some("Bearer abc"), None), "abc");
    assert_eq!(secret(None, Some("a=1; k0=xyz")), "xyz");
    assert_eq!(secret(Some("Basic abc"), None), "");
    assert_eq!(secret(None, None), "");
}

#[test]
fn what_the_first_door_does_the_second_does_not() {
    let s = scratch("mobile-routes");
    for (method, path) in [
        ("GET", "/api/board"),
        ("GET", "/api/cloud"),
        ("GET", "/api/file"),
        ("GET", "/api/mobile"),
        ("POST", "/api/mobile/code"),
        ("POST", "/api/mode"),
        ("POST", "/api/backlog/story"),
        ("DELETE", "/api/story/1"),
        ("PATCH", "/api/story/1"),
        ("GET", "/api/desk/next"),
    ] {
        assert_eq!(ask(&s, method, path, json!({})).0, 404, "{method} {path}");
    }
}

#[test]
fn a_device_speaks_to_the_sessions_of_the_board_and_to_no_other() {
    let s = scratch("mobile-tell");
    let say = json!({"op": {"op": "say", "text": "go"}});
    assert_eq!(ask(&s, "POST", "/api/session/nobody/send", say.clone()).0, 404);
    assert_eq!(ask(&s, "GET", "/api/session/nobody/history", json!({})).0, 404);
    story(&s, "s1");
    let (code, said) = ask(&s, "POST", "/api/session/s1/send", say);
    assert_eq!((code, said["error"].as_str()), (503, Some("k0 is not open on this computer")));
    assert_eq!(ask(&s, "POST", "/api/session/s1/send", json!({"op": {"op": "format"}})).0, 400);
    assert_eq!(ask(&s, "POST", "/api/session/s1/send", json!({"op": {"op": "say", "text": " "}})).0, 400);
    let (code, past) = ask(&s, "GET", "/api/session/s1/history", json!({}));
    assert_eq!((code, &past["lines"]), (200, &json!([])));
}

#[test]
fn where_a_session_works_is_k0_s_to_say() {
    let s = scratch("mobile-where");
    story(&s, "s1");
    let _ = s.app.desk.next(Some("0")); // the k0 app has spoken: it is there
    let app = s.app.clone();
    let hears = std::thread::spawn(move || {
        let order = app.desk.next(Some("5000")).remove(0);
        app.desk.answer(&json!({"id": order["id"], "ok": true}));
        order
    });
    let op = json!({"op": "say", "text": "go", "pictures": [{"media_type": "image/png", "data": "AAAA"}]});
    let (code, _) = ask(&s, "POST", "/api/session/s1/send", json!({"op": op, "cwd": "/etc", "name": "x"}));
    let order = hears.join().unwrap();
    assert_eq!(code, 200);
    assert!(order["cwd"].as_str().unwrap().ends_with("/shop"), "{order}");
    assert_eq!(order["op"]["pictures"], json!([]), "no pictures in the first version");
}

#[test]
fn the_branch_claude_works_on_and_not_the_folder_s() {
    let s = scratch("mobile-branch");
    story(&s, "s1");
    let repo = s.repo("shop");
    let copy = format!("{repo}-refunds");
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(args).status().unwrap().success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "one"]);
    git(&["worktree", "add", "-q", "-b", "refunds", &copy]);
    let file = watcher::transcript_path(&s.app, &repo, "s1");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let wrote = |path: String| {
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "1", "name": "Write", "input": {"file_path": path}}]}}).to_string()
    };
    std::fs::write(&file, wrote(format!("{copy}/a.ts")) + "\n").unwrap();
    let branch = || ask(&s, "GET", "/api/home", json!({})).1["stories"][0]["git"]["branch"].clone();
    assert_eq!(branch(), "refunds");
    std::fs::write(&file, format!("{}\n{}\n", wrote(format!("{copy}/a.ts")), wrote(format!("{repo}/a.ts")))).unwrap();
    assert_eq!(branch(), "main", "it writes in the repository again");
}

#[test]
fn the_first_screen_and_a_story_made_from_it() {
    let s = scratch("mobile-home");
    story(&s, "s1");
    let (_, home) = ask(&s, "GET", "/api/home", json!({}));
    assert_eq!(home["stories"][0]["title"], "Refunds");
    assert_eq!(home["stories"][0]["repo"], "shop");
    let stamp = home["stamp"].as_str().unwrap();
    assert_eq!(ask(&s, "GET", &format!("/api/home?since={stamp}"), json!({})).1["same"], true);
    let repo = s.repo("shop");
    assert_eq!(ask(&s, "POST", "/api/story", json!({"title": "", "repo_path": repo})).0, 400);
    let (code, made) = ask(&s, "POST", "/api/story", json!({"title": "Fix the footer", "text": "It is cut.", "repo_path": repo}));
    assert_eq!((code, made["title"].as_str()), (200, Some("Fix-The-Footer")));
    let id = made["id"].as_i64().unwrap();
    assert_eq!(ask(&s, "POST", &format!("/api/story/{id}/start"), json!({"command": "rm -rf"})).0, 400);
}

#[test]
fn tailscale_is_asked_and_never_overridden() {
    let name = "mac.tail1.ts.net";
    let ours = "http://127.0.0.1:4320";
    assert_eq!(free_https(&Value::Null, name, ours), Some(443));
    let page = |proxy: &str| json!({"TCP": {"443": {"HTTPS": true}}, "Web": {"mac.tail1.ts.net:443": {"Handlers": {"/": {"Proxy": proxy}}}}});
    assert_eq!(free_https(&page(ours), name, ours), Some(443));
    assert_eq!(free_https(&page("http://127.0.0.1:3000"), name, ours), Some(8443));

    let s = scratch("mobile-tailscale");
    s.fake.on_run(|c| {
        c.line().contains("status --json").then(|| Output {
            code: Some(0),
            stdout: json!({"BackendState": "Running", "Self": {"DNSName": "mac.tail1.ts.net."}, "CertDomains": null}).to_string().into_bytes(),
            ..Default::default()
        })
    });
    assert!(name_here(&s.app).unwrap_err().contains("HTTPS Certificates"));
}

#[test]
fn hidden_until_the_file_says_so() {
    let s = scratch("mobile-hidden");
    assert_eq!(s.call("GET", "/api/mobile", None).1["shown"], false);
    std::fs::write(&s.app.settings.path, "{\"mobile\": false}").unwrap();
    s.app.settings.write(&Map::new());
    let (_, state) = s.call("GET", "/api/mobile", None);
    assert_eq!((&state["shown"], &state["on"]), (&json!(true), &json!(false)));
    assert_eq!(s.call("POST", "/api/mobile/code", Some(json!({}))).0, 409, "no code while it is off");
}

#[test]
fn a_recording_is_a_wav_and_a_tap_is_nothing() {
    let w = voice::wave(&[1, 2, 3, 4, 5]);
    assert_eq!((&w[..4], &w[8..12], w.len()), (&b"RIFF"[..], &b"WAVE"[..], 48));
    assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 4);
}

#[test]
fn a_recording_sent_again_is_kept_once_and_a_gap_is_asked_for() {
    let s = scratch("mobile-pieces");
    let id = "take";
    s.app.svc.mobile.voice.test_take(id, "dev");
    let more = |at: Option<usize>, n: usize| {
        let r = voice::more(&s.app, "dev", id, at, &vec![1u8; n]).unwrap();
        (r.code, serde_json::from_slice::<Value>(&r.body).unwrap()["have"].clone())
    };
    assert_eq!(more(Some(0), 10), (200, json!(10)));
    assert_eq!(more(Some(0), 10), (200, json!(10)), "the same piece twice");
    assert_eq!(more(Some(5), 10), (200, json!(15)), "half of it new");
    assert_eq!(more(Some(30), 10), (409, json!(15)), "a gap: send again from 15");
    assert_eq!(more(None, 5), (200, json!(20)));
    assert_eq!(voice::more(&s.app, "another", id, Some(20), &[1]).unwrap().code, 404, "not another device's");
    jot(&s.app, "a line");
    assert!(std::fs::read_to_string(s.app.cfg.k0_home.join("logs/mobile.log")).unwrap().ends_with("a line\n"));
}

#[test]
fn a_story_made_in_the_car_has_its_type_and_an_unknown_one_is_left_out() {
    let s = scratch("mobile-car-type");
    let repo = s.repo("shop");
    for (kind, kept) in [("Bug", "Bug"), ("Sandwich", "")] {
        let (code, made) = ask(&s, "POST", "/api/story", json!({"title": "Footer-Links", "text": "Fix them.", "repo_path": repo, "type": kind}));
        assert_eq!(code, 200, "{made}");
        assert_eq!(made["type"], kept, "{made}");
    }
}

#[test]
fn what_the_car_says_is_written_once_by_claude_without_tools_on_the_subscription() {
    let s = scratch("mobile-car-said");
    let claude = s.home().join("claude");
    std::fs::write(&claude, "").unwrap();
    *s.app.svc.writer.claude.lock().unwrap() = Some(claude.to_string_lossy().into_owned());
    s.fake.on_run(|c| c.program.ends_with("/claude").then(|| Output::success("It wants you to approve the new tab colours.\n")));
    let car = &s.app.svc.mobile.car;
    assert_eq!(car.of(&s.app, "s1", "5", "en", "A plan to approve: colour the tab"), None, "the first time it is only started");
    let mut said = None;
    for _ in 0..200 {
        said = car.of(&s.app, "s1", "5", "en", "A plan to approve: colour the tab");
        if said.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(said.as_deref(), Some("It wants you to approve the new tab colours."));
    let runs: Vec<_> = s.fake.calls().into_iter().filter_map(|c| match c { crate::services::run::Call::Run(c) => Some(c), _ => None }).collect();
    assert_eq!(runs.len(), 1, "once, not at every look");
    let c = &runs[0];
    assert!(c.args.windows(2).any(|w| w == ["--tools", ""]) && c.args.windows(2).any(|w| w == ["--model", "haiku"]), "{:?}", c.args);
    assert!(c.env_remove.iter().any(|e| e == "ANTHROPIC_API_KEY"), "never on a key");
    // Moved on: asked again, in Italian too.
    assert_eq!(car.of(&s.app, "s1", "9", "it", "Another"), None);
    assert!(c.args[1].contains("English"));
}
