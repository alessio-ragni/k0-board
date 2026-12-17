//! K1764 over the backlog door: the UAT of a story, its risks, its steps and their pictures.
//! In-process, on a scratch app with the fake runner.

use k0_server::testing::scratch;
use serde_json::json;

#[test]
fn the_uat_door() {
    let s = scratch("uat");
    let repo = s.repo("repo");
    let (code, v) = s.call("POST", "/api/backlog/story", Some(json!({"project_path": repo, "title": "Shop"})));
    assert_eq!(code, 200, "{v}");
    let sid = v["id"].as_i64().unwrap();
    let url = format!("/api/backlog/story/{sid}/uat");

    assert_eq!(s.call("GET", &url, None), (200, json!({"none": true})));
    assert_eq!(s.call("PATCH", &url, Some(json!({"state": "ready"}))), (404, json!({"error": "This story has no UAT"})));
    let (code, v) = s.call("POST", &url, Some(json!({"parts": []})));
    assert_eq!(code, 400, "{v}");
    let (code, v) = s.call("POST", &url, Some(json!({"parts": [{"title": "One", "steps": [{"action": "Press"}]}]})));
    assert_eq!((code, v), (400, json!({"error": "Step 1.1 does not say what has to be seen: send `expect`."})));

    let (code, u) = s.call("POST", &url, Some(json!({"title": "Shop", "risks": "It buys.", "parts": [{"title": "One", "steps": [
        {"action": "Look", "expect": "A shop"}, {"action": "Buy", "expect": "A receipt", "touches": "test"}]}]})));
    assert_eq!(code, 200, "{u}");
    let step = |i: usize| format!("/api/backlog/uat/step/{}", u["parts"][0]["steps"][i]["id"]);
    let (code, v) = s.call("PATCH", &url, Some(json!({"state": "ready"})));
    assert_eq!((code, v["state"].as_str()), (200, Some("ready")));

    // The risks first.
    let (code, v) = s.call("PATCH", &step(1), Some(json!({"state": "doing"})));
    assert_eq!((code, v["risks"].as_bool()), (409, Some(true)), "{v}");
    let (code, v) = s.call("POST", &format!("{url}/accept"), Some(json!({})));
    assert!(code == 200 && v["risks_accepted_at"].is_i64(), "{v}");
    assert_eq!(s.call("PATCH", &step(1), Some(json!({"state": "doing"}))).0, 200);

    // A picture is one of this UAT's, and nothing else on the computer.
    let folder = std::path::PathBuf::from(v["pictures"].as_str().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("1.png"), b"x").unwrap();
    std::fs::write(folder.parent().unwrap().join("secret.png"), b"x").unwrap();
    for bad in ["/etc/hosts", "../secret.png", "nothing.png"] {
        assert_eq!(s.call("PATCH", &step(0), Some(json!({"state": "pass", "shot": bad}))).0, 400, "{bad}");
    }
    let (code, v) = s.call("PATCH", &step(0), Some(json!({"state": "pass", "shot": "1.png", "note": "There"})));
    assert!(code == 200 && v["shot"].as_str().unwrap().ends_with("1.png") && v["label"] == "1.1", "{v}");
    assert_eq!(s.call("PATCH", "/api/backlog/uat/step/999", Some(json!({"state": "pass"}))).0, 404);

    let (_, v) = s.call("GET", &format!("/api/backlog/story/{sid}"), None);
    assert_eq!((v["uat"]["passed"].as_i64(), v["uat"]["doing"].as_i64(), v["uat"]["state"].as_str()), (Some(1), Some(1), Some("running")));
    let (_, v) = s.call("GET", &format!("/api/backlog/story/{sid}/whereabouts"), None);
    assert_eq!(v["uat"]["total"], 2);

    assert_eq!(s.call("DELETE", &url, None).0, 200);
    assert_eq!(s.call("GET", &url, None), (200, json!({"none": true})));
    assert!(!folder.exists(), "its pictures go with it");
}

