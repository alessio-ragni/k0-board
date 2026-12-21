//! k0 Cloud, played by a stand-in: `test/cloud.test.mjs` in Rust. Every request goes to a small
//! Supabase written below, answering through the `Fake` runner's HTTP — no socket, never the real
//! cloud. What is proved is the behaviour around the handful of endpoints k0 uses: signing in with a
//! code, a story's number coming from the cloud, a story made offline getting a provisional key and
//! then its real one, changes going up and other machines' changes coming down — and that none of
//! it ever fails at the board.

use k0_core::db::{NewEpic, NewStory};
use k0_core::js::{self, Row};
use k0_server::services::run::{Call, Fake, HttpReq, HttpResp, Output};
use k0_server::services::{cloud, sync};
use k0_server::{App, Config};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

/// A Supabase that fits in a test: one user, one workspace, the records table and the counter.
struct Sb {
    up: bool,
    approved: bool,
    next_key: i64,
    seq: i64,
    records: Vec<(String, Value)>,
    calls: Vec<String>,
    verifier: Option<String>,
    /// Stories left from outside, `None` for a cloud that does not have that door yet. A deposit
    /// is waiting until its id is in `done`.
    deposits: Option<Vec<Value>>,
    done: Vec<String>,
    /// The cloud stops answering `k0_deposit_done`, as if k0 had been closed just before it.
    deaf: bool,
    /// The tickets' counter, `None` for a cloud older than tickets: it refuses their rows too.
    next_ticket: Option<i64>,
    files: Vec<(String, Vec<u8>)>,
    /// How many records a page has, as the real one answers `limit`; 0 is all of them.
    page: usize,
    /// Files whose answer never comes.
    stuck: Vec<String>,
    /// The problems reported: `None` for a cloud that has no door for them yet.
    reports: Option<Vec<Value>>,
    attached: Vec<Value>,
}

impl Sb {
    fn record(&self, key: &str) -> Option<&Value> {
        self.records.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn set(&mut self, key: String, v: Value) {
        match self.records.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = v,
            None => self.records.push((key, v)),
        }
    }
    fn posts(&self) -> usize {
        self.calls.iter().filter(|c| *c == "POST /rest/v1/records").count()
    }
}

fn reply(status: u16, body: Option<Value>) -> Option<Result<HttpResp, String>> {
    Some(Ok(HttpResp { status, headers: vec![], body: body.map(|b| js::stringify(&b).into_bytes()).unwrap_or_default() }))
}

fn header<'a>(r: &'a HttpReq, name: &str) -> Option<&'a str> {
    r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

fn answer(sb: &Mutex<Sb>, r: &HttpReq) -> Option<Result<HttpResp, String>> {
    let rest = r.url.strip_prefix("https://cloud.test")?;
    let mut s = sb.lock().unwrap();
    if !s.up {
        return Some(Err("fetch failed".into()));
    }
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let q = k0_server::http::parse_query(query);
    let param = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    // A file is not JSON.
    let body: Value = r.body.as_ref().map(|b| serde_json::from_slice(b).unwrap_or(Value::Null)).unwrap_or(Value::Null);
    s.calls.push(format!("{} {path}", r.method));
    if header(r, "apikey") != Some("sb_publishable_test") {
        return reply(401, Some(json!({"message": "no key"})));
    }
    let authed = matches!(header(r, "authorization"), Some("Bearer access-1") | Some("Bearer access-2"));
    match path {
        "/auth/v1/settings" => return reply(200, Some(json!({"external": {"github": true, "google": false}}))),
        "/auth/v1/token" if param("grant_type") == "pkce" => {
            if body["auth_code"] != "good-code" || !body["code_verifier"].is_string() {
                return reply(400, Some(json!({"error_description": "bad code"})));
            }
            s.verifier = body["code_verifier"].as_str().map(String::from);
            return reply(200, Some(json!({"access_token": "access-1", "refresh_token": "refresh-1", "expires_in": 3600})));
        }
        "/auth/v1/token" if param("grant_type") == "refresh_token" => {
            return if body["refresh_token"] == "refresh-1" {
                reply(200, Some(json!({"access_token": "access-2", "refresh_token": "refresh-1", "expires_in": 3600})))
            } else {
                reply(400, Some(json!({"error_description": "revoked"})))
            };
        }
        "/auth/v1/logout" => return reply(204, None),
        _ => {}
    }
    if !authed {
        return reply(401, Some(json!({"message": "no token"})));
    }
    match (r.method.as_str(), path) {
        (_, "/rest/v1/rpc/k0_me") => reply(
            200,
            Some(json!({"id": "u1", "email": "someone@example.com", "name": "Someone", "approved": s.approved, "is_admin": false, "workspace": "ws1"})),
        ),
        (_, "/rest/v1/rpc/k0_next_key") => {
            if !s.approved {
                return reply(403, Some(json!({"message": "not a member of this workspace"})));
            }
            s.next_key += 1;
            reply(200, Some(json!(s.next_key - 1)))
        }
        (_, "/rest/v1/rpc/k0_reserve_keys") => {
            s.next_key = s.next_key.max(body["upto"].as_i64().unwrap() + 1);
            reply(200, Some(json!(s.next_key)))
        }
        (_, "/rest/v1/rpc/k0_take_deposits") if s.deposits.is_some() => {
            let mine = body["projects"].as_array().unwrap();
            let waiting: Vec<Value> = s
                .deposits
                .iter()
                .flatten()
                .filter(|d| mine.contains(&d["project_uid"]) && !s.done.iter().any(|x| d["id"] == x.as_str()))
                .cloned()
                .collect();
            reply(200, Some(Value::Array(waiting)))
        }
        (_, "/rest/v1/rpc/k0_deposit_done") if s.deposits.is_some() => {
            if s.deaf {
                return reply(500, Some(json!({"message": "not now"})));
            }
            s.done.push(body["deposit"].as_str().unwrap().to_string());
            reply(204, None)
        }
        (_, "/rest/v1/rpc/k0_next_ticket") if s.next_ticket.is_some() => {
            let n = s.next_ticket.unwrap();
            s.next_ticket = Some(n + 1);
            reply(200, Some(json!(n)))
        }
        (_, "/rest/v1/rpc/k0_reserve_tickets") if s.next_ticket.is_some() => {
            let n = s.next_ticket.unwrap().max(body["upto"].as_i64().unwrap() + 1);
            s.next_ticket = Some(n);
            reply(200, Some(json!(n)))
        }
        (_, "/rest/v1/rpc/k0_report_problem") if s.reports.is_some() => {
            let all = s.reports.as_mut().unwrap();
            let n = all.iter().position(|x| x["request"] == body["request"]).unwrap_or_else(|| {
                all.push(body.clone());
                all.len() - 1
            });
            let path = format!("ws1/{}/{}", body["request"].as_str().unwrap(), body["file"].as_str().unwrap());
            reply(200, Some(json!({"space": "sp1", "ticket": body["request"], "key": format!("T{}", n + 1), "path": path})))
        }
        (_, "/rest/v1/rpc/k0_client_attach") => {
            let name = format!("ws1/{}/{}", body["ticket"].as_str().unwrap(), body["file"].as_str().unwrap());
            if !s.files.iter().any(|(k, _)| *k == name) {
                return reply(404, Some(json!({"message": "This file has not arrived. Send it again."})));
            }
            s.attached.push(body.clone());
            reply(200, Some(json!({})))
        }
        ("POST", p) if p.starts_with("/storage/v1/object/ticket-attachments/") => {
            let name = p.rsplit_once("ticket-attachments/").unwrap().1.to_string();
            if s.stuck.contains(&name) || s.stuck.iter().any(|f| f == "every file") {
                return Some(Err("timed out".into()));
            }
            if s.files.iter().any(|(k, _)| *k == name) {
                return reply(400, Some(json!({"statusCode": "409", "error": "Duplicate", "message": "The resource already exists"})));
            }
            s.files.push((name, r.body.clone().unwrap_or_default()));
            reply(200, Some(json!({"Key": "x"})))
        }
        ("GET", p) if p.starts_with("/storage/v1/object/authenticated/ticket-attachments/") => {
            let name = p.rsplit_once("ticket-attachments/").unwrap().1;
            if s.stuck.iter().any(|f| f == name) {
                return Some(Err("timed out".into()));
            }
            match s.files.iter().find(|(k, _)| k == name) {
                Some((_, bytes)) => Some(Ok(HttpResp { status: 200, headers: vec![], body: bytes.clone() })),
                None => reply(404, Some(json!({"message": "Object not found"}))),
            }
        }
        ("POST", "/rest/v1/records")
            if s.next_ticket.is_none() && body.as_array().unwrap().iter().any(|r| r["kind"].as_str().unwrap().starts_with("ticket")) =>
        {
            reply(400, Some(json!({"message": "violates check constraint \"records_kind_check\""})))
        }
        ("POST", "/rest/v1/records") => {
            let mut once = std::collections::HashSet::new();
            if !body.as_array().unwrap().iter().all(|r| once.insert((r["kind"].to_string(), r["uid"].to_string()))) {
                return reply(500, Some(json!({"message": "ON CONFLICT DO UPDATE command cannot affect row a second time"})));
            }
            for r in body.as_array().unwrap() {
                s.seq += 1;
                let mut doc = r.as_object().unwrap().clone();
                doc.insert("seq".into(), json!(s.seq));
                s.set(format!("{}:{}", r["kind"].as_str().unwrap(), r["uid"].as_str().unwrap()), Value::Object(doc));
            }
            reply(201, None)
        }
        ("GET", "/rest/v1/records") => {
            let since: i64 = param("seq")[3..].parse().unwrap();
            // Either of them may be left out, as with the real one.
            let not_me = param("machine").strip_prefix("neq.").map(String::from);
            let kind = param("kind").strip_prefix("eq.").map(String::from);
            let mut rows: Vec<Value> = s
                .records
                .iter()
                .map(|(_, v)| v.clone())
                .filter(|v| v["seq"].as_i64().unwrap() > since)
                .filter(|v| not_me.as_ref().is_none_or(|m| v["machine"] != m.as_str()) && kind.as_ref().is_none_or(|k| v["kind"] == k.as_str()))
                .collect();
            rows.sort_by_key(|v| v["seq"].as_i64().unwrap());
            if s.page > 0 {
                rows.truncate(param("limit").parse::<usize>().unwrap().min(s.page));
            }
            reply(200, Some(Value::Array(rows)))
        }
        _ => reply(404, Some(json!({"message": format!("nothing at {path}")}))),
    }
}

