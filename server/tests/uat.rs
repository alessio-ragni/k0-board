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