/// The pictures go a month after the story is closed; how the steps went stays.
#[test]
fn old_pictures_go_and_the_uat_stays() {
    let s = scratch("uat-old");
    let repo = s.repo("repo");
    let sid = s.call("POST", "/api/backlog/story", Some(json!({"project_path": repo, "title": "Shop"}))).1["id"].as_i64().unwrap();
    let url = format!("/api/backlog/story/{sid}/uat");
    let (_, u) = s.call("POST", &url, Some(json!({"state": "ready", "parts": [{"title": "One", "steps": [{"action": "Look", "expect": "A shop"}]}]})));
    let folder = std::path::PathBuf::from(u["pictures"].as_str().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("1.1.png"), b"x").unwrap();
    let step = format!("/api/backlog/uat/step/{}", u["parts"][0]["steps"][0]["id"]);
    assert_eq!(s.call("PATCH", &step, Some(json!({"state": "pass", "shot": "1.1.png", "note": "There"}))).0, 200);
    let pass = |closed: Option<i64>| {
        let db = s.app.db.lock().unwrap();
        let when = closed.map_or("NULL".to_string(), |d| (k0_core::js::now() - d * 86_400_000).to_string());
        db.run(&format!("UPDATE story SET completed_at = {when} WHERE id = {sid}"), &[]).unwrap();
        k0_server::api::forget_old_pictures(&s.app, &db);
    };
    for still in [None, Some(29)] {
        pass(still);
        assert!(folder.join("1.1.png").exists(), "{still:?}");
    }
    pass(Some(31));
    assert!(!folder.exists());
    let (_, u) = s.call("GET", &url, None);
    let left = &u["parts"][0]["steps"][0];
    assert_eq!((left["shot"].as_str(), left["state"].as_str(), left["note"].as_str(), u["counts"]["pictures"].as_i64()), (Some(""), Some("pass"), Some("There"), Some(0)));
}

/// One call with everything a session needs to begin.
#[test]
fn a_story_in_one_call() {
    let s = scratch("brief");
    let repo = s.repo("repo");
    let (_, v) = s.call("POST", "/api/backlog/story", Some(json!({"project_path": repo, "title": "Shop", "body": "Sell things."})));
    let (sid, key) = (v["id"].as_i64().unwrap(), v["key"].as_str().unwrap().to_string());
    assert_eq!(s.call("POST", &format!("/api/backlog/story/{sid}/decision"), Some(json!({"text": "Cards only", "source": "chat"}))).0, 200);
    for i in 0..15 {
        s.call("POST", &format!("/api/backlog/story/{sid}/log"), Some(json!({"text": format!("line {i}")})));
    }
    let (code, b) = s.call("GET", &format!("/api/backlog/brief?key={key}"), None);
    assert_eq!((code, b["id"].as_i64(), b["key"].as_str(), b["body"].as_str()), (200, Some(sid), Some(key.as_str()), Some("Sell things.")), "{b}");
    assert_eq!((b["decisions"][0]["label"].as_str(), b["decisions"][0]["text"].as_str()), (Some("D1"), Some("Cards only")));
    assert_eq!((b["log"].as_array().unwrap().len(), b["log"][11]["text"].as_str(), b["log_before"].as_i64()), (12, Some("line 14"), Some(3)));
    assert!(b.get("plan").is_none() && b.get("checks").is_none(), "what is empty is left out: {b}");
    let whole = s.call("GET", &format!("/api/backlog/story/{sid}"), None).1.to_string().len() + s.call("GET", &format!("/api/backlog?repo={repo}"), None).1.to_string().len();
    assert!(b.to_string().len() * 2 < whole, "less than half of the two it stands for");
    for wrong in ["key=K99999", "key=shop", "pid=1", ""] {
        let (code, v) = s.call("GET", &format!("/api/backlog/brief?{wrong}"), None);
        assert_eq!((code, v["nothing"].as_bool()), (404, Some(true)), "{wrong}: {v}");
    }
}

/// `/k0-done` in one call: closed when nothing stands in the way, only told when something does.
#[test]
fn closed_at_once_unless_something_stands_in_the_way() {
    let s = scratch("unless-ready");
    let repo = s.repo("repo");
    let story = |title: &str, body: &str| {
        s.call("POST", "/api/backlog/story", Some(json!({"project_path": repo, "title": title, "body": body}))).1
    };
    let finish = |key: &serde_json::Value| s.call("POST", "/api/backlog/finish", Some(json!({"key": key, "repo": repo, "dry": "unless-ready", "when": "now"})));
    let plain = story("Plain", "");
    let (code, v) = finish(&plain["key"]);
    assert_eq!((code, v["done"].as_bool()), (200, Some(true)), "{v}");

    let handed = story("Handed", "## Handover\n\n- From: api · K1 · session x");
    let (_, v) = finish(&handed["key"]);
    assert_eq!((v["dry"].as_bool(), v["handover"].as_bool(), v["done"].as_bool()), (Some(true), Some(true), None), "{v}");

    let decided = story("Decided", "");
    s.call("POST", &format!("/api/backlog/story/{}/decision", decided["id"]), Some(json!({"text": "Cards only", "source": "chat"})));
    let (_, v) = finish(&decided["key"]);
    assert_eq!((v["dry"].as_bool(), v["verified"].as_bool()), (Some(true), Some(false)), "never checked: {v}");
    let (_, v) = s.call("GET", &format!("/api/backlog/story/{}", decided["id"]), None);
    assert_ne!(v["story"]["state"], "Done");
}
