//! How full the conversation is: from the answers' usage, over the window Claude Code names.

use k0_engine::conversation::{Compacts, Conversation};
use k0_engine::wire::Mode;
use serde_json::json;

fn answer(input: u64, read: u64, made: u64) -> serde_json::Value {
    json!({ "type": "assistant", "parent_tool_use_id": null, "message": { "role": "assistant", "content": [],
        "usage": { "input_tokens": input, "cache_read_input_tokens": read, "cache_creation_input_tokens": made, "output_tokens": 9 } } })
}

#[test]
fn the_share_is_what_the_last_answer_read_over_the_window() {
    let mut talk = Conversation::new(Mode::Plan);
    assert_eq!(talk.context_share(), None, "nothing said, nothing known");
    talk.apply(&answer(2, 149_000, 1_000));
    assert_eq!(talk.context_used, Some(150_002));
    assert_eq!(talk.context_share(), None, "no size made up while Claude Code has not said");
    talk.apply(&json!({ "type": "result", "subtype": "success", "result": "ok",
        "modelUsage": { "claude-haiku-5-5": { "contextWindow": 200000 }, "claude-opus-5-5": { "contextWindow": 1000000 } } }));
    assert_eq!(talk.context_window, Some(1_000_000), "the largest window named");
    assert!((talk.context_share().unwrap() - 0.150002).abs() < 1e-6);
}

#[test]
fn a_subagent_does_not_fill_the_conversation() {
    let mut talk = Conversation::new(Mode::Plan);
    let mut inside = answer(5, 90_000, 0);
    inside["parent_tool_use_id"] = json!("t1");
    talk.apply(&inside);
    assert_eq!(talk.context_used, None);
}

fn size(tokens: u64, source: &str) -> serde_json::Value {
    json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "desk-3",
        "response": { "maxTokens": tokens, "autocompactSource": source, "isAutoCompactEnabled": true } } })
}

#[test]
fn the_size_is_known_before_the_first_turn_ends() {
    let mut talk = Conversation::new(Mode::Plan);
    talk.apply(&size(1_000_000, "settings"));
    talk.apply(&answer(0, 102_000, 0));
    assert!((talk.context_share().unwrap() - 0.102).abs() < 1e-9, "never 51% first");
    assert_eq!(talk.compacts, Some(Compacts::Chosen));
}

#[test]
fn it_is_measured_on_where_claude_compacts() {
    let mut talk = Conversation::new(Mode::Plan);
    talk.apply(&size(500_000, "settings"));
    talk.apply(&answer(0, 250_000, 0));
    // The model's own window, said at the end of a turn, is not where it compacts.
    talk.apply(&json!({ "type": "result", "subtype": "success", "result": "ok", "modelUsage": { "claude-opus-5-5": { "contextWindow": 1000000 } } }));
    assert!((talk.context_share().unwrap() - 0.5).abs() < 1e-9);
    talk.apply(&size(1_000_000, "model-default"));
    assert_eq!((talk.context_window, talk.compacts), (Some(1_000_000), Some(Compacts::Auto)));
    talk.forget_window();
    assert_eq!(talk.context_share(), None, "another model: asked again");
}