struct World {
    dir: std::path::PathBuf,
    app: Arc<App>,
    fake: Arc<Fake>,
    sb: Arc<Mutex<Sb>>,
    repo: String,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn world(name: &str) -> World {
    let dir = k0_server::testing::temp_dir(name);
    let fake = Fake::new();
    let app = App::open_with(Config { cloud: true, ..Config::scratch(&dir) }, fake.clone()).unwrap();
    app.settings.ensure();
    cloud::use_endpoint(&app, "https://cloud.test", "sb_publishable_test");
    let sb = Arc::new(Mutex::new(Sb {
        up: true,
        approved: true,
        next_key: 1,
        seq: 0,
        records: vec![],
        calls: vec![],
        verifier: None,
        deposits: None,
        done: vec![],
        deaf: false,
        next_ticket: None,
        files: vec![],
        page: 0,
        stuck: vec![],
        reports: None,
        attached: vec![],
    }));
    let s2 = sb.clone();
    fake.on_http(move |r| answer(&s2, r));
    let repo = dir.join("home/repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    World { repo: repo.to_string_lossy().into_owned(), dir, app, fake, sb }
}

impl World {
    fn story(&self, title: &str, cloud_key: Option<i64>) -> Row {
        self.app
            .db
            .lock()
            .unwrap()
            .create_story(NewStory {
                title: title.into(),
                project_path: self.repo.clone(),
                cloud_key,
                ..Default::default()
            })
            .unwrap()
    }
    fn get(&self, id: i64) -> Row {
        self.app.db.lock().unwrap().get_story(id).unwrap().unwrap()
    }
    fn outbox(&self) -> i64 {
        self.app.db.lock().unwrap().outbox_size().unwrap()
    }
    fn sign_in(&self) -> Value {
        cloud::login_url(&self.app, "github", "http://k0.localhost:4319/auth/callback").unwrap();
        cloud::finish_login(&self.app, "good-code").unwrap()
    }
}

fn id(r: &Row) -> i64 {
    js::i(r, "id").unwrap()
}

fn key(r: &Row) -> String {
    js::s(r, "key").unwrap().to_string()
}

#[test]
fn the_cloud_played_by_a_stand_in() {
    let w = world("cloud");
    let app = &w.app;

    // ── Before anybody signs in ──
    assert!(!cloud::status(app)["linked"].as_bool().unwrap(), "nobody is linked");
    assert_eq!(cloud::next_key(app), None, "so there is no number to ask the cloud for");
    assert!(w.sb.lock().unwrap().calls.is_empty(), "and nothing was asked");
    let first = w.story("Made before the cloud", None);
    assert_eq!(key(&first), "K1", "a story still gets a real number, counted here");
    assert_eq!(w.outbox(), 0, "and nothing is queued for a cloud nobody linked");
    assert_eq!(cloud::providers(app), json!(["github"]), "the providers switched on are the ones the cloud says");

    // ── Signing in ──
    let refused = cloud::login_url(app, "linkedin", "http://k0.localhost:4319/auth/callback").unwrap_err();
    assert!(refused.contains("github"), "only GitHub and Google are ways in");
    let url = cloud::login_url(app, "github", "http://k0.localhost:4319/auth/callback").unwrap();
    assert!(url.starts_with("https://cloud.test/auth/v1/authorize?"), "the browser is sent to the cloud's own sign-in");
    let q = k0_server::http::parse_query(url.split_once('?').unwrap().1);
    let p = |k: &str| q.iter().find(|(n, _)| n == k).unwrap().1.clone();
    assert_eq!(p("provider"), "github", "for the provider that was picked");
    assert_eq!(p("redirect_to"), "http://k0.localhost:4319/auth/callback", "coming back to this machine");
    assert_eq!(p("code_challenge_method"), "s256", "with only the public half of the secret on the way out");
    let bad = cloud::finish_login(app, "stolen-code").unwrap_err();
    assert_eq!(bad.message, "bad code", "a code the cloud does not know signs nobody in");
    assert!(!cloud::status(app)["linked"].as_bool().unwrap(), "and leaves nobody linked");

    let after = w.sign_in();
    assert_eq!(after["linked"], true, "the right code signs in");
    assert_eq!(after["email"], "someone@example.com", "as the person the cloud says it is");
    assert_eq!(after["approved"], true, "who has been let in");
    let verifier = w.sb.lock().unwrap().verifier.clone().unwrap();
    assert!(verifier.len() > 40, "the secret half went with the code, never before it");
    let file = cloud::file(app);
    let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(on_disk["session"]["refresh_token"], "refresh-1", "the sign-in is kept beside the database");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600, "readable by its owner only");
    let reused = cloud::finish_login(app, "good-code").unwrap_err();
    assert!(reused.message.contains("expired"), "a sign-in cannot be finished twice");

    // ── Moving a board that was already here ──
    w.story("A second old one", None);
    w.sb.lock().unwrap().next_key = 1;
    let before = sync::round(app);
    assert_eq!(before["needs_move"], true, "a board made before signing in has to be moved first");
    assert!(w.sb.lock().unwrap().records.is_empty(), "and until it is, nothing goes up");
    assert_eq!(key(&w.story("meanwhile", None)), "K3", "new stories are still numbered here");
    assert_eq!(w.sb.lock().unwrap().next_key, 1, "so the cloud has handed out nothing yet");

    let plan = sync::move_plan(app).unwrap();
    assert_eq!(plan["start"], 1, "the preview starts where the cloud is");
    let rows = plan["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "and lists every story on the board");
    let pairs: Vec<String> = rows.iter().map(|r| format!("{}>{}", r["old"].as_str().unwrap(), r["new"].as_str().unwrap())).collect();
    assert_eq!(pairs.join(" "), "K1>K1 K2>K2 K3>K3", "oldest first, old number beside new");
    assert_eq!(key(&w.get(1)), "K1", "the preview changes nothing");

    let done = sync::do_move(app).unwrap();
    assert_eq!(done["moved"], 3, "the move says how many it moved");
    assert!(std::path::Path::new(done["backup"].as_str().unwrap()).exists(), "a copy of the database was kept first");
    let map: Value = serde_json::from_str(&std::fs::read_to_string(done["map"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(map.as_array().unwrap().len(), 3, "and every old number beside its new one");
    assert_eq!(w.sb.lock().unwrap().next_key, 4, "the cloud's counter is past the whole board");
    assert!(!sync::needs_move(app, &app.db.lock().unwrap()), "after the move nothing is left to move");

    // ── The first sync ──
    sync::round(app);
    let uid1 = js::s(&w.get(1), "uid").unwrap().to_string();
    let doc = w.sb.lock().unwrap().record(&format!("story:{uid1}")).cloned();
    let doc = doc.expect("the board that was already here goes up whole");
    assert_eq!(w.outbox(), 0, "and nothing is left waiting");
    assert_eq!(doc["data"]["title"], "Made before the cloud", "a story travels with its title");
    assert_eq!(doc["data"]["project_name"], "repo", "and the project it is in, by name");
    assert!(doc["data"].get("id").is_none(), "but not its id on this machine");
    assert_eq!(doc["machine"], cloud::machine(app), "it is written down as coming from this machine");

    // ── Numbers from the cloud ──
    w.sb.lock().unwrap().next_key = 40;
    let k = cloud::next_key(app);
    assert_eq!(k, Some(40), "signed in and let in, the next number is the cloud's");
    assert_eq!(key(&w.story("Numbered by the cloud", k)), "K40", "and the story carries it");
    assert_eq!(key(&w.story("x", Some(41))), "K41", "this machine will not hand that number out again");

    // ── Offline ──
    w.sb.lock().unwrap().up = false;
    assert_eq!(cloud::next_key(app), None, "with the cloud unreachable there is no number");
    assert_eq!(cloud::status(app)["online"], false, "and that is said rather than thrown");
    let train = w.story("Made on a train", None);
    let tk = key(&train);
    assert!(tk.starts_with("K~"), "the story is made anyway, with a provisional key: {tk}");
    let s = sync::round(app);
    assert!(s["sync_error"].is_string(), "a round with no cloud does not throw");
    assert!(w.outbox() > 0, "and keeps the change for later");
    assert_eq!(key(&w.get(id(&train))), tk, "the provisional key is still provisional");
    {
        let mut sb = w.sb.lock().unwrap();
        sb.up = true;
        sb.next_key = 50;
    }
    sync::round(app);
    assert_eq!(key(&w.get(id(&train))), "K50", "back online, it gets its real number");
    assert_eq!(w.outbox(), 0, "and the queue empties");
    assert!(app.db.lock().unwrap().provisional_keys().unwrap().is_empty(), "nothing provisional is left");
    let tuid = js::s(&w.get(id(&train)), "uid").unwrap().to_string();
    assert_eq!(
        w.sb.lock().unwrap().record(&format!("story:{tuid}")).unwrap()["data"]["key_num"],
        50,
        "the cloud has it under the real number"
    );

    // ── Changes made here ──
    let mut patch = Row::new();
    patch.insert("title".into(), "Renamed".into());
    app.db.lock().unwrap().patch_story(1, &patch).unwrap();
    assert!(w.outbox() >= 1, "an edit is queued");
    sync::round(app);
    assert_eq!(w.sb.lock().unwrap().record(&format!("story:{uid1}")).unwrap()["data"]["title"], "Renamed", "and arrives");
    let epic = app
        .db
        .lock()
        .unwrap()
        .create_epic(NewEpic { title: "An epic".into(), project_path: w.repo.clone(), cloud_key: Some(60), ..Default::default() })
        .unwrap();
    let mut patch = Row::new();
    patch.insert("epic_id".into(), json!(id(&epic)));
    app.db.lock().unwrap().patch_story(1, &patch).unwrap();
    sync::round(app);
    let epic_uid = app.db.lock().unwrap().get_epic(id(&epic)).unwrap().unwrap()["uid"].clone();
    assert_eq!(
        w.sb.lock().unwrap().record(&format!("story:{uid1}")).unwrap()["data"]["epic_id_uid"],
        epic_uid,
        "a reference goes up as the uid of what it points at"
    );
    app.db.lock().unwrap().delete_story(1).unwrap();
    sync::round(app);
    assert_eq!(w.sb.lock().unwrap().record(&format!("story:{uid1}")).unwrap()["deleted"], true, "a delete goes up as a delete");

    // ── Changes made elsewhere ──
    let epic_uid = "11111111-1111-4111-8111-111111111111";
    let story_uid = "22222222-2222-4222-8222-222222222222";
    let add = |kind: &str, uid: &str, data: Value| {
        let mut sb = w.sb.lock().unwrap();
        sb.seq += 1;
        let seq = sb.seq;
        sb.set(
            format!("{kind}:{uid}"),
            json!({"kind": kind, "uid": uid, "data": data, "deleted": false, "machine": "other-laptop", "changed_at": js::now(), "seq": seq}),
        );
    };
    // Out of order on purpose: the story arrives before the epic it is in.
    add("story", story_uid, json!({"key_num": 70, "title": "From the other laptop", "project_path": "/somewhere/else", "epic_id_uid": epic_uid, "state": "Backlog", "created_at": 1, "updated_at": 1}));
    add("epic", epic_uid, json!({"key_num": 69, "title": "Their epic", "project_path": "/somewhere/else", "created_at": 1, "updated_at": 1}));
    sync::round(app);
    let sid = sync::id_of_uid(&app.db.lock().unwrap(), "story", &json!(story_uid)).unwrap().expect("a story made on another machine comes down");
    let got = w.get(sid);
    assert_eq!(got["title"], "From the other laptop");
    assert_eq!(key(&got), "K70", "with its number");
    let eid = sync::id_of_uid(&app.db.lock().unwrap(), "epic", &json!(epic_uid)).unwrap();
    assert_eq!(js::i(&got, "epic_id"), eid, "inside the epic it was in, whatever order they arrived in");
    assert_eq!(w.outbox(), 0, "and is not sent straight back up");

    add("story", story_uid, json!({"key_num": 70, "title": "Renamed over there", "project_path": "/somewhere/else", "state": "Working", "created_at": 1, "updated_at": 2}));
    let mut patch = Row::new();
    patch.insert("title".into(), "Renamed here, not sent yet".into());
    app.db.lock().unwrap().patch_story(sid, &patch).unwrap();
    w.sb.lock().unwrap().up = false;
    sync::round(app);
    w.sb.lock().unwrap().up = true;
    let theirs = w.sb.lock().unwrap().record(&format!("story:{story_uid}")).unwrap().clone();
    let (_, skipped) = sync::apply(app, &app.db.lock().unwrap(), &[theirs]).unwrap();
    assert_eq!(skipped, 1, "a change made here and not yet sent wins over one coming down");
    assert_eq!(w.get(sid)["title"], "Renamed here, not sent yet", "so the title is still this machine's");

    // ── Waiting to be let in ──
    w.sb.lock().unwrap().approved = false;
    cloud::refresh_me(app).unwrap();
    assert_eq!(cloud::status(app)["approved"], false, "somebody signed in but not let in is told so");
    assert_eq!(cloud::next_key(app), None, "and gets no numbers from the cloud");
    let before = w.sb.lock().unwrap().posts();
    w.story("while waiting", None);
    sync::round(app);
    assert_eq!(w.sb.lock().unwrap().posts(), before, "and sends nothing up");
    w.sb.lock().unwrap().approved = true;

    // ── Signing out ──
    sync::detach(app);
    let out = cloud::logout(app);
    assert_eq!(out["linked"], false, "signing out unlinks the board");
    let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert!(on_disk.get("session").is_none(), "the sign-in is gone from disk");
    assert!(!app.db.lock().unwrap().sync_recording().unwrap(), "nothing more is queued");
    let k = key(&w.story("after", None));
    assert!(!k.contains('~'), "and the next story is numbered here again: {k}");

    // Nothing but the stand-in was ever asked.
    assert!(w.fake.calls().iter().all(|c| match c {
        Call::Http(r) => r.url.starts_with("https://cloud.test/"),
        _ => true,
    }));
}

#[test]
fn an_old_board_numbered_per_repository() {
    let w = world("cloud-old");
    let db = w.app.db.lock().unwrap();
    let mk = |p: &str, title: &str, k: i64, body: Option<&str>| {
        db.create_story(NewStory {
            title: title.into(),
            project_path: p.into(),
            key_num: Some(k),
            body: body.map(|b| b.into()),
            ..Default::default()
        })
        .unwrap()
    };
    let (a, b) = ("/tmp/k0-old-a", "/tmp/k0-old-b");
    let a1 = mk(a, "First in A", 9001, None);
    let a2 = mk(a, "Second in A", 9002, Some("Needs K9001 done first, see also K9001·D3."));
    let b1 = mk(b, "First in B", 9001, Some("Nothing to do with K9002 over there? K9001 here."));
    let (plan, _) = sync::renumber_all(&db, 500, false).unwrap();
    let mine: std::collections::HashSet<String> =
        plan.iter().filter(|r| r.project_path == json!(a) || r.project_path == json!(b)).map(|r| r.new.clone()).collect();
    assert_eq!(mine.len(), 3, "the same old key in two repositories gets two new ones");
    sync::renumber_all(&db, 500, true).unwrap();
    let get = |r: &Row| db.get_story(id(r)).unwrap().unwrap();
    let new_a1 = key(&get(&a1));
    assert_eq!(get(&a2)["body"], format!("Needs {new_a1} done first, see also {new_a1}·D3."), "a key in the text follows its story");
    assert_eq!(
        get(&b1)["body"],
        format!("Nothing to do with K9002 over there? {} here.", key(&get(&b1))),
        "but only inside its own repository"
    );
}

#[test]
fn signing_in_through_the_browser_then_a_round() {
    let w = world("cloud-callback");
    let app = &w.app;
    w.story("Already here", None);
    // A board with stories on it has to be moved before anything is recorded: say it was.
    app.db.lock().unwrap().set_pref("cloud.moved", "u1").unwrap();

    let (code, body) = k0_server::testing::call(app, "POST", "/api/cloud/login", Some(json!({"provider": "github"})));
    assert_eq!(code, 200);
    let url = body["url"].as_str().unwrap().to_string();
    let q = k0_server::http::parse_query(url.split_once('?').unwrap().1);
    let p = |k: &str| q.iter().find(|(n, _)| n == k).unwrap().1.clone();
    assert_eq!(p("redirect_to"), format!("http://127.0.0.1:{}/auth/callback", app.cfg.port), "back to the name it came from");

    let (code, page) = k0_server::testing::call(app, "GET", "/auth/callback?error=access_denied&error_description=<nope>", None);
    assert_eq!((code, page.as_str().unwrap().contains("<h1>Not signed in</h1><p>&lt;nope&gt;</p>")), (200, true));
    let (_, page) = k0_server::testing::call(app, "GET", "/auth/callback", None);
    assert!(page.as_str().unwrap().contains("came back without anything to sign in with"));

    let (code, page) = k0_server::testing::call(app, "GET", "/auth/callback?code=good-code", None);
    assert_eq!((code, page.as_str().unwrap().contains("<h1>You are signed in</h1>")), (200, true), "the code is traded and the browser says so");
    let verifier = w.sb.lock().unwrap().verifier.clone().unwrap();
    let challenge = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, Sha256::digest(verifier.as_bytes()));
    assert_eq!(challenge, p("code_challenge"), "the verifier sent with the code is the one behind the challenge");

    // The round the page started without waiting for it: the board goes up.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let stories = |w: &World| w.sb.lock().unwrap().records.iter().filter(|(k, _)| k.starts_with("story:")).count();
    while stories(&w) == 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(stories(&w), 1, "the outbox went up");
    while sync::running(app) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    // Another machine writes; the next round brings it down.
    {
        let mut sb = w.sb.lock().unwrap();
        sb.seq += 1;
        let seq = sb.seq;
        sb.set(
            "epic:33333333-3333-4333-8333-333333333333".into(),
            json!({"kind": "epic", "uid": "33333333-3333-4333-8333-333333333333", "data": {"key_num": 90, "title": "From afar", "project_path": "/elsewhere", "created_at": 1, "updated_at": 1}, "deleted": false, "machine": "other", "seq": seq}),
        );
    }
    let (code, st) = k0_server::testing::call(app, "POST", "/api/cloud/sync", None);
    assert_eq!(code, 200);
    assert_eq!((st["linked"].clone(), st["pending"].clone(), st["sync_error"].clone()), (json!(true), json!(0), Value::Null));
    assert!(sync::id_of_uid(&app.db.lock().unwrap(), "epic", &json!("33333333-3333-4333-8333-333333333333")).unwrap().is_some(), "the pull was applied");
    let (_, st) = k0_server::testing::call(app, "GET", "/api/cloud", None);
    assert_eq!(st["providers"], json!(["github"]));
    assert_eq!(st["email"], "someone@example.com");

    let (code, st) = k0_server::testing::call(app, "POST", "/api/cloud/logout", None);
    assert_eq!((code, st["linked"].clone()), (200, json!(false)));
    assert_eq!(k0_server::testing::call(app, "POST", "/api/cloud/nope", None).0, 404);
}

/// A project as the portal writes it: no machine, so every computer brings it down.
fn portal_writes(w: &World, uid: &str, data: Value, deleted: bool, changed_at: i64) {
    let mut sb = w.sb.lock().unwrap();
    sb.seq += 1;
    let seq = sb.seq;
    sb.set(
        format!("space:{uid}"),
        json!({"kind": "space", "uid": uid, "data": data, "deleted": deleted, "changed_at": changed_at, "machine": "", "seq": seq}),
    );
}

#[test]
fn projects_are_made_on_the_portal_and_come_down() {
    let w = world("cloud-spaces");
    let app = &w.app;
    w.sign_in();
    sync::round(app);

    // The repositories go up first, so the portal has something to offer.
    let mine = sync::project_of(app, &w.repo);
    let sent = w.sb.lock().unwrap().record(&format!("project:{}", mine.uid)).cloned();
    let sent = sent.expect("the repository went up as a project row");
    assert_eq!(sent["data"], json!({"name": "repo", "remote": ""}), "by name and git address, nothing else");
    assert_eq!(sent["machine"], cloud::machine(app), "written as coming from this machine");
    std::fs::create_dir_all(w.dir.join("home/notes")).unwrap();
    let names: Vec<String> = sync::repositories(app).iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, vec!["repo"], "a folder that is not a git repository is not offered");
    let posts = w.sb.lock().unwrap().posts();
    sync::round(app);
    assert_eq!(w.sb.lock().unwrap().posts(), posts, "an unchanged list is not sent again");

    // Nothing has come down yet.
    let (code, list) = k0_server::testing::call(app, "GET", "/api/spaces", None);
    assert_eq!((code, list), (200, json!([])));

    let uid = "44444444-4444-4444-8444-444444444444";
    let modules = json!([{"name": "Search", "hint": "finding auctions"}, {"name": "Map", "hint": ""}]);
    portal_writes(&w, uid, json!({"name": "Anna", "repos": [mine.uid, "elsewhere-uid"], "modules": modules}), false, 100);
    sync::round(app);
    let (_, list) = k0_server::testing::call(app, "GET", "/api/spaces", None);
    assert_eq!(list.as_array().unwrap().len(), 1, "the project came down");
    let p = &list[0];
    assert_eq!((p["uid"].clone(), p["name"].clone()), (json!(uid), json!("Anna")));
    assert_eq!(p["modules"], modules, "with its modules as the portal wrote them");
    assert_eq!(p["repos"][0], json!({"uid": mine.uid, "name": "repo", "path": w.repo, "paths": [w.repo]}), "a repository here has its folder");
    assert_eq!(p["repos"][1], json!({"uid": "elsewhere-uid", "name": null, "path": null, "paths": []}), "one this machine lacks has none");
    assert_eq!(w.outbox(), 0, "a project is never sent back up");
    assert!(w.sb.lock().unwrap().record(&format!("space:{uid}")).unwrap()["machine"] == "", "nor rewritten by this machine");

    // Renamed on the portal; then an older copy arriving late changes nothing.
    portal_writes(&w, uid, json!({"name": "Anna Rossi", "repos": [mine.uid], "modules": []}), false, 200);
    sync::round(app);
    app.db.lock().unwrap().put_space(uid, &json!({"name": "Stale"}), 150).unwrap();
    let (_, list) = k0_server::testing::call(app, "GET", "/api/spaces", None);
    assert_eq!(list[0]["name"], "Anna Rossi", "the later change is kept");
    assert_eq!(list[0]["repos"].as_array().unwrap().len(), 1);

    portal_writes(&w, uid, json!({}), true, 300);
    sync::round(app);
    let (_, list) = k0_server::testing::call(app, "GET", "/api/spaces", None);
    assert_eq!(list, json!([]), "a project deleted on the portal goes away here too");
}

#[test]
fn stories_left_from_outside_land_in_backlog() {
    let w = world("cloud-deposits");
    let app = &w.app;
    w.sign_in();

    // A cloud that does not have this door yet: the board syncs as before and nothing is wrong.
    let st = sync::round(app);
    assert_eq!((st["sync_error"].clone(), st["deposits_error"].clone()), (Value::Null, Value::Null));

    let mine = sync::project_of(app, &w.repo).uid;
    let deposit = |id: &str, key: i64, project: &str, title: &str, body: &str, prompt: &str| {
        json!({"id": id, "key_num": key, "project_uid": project, "title": title, "body": body, "prompt": prompt,
               "lang": "it", "from": "Assistant", "deposited_at": 1_797_336_000_000i64})
    };
    let stories = || app.db.lock().unwrap().all("SELECT id FROM story ORDER BY id", &[]).unwrap();
    let (a, b, c) = (
        "55555555-5555-4555-8555-555555555551",
        "55555555-5555-4555-8555-555555555552",
        "55555555-5555-4555-8555-555555555553",
    );

    // Left while k0 was off, and k0 stops again before it can say the story is written.
    {
        let mut sb = w.sb.lock().unwrap();
        sb.deposits = Some(vec![
            deposit(a, 1800, &mine, "Winter tyres", "TLDR: book them.\n\n## More\n“quotes” too", "Book the tyres.\n\nSoon."),
            deposit(b, 1801, "another-repository", "Not here", "x", ""),
        ]);
        sb.deaf = true;
    }
    let st = sync::round(app);
    assert_eq!(st["deposits_error"], "not now", "what went wrong is said");
    assert_eq!(st["sync_error"], Value::Null, "and the board's own sync does not stop for it");
    assert_eq!(stories().len(), 1, "only the repository on this machine gets its story");
    let s = w.get(id(&stories()[0]));
    assert_eq!(key(&s), "K1800", "with the number its sender was told");
    assert_eq!(s["title"], "Winter-Tyres");
    assert_eq!(s["body"], "TLDR: book them.\n\n## More\n“quotes” too", "the text as it was sent");
    assert_eq!(s["prompt"], "Book the tyres.\n\nSoon.", "and the prompt");
    assert_eq!((s["state"].clone(), s["lang"].clone(), s["project_path"].clone()), (json!("Backlog"), json!("it"), json!(w.repo)));
    assert_eq!((s["uid"].clone(), s["session_id"].clone()), (json!(a), Value::Null), "no session was started");
    let log = app.db.lock().unwrap().list_log(id(&s)).unwrap();
    assert_eq!(log.len(), 1);
    let line = js::s(&log[0], "text").unwrap();
    assert!(line.starts_with("[outside]") && line.contains("“Assistant”") && line.contains("2026-12-15"), "the Log says where it came from: {line}");

    // The next round finds the story already there, and only says so.
    w.sb.lock().unwrap().deaf = false;
    let st = sync::round(app);
    assert_eq!(st["deposits_error"], Value::Null);
    assert_eq!(stories().len(), 1, "no second story");
    assert_eq!(w.sb.lock().unwrap().done, vec![a.to_string()], "and the one for another machine is still waiting");

    // Left while k0 is on, with no title.
    w.sb.lock().unwrap().deposits.as_mut().unwrap().push(deposit(c, 1802, &mine, "", "TLDR: Controllare la mappa delle aste online", ""));
    sync::round(app);
    assert_eq!(stories().len(), 2);
    assert_eq!(w.get(id(&stories()[1]))["title"], "Controllare-La-Mappa-Delle-Aste-Online", "k0 writes the title");

    // They go up to the cloud's copy of the board like any story, under the same uid.
    sync::round(app);
    assert_eq!(w.sb.lock().unwrap().record(&format!("story:{a}")).unwrap()["data"]["key_num"], 1800);
    assert_eq!(w.outbox(), 0);
    assert!(!w.fake.calls().iter().any(|c| matches!(c, Call::Http(r) if r.url.contains("k0_next_key"))), "no second number was asked for");
}

#[test]
fn with_the_cloud_off_nothing_is_asked() {
    let s = k0_server::testing::scratch("cloud-off");
    let (code, body) = s.call("POST", "/api/cloud/login", Some(json!({"provider": "github"})));
    assert_eq!((code, body["error"].as_str().unwrap()), (400, "k0 Cloud is switched off on this machine."));
    let (code, body) = s.call("GET", "/api/cloud", None);
    assert_eq!((code, body["enabled"].clone(), body["providers"].clone()), (200, json!(false), json!([])));
    assert!(s.fake.calls().is_empty(), "no request at all");
}

#[test]
fn a_story_takes_its_module_from_its_project() {
    let w = world("labels");
    let app = &w.app;
    w.sign_in();
    sync::round(app);
    let mine = sync::project_of(app, &w.repo);
    let uid = "55555555-5555-4555-8555-555555555555";
    portal_writes(&w, uid, json!({"name": "Client", "repos": [mine.uid], "modules": [{"name": "Search", "hint": ""}, {"name": "Map", "hint": ""}]}), false, 100);
    sync::round(app);

    let call = |m: &str, url: &str, body: Value| k0_server::testing::call(app, m, url, Some(body));
    let (code, made) = call("POST", "/api/backlog/story", json!({"project_path": w.repo, "title": "Map-Is-Blank", "type": "Bug", "module": "Map"}));
    assert_eq!(code, 200, "{made}");
    assert_eq!((made["type"].clone(), made["module"].clone()), (json!("Bug"), json!("Map")));
    let id = made["id"].as_i64().unwrap();

    let (code, why) = call("POST", "/api/backlog/story", json!({"project_path": w.repo, "title": "X", "module": "Billing"}));
    assert_eq!(code, 400, "a module its project does not list");
    assert!(why["error"].as_str().unwrap().contains("Search, Map"), "{why}");
    let (code, why) = call("PATCH", &format!("/api/backlog/story/{id}"), json!({"type": "Epic"}));
    assert_eq!(code, 400, "a type that is not one of the five");
    assert!(why["error"].as_str().unwrap().contains("Bug, Feature, Change, Question, Chore"), "{why}");
    let (code, _) = call("PATCH", &format!("/api/story/{id}"), json!({"module": "Nowhere"}));
    assert_eq!(code, 400, "the board's own door checks too");
    assert_eq!(w.get(id)["module"], "Map", "and nothing changed");

    let (code, after) = call("PATCH", &format!("/api/backlog/story/{id}"), json!({"type": "Change", "module": "Search"}));
    assert_eq!(code, 200, "{after}");
    assert_eq!((after["type"].clone(), after["module"].clone()), (json!("Change"), json!("Search")));
    let (code, _) = call("PATCH", &format!("/api/backlog/story/{id}"), json!({"module": ""}));
    assert_eq!(code, 200, "no module is always allowed");

    let (_, board) = k0_server::testing::call(app, "GET", "/api/board", None);
    assert_eq!(board["types"], json!(["Bug", "Feature", "Change", "Question", "Chore"]));
    let column = board["columns"].as_array().unwrap().iter().find(|c| c["path"] == json!(w.repo)).cloned().unwrap();
    assert_eq!(column["modules"], json!(["Search", "Map"]), "the board knows which modules this repository offers");
    let story = board["stories"].as_array().unwrap().iter().find(|s| s["id"] == json!(id)).cloned().unwrap();
    assert_eq!((story["type"].clone(), story["module"].clone()), (json!("Change"), json!("")));

    // The project adds a type of its own.
    portal_writes(&w, uid, json!({"name": "Client", "repos": [mine.uid], "modules": [], "types": ["Content"], "validate_days": 3}), false, 200);
    sync::round(app);
    let (code, after) = call("PATCH", &format!("/api/backlog/story/{id}"), json!({"type": "Content"}));
    assert_eq!((code, after["type"].clone()), (200, json!("Content")), "{after}");
    let (code, ticket) = call("POST", "/api/tickets", json!({"project_path": w.repo, "original": "New words", "type": "Content"}));
    assert_eq!((code, ticket["type"].clone()), (200, json!("Content")), "{ticket}");
    let (_, board) = k0_server::testing::call(app, "GET", "/api/board", None);
    let all = json!(["Bug", "Feature", "Change", "Question", "Chore", "Content"]);
    let column = board["columns"].as_array().unwrap().iter().find(|c| c["path"] == json!(w.repo)).cloned().unwrap();
    assert_eq!((column["types"].clone(), board["types"].clone()), (all.clone(), all));

    let elsewhere = w.dir.join("home/other");
    std::fs::create_dir_all(elsewhere.join(".git")).unwrap();
    let other = elsewhere.to_string_lossy().into_owned();
    let (code, why) = call("POST", "/api/story", json!({"project_path": other, "title": "Y", "type": "Content"}));
    assert_eq!(code, 400, "another repository has not got it: {why}");
    let (code, why) = call("POST", "/api/story", json!({"project_path": other, "title": "Y", "module": "Map"}));
    assert_eq!(code, 400, "a repository in no project has no modules");
    assert!(why["error"].as_str().unwrap().contains("in no project"), "{why}");
    let (code, _) = call("POST", "/api/story", json!({"project_path": other, "title": "Y", "type": "Question"}));
    assert_eq!(code, 200, "but it has the types");
}

#[test]
fn the_modules_are_there_when_k0_starts_offline() {
    let w = world("labels-offline");
    w.sign_in();
    sync::round(&w.app);
    let id = js::i(&w.story("Map-Is-Blank", None), "id").unwrap();
    let mine = sync::project_of(&w.app, &w.repo);
    let uid = "66666666-6666-4666-8666-666666666666";
    portal_writes(&w, uid, json!({"name": "Client", "repos": [mine.uid], "modules": [{"name": "Map", "hint": ""}]}), false, 100);
    sync::round(&w.app);

    // The same k0, started again with no network: nothing is remembered but the database.
    w.sb.lock().unwrap().up = false;
    let again = App::open_with(Config { cloud: true, ..Config::scratch(&w.dir) }, w.fake.clone()).unwrap();
    assert!(sync::modules_of(&again, &again.db.lock().unwrap(), &w.repo).is_empty(), "a start that has learnt nothing yet");
    sync::learn_for_modules(&again);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while sync::modules_of(&again, &again.db.lock().unwrap(), &w.repo).is_empty() {
        assert!(std::time::Instant::now() < until, "the repositories were never learnt");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let (code, after) =
        k0_server::testing::call(&again, "PATCH", &format!("/api/backlog/story/{id}"), Some(json!({"module": "Map"})));
    assert_eq!((code, after["module"].clone()), (200, json!("Map")), "a good module is taken offline too");
}

#[test]
fn every_clone_of_a_repository_has_its_modules() {
    let w = world("labels-clones");
    let clone = w.dir.join("home/repo-2");
    std::fs::create_dir_all(clone.join(".git")).unwrap();
    let clone = clone.to_string_lossy().into_owned();
    w.fake.on_run(|c| c.line().contains("remote get-url origin").then(|| Output::success("git@github.com:acme/app.git\n")));
    w.sign_in();
    sync::round(&w.app);
    let (one, two) = (sync::project_of(&w.app, &w.repo), sync::project_of(&w.app, &clone));
    assert_eq!(one.uid, two.uid, "two folders, one repository");
    let uid = "77777777-7777-4777-8777-777777777777";
    portal_writes(&w, uid, json!({"name": "Client", "repos": [one.uid], "modules": [{"name": "Map", "hint": ""}]}), false, 100);
    sync::round(&w.app);

    for folder in [&w.repo, &clone] {
        let body = json!({"project_path": folder, "title": "Map-Is-Blank", "module": "Map"});
        let (code, made) = k0_server::testing::call(&w.app, "POST", "/api/backlog/story", Some(body));
        assert_eq!((code, made["module"].clone()), (200, json!("Map")), "{folder}: {made}");
    }
    let (_, board) = k0_server::testing::call(&w.app, "GET", "/api/board", None);
    for c in board["columns"].as_array().unwrap() {
        assert_eq!(c["modules"], json!(["Map"]), "{}", c["path"]);
    }
    let (_, spaces) = k0_server::testing::call(&w.app, "GET", "/api/spaces", None);
    let mut paths: Vec<&str> = spaces[0]["repos"][0]["paths"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    paths.sort();
    assert_eq!(paths, vec![w.repo.as_str(), clone.as_str()], "both folders are named, for whoever looks one up");
}

// ── Tickets ──────────────────────────────────────────────────────────────────

fn uid(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

impl World {
    fn call(&self, method: &str, url: &str, body: Option<Value>) -> (u16, Value) {
        k0_server::testing::call(&self.app, method, url, body)
    }
    /// A row as the client's page writes it.
    fn from_client(&self, kind: &str, n: u32, data: Value) {
        let mut sb = self.sb.lock().unwrap();
        sb.seq += 1;
        let doc = json!({"kind": kind, "uid": uid(n), "data": data, "deleted": false, "changed_at": 1, "machine": "portal", "seq": sb.seq});
        sb.set(format!("{kind}:{}", uid(n)), doc);
    }
    /// The same row, taken away.
    fn gone(&self, kind: &str, n: u32) {
        self.from_client(kind, n, json!({}));
        self.sb.lock().unwrap().records.iter_mut().find(|(k, _)| *k == format!("{kind}:{}", uid(n))).unwrap().1["deleted"] = json!(true);
    }
    /// The story the cloud says a ticket is on.
    fn link_up(&self, n: u32) -> Value {
        self.sb.lock().unwrap().record(&format!("ticket:{}", uid(n))).unwrap()["data"]["story_id_uid"].clone()
    }
    fn early(&self) -> usize {
        self.app.db.lock().unwrap().all("SELECT uid FROM ticket_early", &[]).unwrap().len()
    }
    fn round(&self) {
        let s = sync::round(&self.app);
        assert_eq!(s["sync_error"], Value::Null, "{s}");
    }
    fn file_of(&self, t: &str) -> Value {
        self.call("GET", &format!("/api/tickets/{t}"), None).1["attachments"][0].clone()
    }
}

#[test]
fn a_cloud_older_than_tickets_still_takes_the_board() {
    let w = world("tickets-old-cloud");
    w.sign_in();
    w.round();
    let s = w.story("One", None);
    let (code, t) = w.call("POST", "/api/tickets", Some(json!({"story_key": "K~1", "project_path": w.repo, "original": "Non va"})));
    assert_eq!(code, 400, "a provisional story is not one to name: {t}");
    w.round();
    let k = key(&w.get(id(&s)));
    let (code, t) = w.call("POST", "/api/tickets", Some(json!({"story_key": k, "original": "Non va"})));
    assert_eq!((code, t["key"].as_str()), (200, Some("T~1")), "{t}");
    w.app.db.lock().unwrap().set_state_str(id(&s), "Done").unwrap();
    w.round();
    let up = w.sb.lock().unwrap().record(&format!("story:{}", js::s(&w.get(id(&s)), "uid").unwrap())).cloned().unwrap();
    assert_eq!(up["data"]["state"], "Done", "the story went up without its ticket");
    assert!(w.outbox() > 0, "and the ticket waits");

    // The cloud learns about tickets; a minute later k0 finds out.
    w.sb.lock().unwrap().next_ticket = Some(7);
    k0_server::services::tickets::forget(&w.app);
    w.round();
    assert_eq!(w.outbox(), 0);
    let (_, list) = w.call("GET", "/api/tickets", None);
    assert_eq!((list[0]["key"].as_str(), list[0]["status"].as_str()), (Some("T7"), Some("Online")));
    let sb = w.sb.lock().unwrap();
    let row = sb.records.iter().find(|(k, _)| k.starts_with("ticket:")).unwrap().1.clone();
    assert_eq!((row["data"]["key_num"].as_i64(), row["data"]["status"].as_str()), (Some(7), Some("Online")));
    assert!(row["data"]["story_id_uid"].is_string());
}

#[test]
fn numbers_counted_here_give_way_to_the_accounts() {
    for (there, want) in [(1, "T1"), (30, "T30")] {
        let w = world("tickets-numbers");
        let (_, t) = w.call("POST", "/api/tickets", Some(json!({"project_path": w.repo, "title": "Before signing in"})));
        assert_eq!(t["key"], "T1", "{t}");
        w.sb.lock().unwrap().next_ticket = Some(there);
        w.sign_in();
        w.round();
        assert_eq!(w.call("GET", "/api/tickets", None).1[0]["key"], want);
        let (_, t) = w.call("POST", "/api/tickets", Some(json!({"project_path": w.repo, "title": "After"})));
        assert_eq!(t["key"], format!("T{}", there + 1));
    }
}

#[test]
fn what_a_client_does_on_the_web_reaches_the_ticket() {
    let w = world("tickets-client");
    w.sb.lock().unwrap().next_ticket = Some(5);
    // The comment comes first: the ticket was written again after it.
    w.from_client("ticket_comment", 2, json!({"ticket_id_uid": uid(1), "voice": "client", "author": "Giulia", "text": "Anche qui https://example.com/b", "at": 2000}));
    w.sign_in();
    // A k0 that did not keep tickets had already read past it.
    cloud::set_pulled_to(&w.app, &json!(1));
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "La mappa non si apre\nhttps://jam.dev/c/a", "requester": "Giulia", "requested_at": 1000, "type": null, "title": null}));
    w.round();
    let (code, t) = w.call("GET", "/api/tickets/T4", None);
    assert_eq!(code, 200, "{t}");
    assert_eq!((t["status"].as_str(), t["title"].as_str(), t["requester"].as_str()), (Some("New"), Some("La mappa non si apre"), Some("Giulia")));
    let urls: Vec<&str> = t["links"].as_array().unwrap().iter().map(|l| l["url"].as_str().unwrap()).collect();
    assert_eq!(urls, ["https://jam.dev/c/a", "https://example.com/b"]);
    assert_eq!(t["comments"].as_array().unwrap().len(), 1);

    let (code, t) = w.call("PATCH", "/api/tickets/T4", Some(json!({"status": "Online"})));
    assert_eq!((code, t["status"].as_str()), (200, Some("Online")));
    w.round();
    w.from_client("ticket_event", 3, json!({"ticket_id_uid": uid(1), "kind": "validated", "by": "client", "at": 5000}));
    w.round();
    assert_eq!(w.call("GET", "/api/tickets/T4", None).1["status"], "Validated");
    w.from_client("ticket_event", 4, json!({"ticket_id_uid": uid(1), "kind": "reopened", "by": "client", "at": 6000}));
    w.round();
    w.round();
    assert_eq!(w.call("GET", "/api/tickets/T4", None).1["status"], "New", "reopened, the AI looks at it first");
    assert_eq!(w.outbox(), 0);
    let row = w.sb.lock().unwrap().record(&format!("ticket:{}", uid(1))).cloned().unwrap();
    assert_eq!(row["data"]["status"], "New", "and the client sees it");
}

/// Links taken off and put on while this machine was off: the cloud ends up with the same list.
#[test]
fn links_corrected_from_outside_are_the_same_here_and_in_the_cloud() {
    let w = world("tickets-links");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "Vuota https://example.com/a", "requested_at": 1000}));
    w.round();
    w.round();
    let mut n = 10;
    let mut links = |lists: &[&[&str]]| {
        for l in lists {
            n += 1;
            let data = json!({"links": l.iter().map(|x| format!("https://example.com/{x}")).collect::<Vec<_>>()}).to_string();
            w.from_client("ticket_event", n, json!({"ticket_id_uid": uid(1), "kind": "edited", "by": "api", "who": "Robot", "data": data, "at": n as i64 * 1000}));
        }
        w.round();
        w.round();
        let mut here: Vec<String> =
            w.call("GET", "/api/tickets/T4", None).1["links"].as_array().unwrap().iter().map(|l| l["url"].as_str().unwrap().into()).collect();
        let sb = w.sb.lock().unwrap();
        let mut there: Vec<String> = sb
            .records
            .iter()
            .filter(|(k, r)| k.starts_with("ticket_link:") && r["deleted"] != true)
            .map(|(_, r)| r["data"]["url"].as_str().unwrap().into())
            .collect();
        here.sort();
        there.sort();
        assert_eq!(here, there, "after {lists:?}");
        here.iter().map(|u| u.rsplit_once('/').unwrap().1.to_string()).collect::<Vec<_>>().join("")
    };
    assert_eq!(links(&[&["b"]]), "b", "one for another");
    assert_eq!(links(&[&[], &["b", "c"]]), "bc", "gone and back before anybody looked");
    assert_eq!(links(&[&["c"], &["c", "d"], &["d"]]), "d");
    assert_eq!(links(&[&[]]), "");
    assert_eq!(w.outbox(), 0);
}

