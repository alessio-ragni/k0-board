//! K1677 over the backlog door: putting a story or an epic aside only with a reason, decisions with
//! a kind and a later story found by its key, the roadmap of a repository and the whereabouts of a
//! story. In-process, on a scratch app with the fake runner.

use k0_server::testing::scratch;
use serde_json::json;

#[test]
fn the_roadmap_door() {
    let s = scratch("roadmap");
    let repo = s.repo("repo");
    let (code, epic) = s.call(
        "POST",
        "/api/backlog/epic",
        Some(json!({"project_path": repo, "title": "Accounts", "body": "People sign in."})),
    );
    assert_eq!(code, 200, "{epic}");
    let eid = epic["id"].as_i64().unwrap();
    let mk = |title: &str| {
        let (c, v) =
            s.call("POST", "/api/backlog/story", Some(json!({"project_path": repo, "title": title, "epic_key": "K1"})));
        assert_eq!(c, 200, "{v}");
        v["id"].as_i64().unwrap()
    };
    let a = mk("Sign in"); // K2
    let b = mk("Tables"); // K3
    let later = mk("Admin view"); // K4
    let (code, v) = s.call("POST", "/api/backlog/dependency", Some(json!({"story_id": a, "depends_on": b})));
    assert_eq!(code, 200, "{v}");

    // Put aside only with a reason, through either door.
    let (code, v) = s.call("PATCH", &format!("/api/backlog/story/{later}"), Some(json!({"state": "Postponed"})));
    assert_eq!(
        (code, v),
        (400, json!({"error": "A postponed or discarded story needs a reason: send `reason` with the state."}))
    );
    let (code, v) = s.call(
        "PATCH",
        &format!("/api/backlog/story/{later}"),
        Some(json!({"state": "Postponed", "reason": "After the release"})),
    );
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["state"], "Postponed");
    assert_eq!(v["state_reason"], "After the release");
    let (code, v) = s.call("PATCH", &format!("/api/story/{later}"), Some(json!({"state": "Discarded"})));
    assert_eq!(code, 400, "{v}");
    let (code, v) =
        s.call("PATCH", &format!("/api/backlog/epic/{eid}"), Some(json!({"state": "Discarded", "reason": ""})));
    assert_eq!(
        (code, v),
        (400, json!({"error": "A postponed or discarded epic needs a reason: send `reason` with the state."}))
    );

    // Decisions with a kind; the later story by its key, in the epic's repository.
    let url = format!("/api/backlog/epic/{eid}/decision");
    let (code, v) = s.call("POST", &url, Some(json!({"text": "No admin view now", "kind": "out", "later_key": "K4"})));
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["kind"].clone(), v["later_key"].clone(), v["later_state"].clone()),
        (json!("out"), json!("K4"), json!("Postponed"))
    );
    let (code, v) = s.call("POST", &url, Some(json!({"text": "x", "kind": "out", "later_key": "K99"})));
    assert_eq!((code, v), (400, json!({"error": "There is no K99 here"})));
    let (code, v) = s.call("POST", &url, Some(json!({"text": "x", "kind": "theme"})));
    assert_eq!((code, v), (400, json!({"error": "A theme decision says which theme: costs, alarms or privacy."})));
    let (code, v) =
        s.call("POST", &format!("/api/backlog/story/{a}/decision"), Some(json!({"text": "x", "later_key": "K4"})));
    assert_eq!((code, v), (400, json!({"error": "Only a decision of kind out says which story it went to later."})));
    let (code, v) = s.call(
        "POST",
        &url,
        Some(json!({"text": "Nothing about anybody is kept", "kind": "theme", "theme": "privacy"})),
    );
    assert_eq!(code, 200, "{v}");

    // The roadmap.
    let (code, v) = s.call("GET", "/api/backlog/roadmap", None);
    assert_eq!(code, 400, "{v}");
    let (code, v) = s.call("GET", "/api/backlog/roadmap?repo=/nowhere/at/all", None);
    assert_eq!((code, v), (400, json!({"error": "That is not a repository k0 can put a backlog in."})));
    let (code, r) = s.call("GET", &format!("/api/backlog/roadmap?repo={repo}"), None);
    assert_eq!(code, 200, "{r}");
    assert_eq!(r["repo_name"], "repo");
    let e = &r["epics"][0];
    let keys: Vec<&str> = e["stories"].as_array().unwrap().iter().map(|x| x["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["K3", "K2"], "a story comes after the one it waits on");
    assert_eq!(e["stories"][1]["deps"], json!(["K3"]));
    assert_eq!(e["stories"][1]["blocked"], true);
    assert_eq!(e["progress"], json!({"done": 0, "total": 2}), "the postponed story is not counted");
    assert_eq!(e["out"][0]["later_key"], "K4");
    assert_eq!(e["out"][0]["label"], "K1·D1");
    assert_eq!(e["themes"][0], json!({"theme": "costs", "decisions": []}));
    assert_eq!(e["themes"][2]["decisions"], json!([{"label": "K1·D2", "text": "Nothing about anybody is kept"}]));
    assert_eq!(r["out"]["stories"][0]["key"], "K4");
    assert_eq!(r["out"]["stories"][0]["reason"], "After the release");
    assert_eq!(r["out"]["stories"][0]["epic_key"], "K1");
    assert_eq!(r["out"]["epics"], json!([]));

    // Where a story sits.
    let (code, w) = s.call("GET", &format!("/api/backlog/story/{a}/whereabouts"), None);
    assert_eq!(code, 200, "{w}");
    assert_eq!(w["story"]["key"], "K2");
    assert_eq!(w["epic"]["key"], "K1");
    assert_eq!(w["before"][0]["key"], "K3");
    assert_eq!(w["before"][0]["project_path"], repo.as_str());
    assert_eq!(w["after"], json!([]));
    assert_eq!(w["handovers"], json!({"from": null, "to": []}));
    assert_eq!(w["out"][0]["text"], "No admin view now");
    let (code, v) = s.call("GET", "/api/backlog/story/999/whereabouts", None);
    assert_eq!((code, v), (404, json!({"error": "Story not found"})));

    // The board carries the reason, and the story view the kinds.
    let (code, board) = s.call("GET", "/api/board", None);
    assert_eq!(code, 200);
    let on_board = board["stories"].as_array().unwrap().iter().find(|x| x["id"] == later).cloned().unwrap();
    assert_eq!(on_board["state_reason"], "After the release");
    let (_, view) = s.call("GET", &format!("/api/backlog/story/{a}"), None);
    assert_eq!(view["decisions"][0]["kind"], "out");
    assert_eq!(view["decisions"][1]["theme"], "privacy");
}
