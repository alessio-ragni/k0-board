//! How full the conversation is: from the answers' usage, over the window Claude Code names.

use k0_engine::conversation::Conversation;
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
    assert!((talk.context_share().unwrap() - 0.75001).abs() < 1e-6, "two hundred thousand until told");
    talk.apply(&json!({ "type": "result", "subtype": "success", "result": "ok",
        "modelUsage": { "claude-haiku-5-5": { "contextWindow": 200000 }, "claude-opus-5-5": { "contextWindow": 1000000 } } }));
    assert_eq!(talk.context_size(), 1_000_000, "the largest window named");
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

#[test]
fn a_one_million_model_is_taken_at_its_word() {
    let mut talk = Conversation::new(Mode::Plan);
    talk.model = "claude-opus-5-5[1m]".into();
    talk.apply(&answer(0, 500_000, 0));
    assert!((talk.context_share().unwrap() - 0.5).abs() < 1e-9);
}

#[test]
fn past_two_hundred_thousand_the_window_is_a_million() {
    let mut talk = Conversation::new(Mode::Plan);
    talk.apply(&answer(2, 459_000, 998));
    assert_eq!(talk.context_size(), 1_000_000, "it would have been compacted in a smaller one");
    assert!((talk.context_share().unwrap() - 0.46).abs() < 1e-3);
}