#[test]
fn what_a_client_did_while_this_machine_was_off_is_read_in_order_and_once() {
    let w = world("tickets-off");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    // As k0_client_ask writes it (supabase/migrations/20261216150000_k0_people.sql).
    let ticket = json!({"key_num": 4, "space_uid": uid(9), "status": "New", "source": "portal", "requester": "Anna", "requester_id": uid(8),
        "title": "", "original": "La mappa è vuota", "type": "", "module": "Map", "blocking": 1, "blocking_scope": "everyone",
        "requested_at": 1000, "created_at": 1000, "updated_at": 1000});
    w.from_client("ticket", 1, ticket);
    w.round();
    let (_, t) = w.call("GET", "/api/tickets/T4", None);
    assert_eq!((t["status"].as_str(), t["blocking"].as_bool(), t["space_uid"].as_str()), (Some("New"), Some(true), Some(uid(9).as_str())), "{t}");
    w.call("PATCH", "/api/tickets/T4", Some(json!({"status": "Online"})));
    w.round();

    let event = |n: u32, kind: &str, at: i64| w.from_client("ticket_event", n, json!({"ticket_id_uid": uid(1), "kind": kind, "status": "", "by": "client", "at": at}));
    // It works, then it does not, and only then does this machine wake up.
    event(2, "validated", 5000);
    event(3, "reopened", 6000);
    w.from_client("ticket_comment", 4, json!({"ticket_id_uid": uid(1), "voice": "client", "author": "Anna", "text": "Di nuovo vuota", "at": 6000}));
    w.round();
    let (_, t) = w.call("GET", "/api/tickets/T4", None);
    assert_eq!((t["status"].as_str(), t["last_comment"]["text"].as_str()), (Some("New"), Some("Di nuovo vuota")), "{t}");

    // Read once: back Online, and everything asked for again from the start, it stays there.
    w.call("PATCH", "/api/tickets/T4", Some(json!({"status": "Online"})));
    w.round();
    cloud::set_pulled_to(&w.app, &json!(0));
    w.round();
    w.round();
    assert_eq!(w.call("GET", "/api/tickets/T4", None).1["status"], "Online");
    let row = w.sb.lock().unwrap().record(&format!("ticket_event:{}", uid(3))).cloned().unwrap();
    assert!(row["data"]["settled_at"].is_i64(), "the cloud hears that it was read: {row}");

    // A program corrects it and closes it while nobody looks: read in order, once, and the cloud
    // hears who it was.
    w.from_client("ticket_event", 6, json!({"ticket_id_uid": uid(1), "kind": "edited", "status": "", "by": "api", "who": "Robot",
        "data": "{\"title\":\"Empty map\",\"links\":[\"https://jam.dev/c/a\"]}", "at": 6400}));
    w.from_client("ticket_event", 7, json!({"ticket_id_uid": uid(1), "kind": "closed", "status": "", "by": "api", "who": "Robot", "at": 6500}));
    w.round();
    let (_, t) = w.call("GET", "/api/tickets/T4", None);
    assert_eq!(
        (t["status"].as_str(), t["title"].as_str(), t["links"][0]["label"].as_str()),
        (Some("Closed"), Some("Empty map"), Some("Jam")),
        "{t}"
    );
    w.call("PATCH", "/api/tickets/T4", Some(json!({"title": "Map, empty", "status": "Online"})));
    w.round();
    cloud::set_pulled_to(&w.app, &json!(0));
    w.round();
    let (_, t) = w.call("GET", "/api/tickets/T4", None);
    assert_eq!((t["status"].as_str(), t["title"].as_str()), (Some("Online"), Some("Map, empty")), "{t}");
    let row = w.sb.lock().unwrap().record(&format!("ticket_event:{}", uid(6))).cloned().unwrap();
    assert!(row["data"]["settled_at"].is_i64() && row["data"]["who"] == "Robot" && row["data"]["data"].is_string(), "{row}");

    // One that was closed can be taken up again.
    w.call("PATCH", "/api/tickets/T4", Some(json!({"status": "Closed"})));
    w.round();
    event(5, "reopened", 7000);
    w.round();
    assert_eq!(w.call("GET", "/api/tickets/T4", None).1["status"], "New");
}

