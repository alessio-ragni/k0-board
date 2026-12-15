//! The list Claude keeps of what it is doing, and what it says of the plan's limits.

use k0_engine::conversation::{Conversation, Limits, TaskState};
use k0_engine::wire::Mode;
use serde_json::{Value, json};

fn asks(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "assistant", "parent_tool_use_id": null, "message": { "role": "assistant",
        "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }] } })
}

fn told(id: &str, said: &str, failed: bool) -> Value {
    json!({ "type": "user", "parent_tool_use_id": null, "message": { "role": "user",
        "content": [{ "type": "tool_result", "tool_use_id": id, "content": said, "is_error": failed }] } })
}

fn create(talk: &mut Conversation, n: usize, subject: &str) {
    let id = format!("c{n}-{subject}");
    talk.apply(&asks(&id, "TaskCreate", json!({ "subject": subject, "description": "", "activeForm": format!("{subject}…") })));
    talk.apply(&told(&id, &format!("Task #{n} created successfully: {subject}"), false));
}

fn update(talk: &mut Conversation, call: &str, input: Value, failed: bool) {
    talk.apply(&asks(call, "TaskUpdate", input));
    talk.apply(&told(call, "Updated task", failed));
}

fn list(talk: &Conversation) -> Vec<(&str, TaskState)> {
    talk.tasks.iter().map(|t| (t.subject.as_str(), t.state)).collect()
}

#[test]
fn the_list_follows_claude() {
    let mut talk = Conversation::new(Mode::Plan);
    create(&mut talk, 1, "Read");
    create(&mut talk, 2, "Write");
    create(&mut talk, 3, "Test");
    assert_eq!(list(&talk), [("Read", TaskState::Todo), ("Write", TaskState::Todo), ("Test", TaskState::Todo)]);
    update(&mut talk, "u1", json!({ "taskId": "1", "status": "completed" }), false);
    update(&mut talk, "u2", json!({ "taskId": "2", "status": "in_progress", "subject": "Write it" }), false);
    update(&mut talk, "u3", json!({ "taskId": "3", "status": "deleted" }), false);
    update(&mut talk, "u4", json!({ "taskId": "9", "status": "completed" }), false);
    assert_eq!(list(&talk), [("Read", TaskState::Done), ("Write it", TaskState::Doing)]);
    update(&mut talk, "u5", json!({ "taskId": "2", "status": "completed" }), true);
    assert_eq!(list(&talk)[1].1, TaskState::Doing, "a change that failed changes nothing");
    create(&mut talk, 1, "Again");
    assert_eq!(list(&talk), [("Again", TaskState::Todo)], "numbered from one again: a new list");
}

#[test]
fn the_older_list_is_given_whole() {
    let mut talk = Conversation::new(Mode::Plan);
    for status in ["in_progress", "completed"] {
        talk.apply(&asks(status, "TodoWrite", json!({ "todos": [{ "content": "One", "status": status, "activeForm": "Doing one" }, { "content": "Two", "status": "pending" }] })));
        talk.apply(&told(status, "ok", false));
    }
    assert_eq!(list(&talk), [("One", TaskState::Done), ("Two", TaskState::Todo)]);
}

#[test]
fn a_subagents_list_is_its_own() {
    let mut talk = Conversation::new(Mode::Plan);
    let mut inside = asks("s1", "TaskCreate", json!({ "subject": "Inner" }));
    inside["parent_tool_use_id"] = json!("a1");
    talk.apply(&inside);
    talk.apply(&told("s1", "Task #1 created successfully: Inner", false));
    assert!(talk.tasks.is_empty());
}

#[test]
fn another_conversation_another_list() {
    let mut talk = Conversation::new(Mode::Plan);
    talk.apply(&json!({ "type": "system", "subtype": "init", "session_id": "one" }));
    create(&mut talk, 1, "Read");
    talk.apply(&json!({ "type": "system", "subtype": "init", "session_id": "one" }));
    assert_eq!(talk.tasks.len(), 1, "every turn begins like this");
    talk.apply(&json!({ "type": "system", "subtype": "init", "session_id": "two" }));
    assert!(talk.tasks.is_empty());
}

#[test]
fn a_conversation_read_back_has_its_list() {
    let mut told_before = told("c1", "Task #1 created successfully: Read", false);
    told_before["uuid"] = json!("u-1");
    let lines = [asks("c1", "TaskCreate", json!({ "subject": "Read" })), told_before];
    let file = std::env::temp_dir().join(format!("k0-tasks-{}.jsonl", std::process::id()));
    std::fs::write(&file, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    let mut talk = Conversation::new(Mode::Plan);
    k0_engine::history::load(&file, &mut talk).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(list(&talk), [("Read", TaskState::Todo)]);
}

#[test]
fn the_week_is_heard_with_its_reset() {
    let mut talk = Conversation::new(Mode::Plan);
    let said = |windows: Value| json!({ "type": "rate_limit_event", "rate_limit_info": { "status": "allowed", "unifiedWindows": windows } });
    talk.apply(&said(json!({ "seven_day": { "utilization": 0.07, "resetsAt": 1797793200 }, "five_hour": { "utilization": 0.2, "resetsAt": 1797350000 } })));
    assert_eq!(talk.limits, Some(Limits { week: (0.07, 1_797_793_200), five_hours: Some((0.2, 1_797_350_000)) }));
    talk.apply(&said(json!({})));
    assert!(talk.limits.is_some() && talk.limits_heard == 1, "an event that says nothing of the week takes nothing away");
}
