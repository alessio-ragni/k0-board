//! The real Claude Code 2.1.345, recorded, against what the window would have shown.

use k0_engine::conversation::{Change, Conversation, Item, Phase, ToolState};
use k0_engine::wire::Mode;
use k0_engine::{board::Board, history};
use serde_json::{Value, json};

fn recorded() -> Vec<Value> {
    include_str!("fixtures/recorded.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// Plays it back, answering every question yes, and checks the screen never disagrees with itself.
fn replay() -> Conversation {
    let mut talk = Conversation::new(Mode::Plan);
    let mut shown = 0;
    for line in recorded() {
        for change in talk.apply(&line) {
            match change {
                Change::Added => shown += 1,
                Change::Changed(ix) | Change::Grew(ix, _) => assert!(ix < shown),
                Change::Around => {}
            }
        }
        assert_eq!(shown, talk.items.len(), "every new item is announced once: {line}");
        if talk.phase == Phase::Waiting {
            let Item::Ask(ask) = &talk.items[talk.open_ask().unwrap()] else { unreachable!() };
            let id = ask.request_id.clone();
            talk.approve(&id, false).unwrap();
        }
    }
    talk
}

#[test]
fn the_recorded_session_ends_whole() {
    let talk = replay();
    assert_eq!(talk.phase, Phase::Idle);
    assert_eq!(talk.mode, Mode::Free);
    assert_eq!(talk.background, 0);
    assert_eq!(talk.model, "claude-sonnet-5-5");
    let asks = talk.items.iter().filter(|i| matches!(i, Item::Ask(_))).count();
    assert_eq!(asks, 4, "a question, a plan, an edit and a command");
    assert!(talk.items.iter().all(|i| !matches!(i, Item::Claude { live: true, .. })));
    assert!(talk.items.iter().all(|i| !matches!(i, Item::Tool { state: ToolState::Running, .. })));
    assert!(talk.files.iter().any(|f| f.target == "/work/sum.js" && !f.created), "{:?}", talk.files);
}

#[test]
fn pieces_and_whole_agree() {
    let mut talk = Conversation::new(Mode::Plan);
    let mut grown = String::new();
    for line in recorded() {
        for change in talk.apply(&line) {
            if let Change::Grew(ix, more) = change {
                grown.push_str(&more);
                let Item::Claude { text, .. } = &talk.items[ix] else { panic!() };
                assert!(text.ends_with(&more));
            }
        }
    }
    assert!(grown.contains("PINEAPPLE"));
}

#[test]
fn nonsense_is_ignored() {
    let mut talk = Conversation::new(Mode::Plan);
    for line in [
        json!(null),
        json!([]),
        json!({}),
        json!({"type":"system"}),
        json!({"type":"assistant"}),
        json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"text":"lost"}}}),
        json!({"type":"new_in_3.0","x":1}),
    ] {
        talk.apply(&line);
    }
    assert!(talk.items.is_empty());
}

#[test]
fn the_past_is_read_back() {
    let dir = std::env::temp_dir().join(format!("k0-desk-history-{}", std::process::id()));
    let project = dir.join("projects").join("-work");
    std::fs::create_dir_all(&project).unwrap();
    let lines = [
        json!({"type":"mode","mode":"normal"}),
        json!({"type":"user","isMeta":true,"message":{"role":"user","content":"hidden"}}),
        json!({"type":"user","message":{"role":"user","content":"<command-message>k0-plan</command-message>\n<command-name>/k0-plan</command-name>\n<command-args>K42</command-args>"}}),
        json!({"type":"assistant","message":{"content":[{"type":"text","text":"Here is the plan."}]}}),
        json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Write","input":{"file_path":"/work/a.md","content":"x"}}]}}),
        json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}),
        json!({"type":"user","message":{"role":"user","content":"<task-notification>noise</task-notification>"}}),
        json!({"type":"user","message":{"role":"user","content":[{"type":"image","source":{}},{"type":"text","text":"look"}]}}),
        json!({"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"a subagent"}]}}),
        json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"sleep 9"}}]}}),
    ];
    let file = project.join("abc.jsonl");
    std::fs::write(&file, lines.map(|l| l.to_string()).join("\n") + "\n{half a li").unwrap();
    assert_eq!(history::transcript(&dir, "abc").as_deref(), Some(file.as_path()));
    assert_eq!(history::transcript(&dir, "nope"), None);

    let mut talk = Conversation::new(Mode::Plan);
    assert!(!history::load(&file, &mut talk).unwrap());
    let shape: Vec<String> = talk
        .items
        .iter()
        .map(|i| match i {
            Item::You { text, pictures } => format!("you {text} {pictures}"),
            Item::Claude { text, .. } => format!("claude {text}"),
            Item::Tool { name, state, .. } => format!("{name} {state:?}"),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(shape, ["you /k0-plan K42 0", "claude Here is the plan.", "Write Done", "you look 1", "Bash Failed"]);
    assert_eq!(talk.phase, Phase::Off);
    assert_eq!(talk.files[0].target, "/work/a.md");

    // A file too long to read whole: the end is what matters, and the window is told.
    let long =
        json!({"type":"assistant","message":{"content":[{"type":"text","text":"x".repeat(1 << 20)}]}}).to_string();
    std::fs::write(&file, vec![long; 8].join("\n") + "\n").unwrap();
    let mut talk = Conversation::new(Mode::Plan);
    assert!(history::load(&file, &mut talk).unwrap());
    assert!(matches!(talk.items.len(), 4..=6), "{}", talk.items.len());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_board_is_read_and_its_no_is_repeated() {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for (n, stream) in server.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let mut asked = [0u8; 2048];
            let len = stream.read(&mut asked).unwrap();
            assert!(String::from_utf8_lossy(&asked[..len]).contains(&format!("Host: 127.0.0.1:{port}")));
            let (code, body) = if n == 0 {
                (
                    "200 OK",
                    json!({"stories":[
                    {"id":1,"key":"K1","title":"Done one","state":"Done","session_alive":0,"updated_at":9},
                    {"id":2,"key":"K2","title":"Old  one","state":"Backlog","session_alive":0,"updated_at":1,"session_id":null},
                    {"id":3,"key":"K3","title":"Live","state":"Working","session_alive":1,"updated_at":0,"session_id":"s"}]}),
                )
            } else {
                ("409 Conflict", json!({"error":"That session is already on K9."}))
            };
            write!(stream, "HTTP/1.1 {code}\r\ncontent-type: application/json\r\n\r\n{body}").unwrap();
        }
    });
    let board = Board::at(port);
    let stories = board.stories().unwrap();
    assert_eq!(stories.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["K3", "K2"]);
    assert_eq!(stories[1].session_name(), "K2-Old-one");
    assert_eq!(board.attach(2, "s", "").unwrap_err(), "That session is already on K9.");
    assert!(Board::at(1).stories().unwrap_err().contains("not running"));
}

#[test]
fn thinking_is_seen_until_the_answer_starts() {
    let mut talk = Conversation::new(Mode::Plan);
    let start = |kind: &str| json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":kind}}});
    talk.apply(&start("thinking"));
    assert!(talk.thinking);
    talk.apply(&start("text"));
    assert!(!talk.thinking);
    talk.apply(&start("thinking"));
    talk.apply(&json!({"type":"result","subtype":"success","result":"ok"}));
    assert!(!talk.thinking);
}