#[test]
fn a_clients_files_come_down_to_this_machine() {
    let w = world("tickets-files");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "Guarda", "requested_at": 1000}));
    let file = |n: u32, name: &str, path: &str, size: i64| {
        w.from_client("ticket_attachment", n, json!({"ticket_id_uid": uid(1), "name": name, "mime": "image/png", "size": size, "storage_path": path, "at": 1000}));
    };
    file(2, "../../../fuori.png", "ws1/a b.png", 3);
    w.sb.lock().unwrap().files.push(("ws1/a%20b.png".into(), b"png".to_vec()));
    w.round();
    let a = w.file_of("T4");
    let path = std::path::PathBuf::from(a["local_path"].as_str().unwrap_or_else(|| panic!("{a}")));
    assert_eq!(path, w.app.cfg.k0_home.join("cache/attachments").join(uid(1)).join(format!("{}.png", uid(2))));
    assert_eq!(std::fs::read(&path).unwrap(), b"png");
    w.round();
    let up = w.sb.lock().unwrap().record(&format!("ticket_attachment:{}", uid(2))).cloned().unwrap();
    assert_eq!((w.outbox(), up["machine"].as_str()), (0, Some("portal")), "where it is here is nobody else's business");

    // One that is not there says so, and does not stop the rest of the board.
    w.app.db.lock().unwrap().run("DELETE FROM ticket_attachment", &[]).unwrap();
    for (path, name) in [("ws1/gone.png", "HTTP 404"), ("../../auth/v1/user", "not where")] {
        file(3, "x.png", path, 3);
        w.app.db.lock().unwrap().run("DELETE FROM ticket_attachment", &[]).unwrap();
        w.app.db.lock().unwrap().run("DELETE FROM outbox", &[]).unwrap();
        w.round();
        let a = w.file_of("T4");
        assert!(a["trouble"].as_str().unwrap_or("").contains(name) && a["local_path"].is_null(), "{a}");
    }
    w.app.db.lock().unwrap().run("DELETE FROM ticket_attachment", &[]).unwrap();
    w.app.db.lock().unwrap().run("DELETE FROM outbox", &[]).unwrap();
    file(4, "big.mov", "ws1/big.mov", 900_000_000);
    w.round();
    assert!(w.file_of("T4")["trouble"].as_str().unwrap().contains("25 MB"));
}

