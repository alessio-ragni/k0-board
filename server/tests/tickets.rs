//! K1274 over the tickets' door: opening one, moving it with its story, and what is refused.
//! In-process, on a scratch app with the fake runner.

use k0_server::testing::scratch;
use serde_json::{Value, json};

#[test]
fn the_tickets_door() {
    let s = scratch("tickets");
    let repo = s.repo("repo");
    let story = |title: &str| {
        let (c, v) = s.call("POST", "/api/backlog/story", Some(json!({"project_path": repo, "title": title})));
        assert_eq!(c, 200, "{v}");
        (v["id"].as_i64().unwrap(), v["key"].as_str().unwrap().to_string())
    };
    let (id, key) = story("Fix the map");
    let (other, other_key) = story("Something else");
    let state = |id: i64, to: &str| {
        let (c, v) = s.call("PATCH", &format!("/api/backlog/story/{id}"), Some(json!({"state": to, "reason": "because"})));
        assert_eq!(c, 200, "{v}");
    };
    let ticket = |k: &str| s.call("GET", &format!("/api/tickets/{k}"), None).1;
    assert_eq!(s.call("GET", "/api/tickets", None), (200, json!([])));

    let (code, t) = s.call(
        "POST",
        "/api/tickets",
        Some(json!({"project_path": repo, "original": "La mappa non si apre. https://jam.dev/c/x", "requester": "Giulia",
                    "type": "Bug", "blocking": true, "blocking_scope": "everyone"})),
    );
    assert_eq!(code, 200, "{t}");
    assert_eq!((t["key"].as_str(), t["status"].as_str(), t["source"].as_str()), (Some("T1"), Some("New"), Some("claude")));
    assert_eq!((t["blocking"].as_bool(), t["blocking_scope"].as_str()), (Some(true), Some("everyone")));
    assert_eq!(t["links"][0]["label"], "Jam");

    // Tied to a story, it goes where the story goes, and the story shows it.
    let (code, t) = s.call("PATCH", "/api/tickets/T1", Some(json!({"story_key": key, "status": "In evaluation"})));
    assert_eq!((code, t["status"].as_str(), t["story"]["key"].as_str()), (200, Some("In evaluation"), Some(key.as_str())), "{t}");
    for (to, want) in [("Planned", "Accepted"), ("Working", "In progress"), ("Backlog", "In progress"), ("Postponed", "Blocked"), ("Working", "In progress"), ("Done", "Online")] {
        state(id, to);
        assert_eq!(ticket("T1")["status"], want, "the story went to {to}");
    }
    let (_, v) = s.call("GET", &format!("/api/backlog/story/{id}"), None);
    assert_eq!((v["tickets"][0]["key"].as_str(), v["tickets"][0]["status"].as_str()), (Some("T1"), Some("Online")));
    let (code, t) = s.call("POST", "/api/tickets/T1/comment", Some(json!({"text": "È online: provi?"})));
    assert_eq!((code, t["last_comment"]["voice"].as_str()), (200, Some("ai")), "{t}");

    // A piece of work of one's own, shown to the client: a title is enough.
    state(other, "Discarded");
    let (_, t) = s.call("POST", "/api/tickets", Some(json!({"story_key": other_key, "title": "Una cosa nuova"})));
    assert_eq!(t["status"], "Closed");
    assert_eq!(s.call("GET", &format!("/api/tickets?repo={repo}"), None).1.as_array().unwrap().len(), 2);
    assert_eq!(s.call("GET", "/api/tickets?repo=/nowhere", None).1, json!([]));
    let (_, t) = s.call("PATCH", "/api/tickets/T2", Some(json!({"story_key": null})));
    assert_eq!((&t["story"], t["status"].as_str()), (&Value::Null, Some("Closed")));

    let refused = |method: &str, url: &str, body: Value, why: &str| {
        let before = ticket("T1");
        let (code, v) = s.call(method, url, Some(body));
        assert!(code == 400 && v["error"].as_str().unwrap().contains(why), "{code} {v}, not {why}");
        assert_eq!(ticket("T1"), before);
    };
    refused("POST", "/api/tickets", json!({"project_path": repo}), "needs `original`");
    refused("POST", "/api/tickets", json!({"original": "x"}), "Say what the ticket is about");
    refused("POST", "/api/tickets", json!({"original": "x", "project_path": "/nowhere"}), "not a repository");
    refused("POST", "/api/tickets", json!({"original": "x", "space_uid": "nope"}), "no such project");
    refused("POST", "/api/tickets", json!({"original": "x", "story_key": "K99"}), "There is no K99 here");
    refused("POST", "/api/tickets", json!({"original": "x", "project_path": repo, "requester": "y".repeat(201)}), "too long");
    refused("PATCH", "/api/tickets/T1", json!({"status": "Working"}), "A ticket's status is one of New");
    refused("PATCH", "/api/tickets/T1", json!({"type": "Epic"}), "A ticket's type is one of Bug");
    refused("PATCH", "/api/tickets/T1", json!({"module": "Maps"}), "a ticket here cannot have the module");
    refused("PATCH", "/api/tickets/T1", json!({"blocking_scope": "nobody"}), "everyone, requester");
    refused("PATCH", "/api/tickets/T1", json!({"original": "rewritten"}), "never changed");
    refused("PATCH", "/api/tickets/T1", json!({"title": "ok", "story_key": "K99"}), "There is no K99 here");
    refused("POST", "/api/tickets/T1/comment", json!({"text": " "}), "has to say something");
    refused("POST", "/api/tickets/T1/comment", json!({"text": "x", "voice": "client"}), "come from k0 Cloud");
    for url in ["/api/tickets/T99", "/api/tickets/K1", "/api/tickets/T0"] {
        assert_eq!(s.call("GET", url, None), (404, json!({"error": "Ticket not found"})));
    }
}