/// Stories enough to fill `n` rows of the cloud, from another machine.
fn crowd(w: &World, from: u32, n: u32) {
    for i in 0..n {
        w.from_client("story", from + i, json!({"title": format!("S{i}"), "key_num": 1000 + from + i, "project_path": "/x", "state": "Backlog", "created_at": 1, "updated_at": 1}));
    }
}

#[test]
fn a_mac_just_woken_listens_before_it_validates() {
    let w = world("tickets-woken");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "x", "requested_at": 1000}));
    w.round();
    w.call("PATCH", "/api/tickets/T4", Some(json!({"status": "Online"})));
    w.round();
    let day = 86_400_000;
    let status = || w.call("GET", "/api/tickets/T4", None).1["status"].as_str().unwrap().to_string();
    // Eight days asleep; the client wrote yesterday, and nothing has come down yet.
    w.app.db.lock().unwrap().run("UPDATE ticket_event SET at = at - 8 * 86400000", &[]).unwrap();
    w.from_client("ticket_comment", 2, json!({"ticket_id_uid": uid(1), "voice": "client", "text": "Provo domani", "at": js::now() - day}));
    k0_server::services::tickets::woke(&w.app);
    let tick = || drop(k0_server::tick::tick_locked(&w.app, &w.app.db.lock().unwrap()));
    tick();
    assert_eq!(status(), "Online", "not before the cloud has been heard");
    w.round();
    tick();
    assert_eq!(status(), "Online", "the client wrote yesterday");
    // Had nobody written, it would be.
    w.app.db.lock().unwrap().run("DELETE FROM ticket_comment", &[]).unwrap();
    w.round();
    w.app.pace.last_run.lock().unwrap().remove("tickets");
    tick();
    assert_eq!(status(), "Validated");
}

#[test]
fn a_ticket_that_comes_before_its_story_is_tied_to_it() {
    let w = world("tickets-before-story");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "x", "requested_at": 1000, "story_id_uid": uid(900), "settled_at": 5}));
    w.from_client("ticket_comment", 2, json!({"ticket_id_uid": uid(1), "voice": "client", "text": "y", "at": 2000}));
    crowd(&w, 100, 500);
    crowd(&w, 900, 1);
    w.sb.lock().unwrap().page = 500;
    w.sign_in();
    w.round();
    let t = w.call("GET", "/api/tickets/T4", None).1;
    assert_eq!((t["story"]["key"].as_str(), t["comments"].as_array().map(Vec::len)), (Some("K1900"), Some(1)), "{t}");
    w.round();
    let up = w.sb.lock().unwrap().record(&format!("ticket:{}", uid(1))).cloned().unwrap();
    assert_eq!(up["data"]["story_id_uid"], uid(900), "and the cloud never hears otherwise");
}

#[test]
fn what_waits_for_its_ticket_waits_past_the_round() {
    let w = world("tickets-long-way");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.from_client("ticket_comment", 2, json!({"ticket_id_uid": uid(1), "voice": "client", "text": "prima", "at": 2000}));
    crowd(&w, 100, 10_100);
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "x", "requested_at": 1000}));
    w.sb.lock().unwrap().page = 500;
    w.sign_in();
    w.round();
    assert_eq!(w.call("GET", "/api/tickets/T4", None).0, 404, "not all down yet");
    // Closed and opened again half way: what was waiting is still here.
    k0_server::services::tickets::woke(&w.app);
    w.round();
    let t = w.call("GET", "/api/tickets/T4", None).1;
    assert_eq!(t["comments"].as_array().map(Vec::len), Some(1), "{t}");
}

#[test]
fn a_ticket_whose_story_comes_rounds_later_keeps_its_link() {
    let w = world("tickets-story-later");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    // Settled already: only what is changed here goes up.
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "x", "title": "x", "requested_at": 1000, "story_id_uid": uid(900), "settled_at": 5}));
    w.from_client("ticket_comment", 2, json!({"ticket_id_uid": uid(1), "voice": "client", "text": "y", "at": 2000}));
    w.round();
    let t = w.call("GET", "/api/tickets/T4", None).1;
    assert_eq!((t["title"].as_str(), t["comments"].as_array().map(Vec::len)), (Some("x"), Some(1)), "seen meanwhile: {t}");
    assert!(t["story"].is_null(), "{t}");

    w.call("PATCH", "/api/tickets/T4", Some(json!({"title": "Changed here"})));
    w.round();
    let up = w.sb.lock().unwrap().record(&format!("ticket:{}", uid(1))).cloned().unwrap();
    assert_eq!((up["data"]["title"].as_str(), &up["data"]["story_id_uid"]), (Some("Changed here"), &json!(uid(900))));

    // Signing in again sends the whole board up before anything comes down.
    w.call("POST", "/api/cloud/logout", None);
    w.sign_in();
    w.round();
    assert_eq!(w.link_up(1), uid(900));

    crowd(&w, 900, 1);
    w.round();
    let t = w.call("GET", "/api/tickets/T4", None).1;
    assert_eq!((t["story"]["key"].as_str(), t["title"].as_str()), (Some("K1900"), Some("Changed here")), "{t}");
    assert_eq!((w.early(), w.outbox()), (0, 0), "nothing waits, and the cloud knew already");
    w.call("PATCH", "/api/tickets/T4", Some(json!({"title": "Again"})));
    w.round();
    assert_eq!(w.link_up(1), uid(900));
}

#[test]
fn what_comes_rounds_before_its_ticket_is_kept_for_it() {
    let w = world("tickets-parts-first");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    w.from_client("ticket_comment", 2, json!({"ticket_id_uid": uid(1), "voice": "client", "text": "prima", "at": 2000}));
    w.from_client("ticket_attachment", 3, json!({"ticket_id_uid": uid(1), "name": "a.png", "size": 1, "storage_path": "ws1/a.png", "at": 2000}));
    w.from_client("ticket_event", 4, json!({"ticket_id_uid": uid(1), "kind": "validated", "by": "client", "at": 5000}));
    w.round();
    w.round();
    assert_eq!((w.early(), w.outbox()), (3, 0));
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "x", "requested_at": 1000, "status": "Online"}));
    w.round();
    let t = w.call("GET", "/api/tickets/T4", None).1;
    let many = |k: &str| t[k].as_array().map(Vec::len);
    assert_eq!((many("comments"), many("attachments"), t["status"].as_str()), (Some(1), Some(1), Some("Validated")), "{t}");
    assert_eq!(w.early(), 0);
}

#[test]
fn what_waits_for_something_that_never_comes_does_no_harm() {
    let w = world("tickets-never");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    for n in [1, 2] {
        w.from_client("ticket", n, json!({"key_num": n, "original": "x", "requested_at": 1000, "story_id_uid": uid(900)}));
    }
    w.from_client("ticket_comment", 3, json!({"ticket_id_uid": uid(8), "voice": "client", "text": "y", "at": 2000}));
    w.round();
    w.gone("story", 900);
    w.gone("ticket", 8);
    w.round();
    w.call("PATCH", "/api/tickets/T1", Some(json!({"status": "Accepted"})));
    w.round();
    assert_eq!(w.call("GET", "/api/tickets/T1", None).1["status"], "Accepted");
    assert_eq!(w.link_up(1), uid(900), "not for this machine to undo");
    assert_eq!(w.early(), 2, "the comment went with its ticket; the two links stay");

    // Taken off its story on purpose, or put on another: that is said, and lasts.
    let s = w.story("Here", None);
    w.round();
    let k = key(&w.get(id(&s)));
    w.call("PATCH", "/api/tickets/T1", Some(json!({"story_key": null})));
    w.call("PATCH", "/api/tickets/T2", Some(json!({"story_key": k})));
    w.round();
    assert_eq!(w.link_up(1), Value::Null);
    let other = w.link_up(2);
    assert!(other.is_string() && other != uid(900), "{other}");
    crowd(&w, 900, 1);
    w.round();
    assert!(w.call("GET", "/api/tickets/T1", None).1["story"].is_null());
    assert_eq!(w.call("GET", "/api/tickets/T2", None).1["story"]["key"], k);
}

#[test]
fn a_number_the_cloud_gave_is_never_given_again() {
    let w = world("tickets-counter-late");
    w.call("POST", "/api/tickets", Some(json!({"project_path": w.repo, "title": "Made here"})));
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "From the client", "requested_at": 1000}));
    w.sign_in();
    // The counter does not answer, the rows come down all the same.
    w.round();
    assert_eq!(w.call("GET", "/api/tickets/T4", None).0, 200);
    w.sb.lock().unwrap().next_ticket = Some(5);
    k0_server::services::tickets::woke(&w.app);
    w.round();
    w.round();
    let title = |t: &str| w.call("GET", &format!("/api/tickets/{t}"), None).1["title"].clone();
    assert_eq!((title("T4"), title("T5")), (json!("From the client"), json!("Made here")));
    let sb = w.sb.lock().unwrap();
    assert_eq!(sb.record(&format!("ticket:{}", uid(1))).unwrap()["data"]["key_num"], 4);
    assert_eq!(sb.next_ticket, Some(6), "one number was asked for");
}

#[test]
fn signed_out_nothing_is_validated_until_signed_in_again() {
    let w = world("tickets-signed-out");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "x", "requested_at": 1000}));
    w.round();
    w.call("PATCH", "/api/tickets/T4", Some(json!({"status": "Online"})));
    w.round();
    w.app.db.lock().unwrap().run("UPDATE ticket_event SET at = at - 8 * 86400000", &[]).unwrap();
    let tick = || {
        w.app.pace.last_run.lock().unwrap().remove("tickets");
        k0_server::tick::tick_locked(&w.app, &w.app.db.lock().unwrap());
        w.call("GET", "/api/tickets/T4", None).1["status"].clone()
    };
    w.call("POST", "/api/cloud/logout", None);
    assert_eq!(tick(), "Online");
    w.sign_in();
    w.round();
    assert_eq!(tick(), "Validated");
}

#[test]
fn a_file_that_never_answers_holds_nobody_up() {
    let w = world("tickets-stuck-file");
    w.sign_in();
    {
        let mut sb = w.sb.lock().unwrap();
        sb.next_ticket = Some(5);
        sb.deposits = Some(vec![]);
        sb.stuck = vec!["ws1/a.png".into()];
        sb.files.push(("ws1/b.png".into(), b"b".to_vec()));
    }
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "x", "requested_at": 1000}));
    for (n, f) in [(2, "a"), (3, "b")] {
        w.from_client("ticket_attachment", n, json!({"ticket_id_uid": uid(1), "name": format!("{f}.png"), "size": 1, "storage_path": format!("ws1/{f}.png"), "at": n}));
    }
    w.round();
    w.round();
    let files = w.call("GET", "/api/tickets/T4", None).1["attachments"].clone();
    assert!(files[0]["local_path"].is_null() && files[0]["trouble"].is_string(), "{files}");
    assert!(files[1]["local_path"].is_string(), "the next one came: {files}");
    let asked = w.sb.lock().unwrap().calls.iter().filter(|c| c.ends_with("k0_take_deposits")).count();
    assert_eq!(asked, 2, "and stories from outside were asked for each time");
}

// ── A problem with k0, reported ──────────────────────────────────────────────

impl World {
    fn takes_reports(&self) {
        self.sb.lock().unwrap().reports = Some(vec![]);
    }
    fn waiting(&self) -> usize {
        self.call("GET", "/api/report?text=no", None).1["waiting"].as_array().unwrap().len()
    }
    /// The next round tries again whatever waits, as if half a minute had gone by: a k0 just opened.
    fn opened_again(&self) -> Arc<App> {
        let app = App::open_with(Config { cloud: true, ..Config::scratch(&self.dir) }, self.fake.clone()).unwrap();
        cloud::use_endpoint(&app, "https://cloud.test", "sb_publishable_test");
        app
    }
}

#[test]
fn a_problem_goes_with_its_note_and_the_text_that_was_shown() {
    let w = world("report");
    w.takes_reports();
    w.story("The secret title of a story", None);
    assert_eq!(w.call("GET", "/api/report", None).1["account"], "out");
    assert_eq!(w.call("POST", "/api/report", Some(json!({"note": "x"}))).0, 401, "nobody reports without an account");
    assert!(w.sb.lock().unwrap().calls.iter().all(|c| !c.contains("report")) && w.waiting() == 0);

    // Signed in and not let in yet is enough.
    w.sb.lock().unwrap().approved = false;
    w.sign_in();
    let (_, shown) = w.call("GET", "/api/report", None);
    assert_eq!(shown["account"], "waiting");
    let text = shown["text"].as_str().unwrap();
    assert!(text.starts_with(&format!("k0 {}\n", env!("CARGO_PKG_VERSION"))) && text.contains("Account: signed in, waiting to be let in\n"), "{text}");
    assert!(text.contains("Board: 1 stories") && !text.contains("secret") && !text.contains("someone@example.com"), "{text}");
    assert!(w.sb.lock().unwrap().reports.as_ref().unwrap().is_empty(), "looking sends nothing");

    let (code, sent) = w.call("POST", "/api/report", Some(json!({"note": "  The map is empty.  ", "text": text})));
    assert_eq!((code, &sent["state"], &sent["key"]), (200, &json!("sent"), &json!("T1")));
    let id = sent["id"].as_str().unwrap();
    assert_eq!(sent["url"], format!("https://k0-board.com/app/requests.html#sp1/{id}"));
    {
        let sb = w.sb.lock().unwrap();
        assert_eq!(sb.reports.as_ref().unwrap()[0]["note"], "The map is empty.");
        assert_eq!(String::from_utf8(sb.files[0].1.clone()).unwrap(), text, "word for word");
        assert_eq!((sb.attached.len(), &sb.attached[0]["name"]), (1, &json!("k0-report.txt")));
    }
    let (_, now) = w.call("GET", "/api/report?text=no", None);
    assert_eq!((&now["text"], &now["sent"][0]["key"], now["waiting"].as_array().unwrap().len()), (&Value::Null, &json!("T1"), 0));
    let kept = std::fs::read_to_string(w.app.cfg.k0_home.join("reports").join(format!("{id}.json"))).unwrap();
    assert!(!kept.contains("map is empty"), "its words do not stay here: {kept}");
    assert_eq!(w.call("POST", "/api/report", Some(json!({"note": "x".repeat(10_001)}))).0, 400);
}

#[test]
fn with_no_network_it_waits_and_leaves_by_itself_once() {
    let w = world("report-offline");
    w.takes_reports();
    w.sign_in();
    w.sb.lock().unwrap().up = false;
    let (code, said) = w.call("POST", "/api/report", Some(json!({"note": ""})));
    assert_eq!((code, &said["state"], &said["why"]), (200, &json!("waiting"), &json!("k0 Cloud cannot be reached.")));
    sync::round(&w.app);
    assert_eq!(w.waiting(), 1);

    // k0 is closed and opened again; the network is back, but the file does not get there at first.
    {
        let mut sb = w.sb.lock().unwrap();
        sb.up = true;
        sb.stuck.push("every file".into());
    }
    let again = w.opened_again();
    sync::round(&again);
    assert_eq!((w.waiting(), w.sb.lock().unwrap().reports.as_ref().unwrap().len()), (1, 1), "the request is there, its file is not");
    w.sb.lock().unwrap().stuck.clear();
    let again = w.opened_again();
    sync::round(&again);
    sync::round(&again);
    let sb = w.sb.lock().unwrap();
    assert_eq!((sb.reports.as_ref().unwrap().len(), sb.files.len(), sb.attached.len()), (1, 1, 1), "one request, one file");
    drop(sb);
    assert_eq!(w.waiting(), 0);
}

#[test]
fn a_cloud_without_that_door_keeps_the_report_here() {
    let w = world("report-old-cloud");
    w.sign_in();
    let (_, said) = w.call("POST", "/api/report", Some(json!({"note": "x"})));
    assert_eq!((&said["state"], &said["why"]), (&json!("waiting"), &json!("k0 Cloud is not taking reports yet.")));
    assert_eq!(w.waiting(), 1);
}

#[test]
fn a_file_taken_away_in_the_cloud_goes_from_here_too() {
    let w = world("report-swept");
    w.sb.lock().unwrap().next_ticket = Some(5);
    w.sign_in();
    w.from_client("ticket", 1, json!({"key_num": 4, "original": "x", "requested_at": 1000}));
    let row = |n: u32| json!({"ticket_id_uid": uid(1), "name": "k0-report.txt", "mime": "text/plain", "size": 4, "storage_path": format!("ws1/{}/{}", uid(1), uid(n)), "at": 1});
    w.sb.lock().unwrap().files.push((format!("ws1/{}/{}", uid(1), uid(9)), b"text".to_vec()));
    w.from_client("ticket_attachment", 9, row(9));
    w.round();
    let file = w.app.cfg.k0_home.join("cache/attachments").join(uid(1)).join(format!("{}.txt", uid(9)));
    assert!(file.is_file(), "{}", file.display());
    w.gone("ticket_attachment", 9);
    w.round();
    assert!(!file.exists());
    w.round();
    let there = w.sb.lock().unwrap().record(&format!("ticket_attachment:{}", uid(9))).cloned().unwrap();
    assert_eq!((&there["deleted"], &there["machine"]), (&json!(true), &json!("portal")), "and it is not put back");
}
