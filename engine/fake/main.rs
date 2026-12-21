//! A `claude` that says what the real one was recorded saying, on cue.

use std::io::{BufRead as _, Write as _};

use serde_json::{Value, json};

fn say(v: Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{v}").unwrap();
    out.flush().unwrap();
}

fn text(t: &str) {
    say(
        json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}),
    );
    for word in t.split_inclusive(' ') {
        say(
            json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":word}}}),
        );
    }
    say(
        json!({"type":"assistant","parent_tool_use_id":null,"message":{"role":"assistant","content":[{"type":"text","text":t}]}}),
    );
}

fn done() {
    say(json!({"type":"result","subtype":"success","is_error":false,"result":""}));
}

fn ask(id: &str, tool: &str, input: Value) {
    say(
        json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":tool,"input":input}}),
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // `claude auth status --json`: signed in, unless the file `K0_FAKE_SIGNED_OUT` names is there.
    if args.get(1).is_some_and(|a| a == "auth") {
        let out = std::env::var_os("K0_FAKE_SIGNED_OUT").is_some_and(|f| std::path::Path::new(&f).exists());
        println!("{}", json!({"loggedIn": !out, "email": "somebody@example.com"}));
        return;
    }
    let resumed = args.iter().any(|a| a == "--resume");
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    // What a real one starts with: the model and effort of the settings, unless the flags say.
    let mut model = flag("--model").map_or("claude-opus-5-5".to_string(), |m| resolved(&m));
    let mut effort = flag("--effort").unwrap_or_else(|| "medium".into());
    // A conversation whose id starts with `stuck-` plays a Claude Code that resumes in the mode the
    // conversation was left in ("default"), whatever the flag says.
    let stuck = resumed && flag("--resume").is_some_and(|id| id.starts_with("stuck-"));
    let mut mode = if stuck { "default".into() } else { flag("--permission-mode").unwrap_or_else(|| "plan".into()) };
    // Where it compacts: a million-token model, unless `/autocompact` says.
    let mut compacts: Option<u64> = None;
    let mut heard = 0;
    println!("a hook that prints something that is not JSON");
    for line in std::io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&line.unwrap()).unwrap();
        match msg["type"].as_str().unwrap() {
            "control_request" => {
                let id = &msg["request_id"];
                let what = msg["request"]["subtype"].as_str().unwrap();
                // The answer to `initialize` lists what can be typed after a `/`.
                let answer = if what == "initialize" {
                    json!({
                        "commands": [
                            {"name":"k0-work","description":"Does the work (user)","descriptionEnding":" (user)","argumentHint":"[K42]"},
                            {"name":"compact","description":"Summarise the conversation","argumentHint":""},
                            {"name":"model","description":"Change the model","argumentHint":"[model]"},
                            {"name":"effort","description":"Set the effort","argumentHint":"<low|medium|high>"},
                            {"name":"autocompact","description":"Set how full the context gets","argumentHint":"[auto|<tokens>]"},
                        ],
                        "models": [{"value":"opus","displayName":"Opus 5.5"},{"value":"haiku","displayName":"Haiku 5.5"}],
                    })
                } else if what == "get_settings" {
                    json!({ "effective": {}, "applied": { "model": model, "effort": effort } })
                } else if what == "get_context_usage" {
                    json!({ "maxTokens": compacts.unwrap_or(1_000_000), "isAutoCompactEnabled": true,
                        "autocompactSource": if compacts.is_some() { "settings" } else { "model-default" } })
                } else if what == "set_model" {
                    model = resolved(msg["request"]["model"].as_str().unwrap_or("opus"));
                    json!({ "model": model })
                } else if what == "apply_flag_settings" {
                    if let Some(e) = msg["request"]["settings"]["effortLevel"].as_str() {
                        effort = e.to_string();
                    }
                    json!({})
                } else {
                    json!({})
                };
                say(
                    json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":answer}}),
                );
                if what == "interrupt" {
                    say(json!({"type":"result","subtype":"error_during_execution","is_error":true}));
                }
                if what == "set_permission_mode" {
                    mode = msg["request"]["mode"].as_str().unwrap_or("default").to_string();
                    say(
                        json!({"type":"system","subtype":"status","status":null,"permissionMode":msg["request"]["mode"]}),
                    );
                }
            }
            "control_response" => {
                let body = &msg["response"];
                if body["subtype"] == "error" {
                    text(&format!("refused: {}", body["error"].as_str().unwrap()));
                } else if body["response"]["behavior"] == "allow" {
                    text(&format!("yes {}", body["response"]["updatedInput"]["answers"]));
                } else {
                    text(&format!("no {}", body["response"]["message"].as_str().unwrap()));
                }
                done();
            }
            _ => {
                heard += 1;
                say(json!({"type":"system","subtype":"init","model":model,"permissionMode":mode}));
                let said = msg["message"]["content"].as_str().unwrap_or("pictures").to_string();
                if let Some(size) = said.strip_prefix("/autocompact ") {
                    compacts = k0_engine::commands::size(size);
                    text(&format!("Auto-compact window set to {size}"));
                    done();
                    continue;
                }
                if let Some(name) = said.strip_prefix("/model ") {
                    if name.starts_with("claude-") {
                        model = name.to_string();
                        text(&format!("Set model to {name}"));
                    } else {
                        text(&format!("Model '{name}' not found"));
                    }
                    done();
                    continue;
                }
                match said.as_str() {
                    "question" => ask(
                        "q1",
                        "AskUserQuestion",
                        json!({"questions":[{"question":"Which colour?","header":"Colour","multiSelect":false,"options":[{"label":"Red","description":"warm"},{"label":"Blue","description":"cold"}]}]}),
                    ),
                    "plan" => ask("p1", "ExitPlanMode", json!({"plan":"# A plan"})),
                    // Two questions on one card, the second with many answers.
                    "questions" => ask(
                        "q2",
                        "AskUserQuestion",
                        json!({"questions":[
                            {"question":"Which colour?","header":"Colour","multiSelect":false,"options":[{"label":"Red","description":"warm"},{"label":"Blue","description":"cold"}]},
                            {"question":"Which sizes?","header":"Sizes","multiSelect":true,"options":[{"label":"Small","description":""},{"label":"Large","description":""}]}
                        ]}),
                    ),
                    // At work for a while: thinking, then reading a file, then quiet, then done.
                    "slow" => {
                        say(json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}}));
                        std::thread::sleep(std::time::Duration::from_millis(600));
                        say(json!({"type":"assistant","parent_tool_use_id":null,"message":{"role":"assistant","content":[{"type":"tool_use","id":"r1","name":"Read","input":{"file_path":"/work/app/src/session_view.rs"}}]}}));
                        std::thread::sleep(std::time::Duration::from_millis(2500));
                        say(json!({"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"r1","content":"fn main() {}"}]}}));
                        text("read it");
                        done();
                    }
                    "permission" => ask("b1", "Bash", json!({"command":"ls","description":"List files"})),
                    "strange" => {
                        say(json!({"type":"control_request","request_id":"s1","request":{"subtype":"from_the_future"}}))
                    }
                    "crash" => {
                        text("half a");
                        eprintln!("out of cheese");
                        std::process::exit(3);
                    }
                    // Closed from outside, as `pkill` does it: no word, no exit code.
                    "killed" => {
                        text("half a");
                        #[cfg(unix)]
                        let _ = std::process::Command::new("kill").args(["-KILL", &std::process::id().to_string()]).status();
                        // No signals on Windows: gone at once, with the code a shell gives a kill.
                        #[cfg(not(unix))]
                        std::process::exit(137);
                    }
                    "essay" => say(
                        json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","content_block":{"type":"text"}}}),
                    ),
                    "signed out" => say(
                        json!({"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}),
                    ),
                    "background" => {
                        say(json!({"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"t"}]}));
                        done();
                    }
                    "mode?" => {
                        text(&format!("mode {mode}"));
                        done();
                    }
                    other => {
                        text(&format!("{} {heard}: {other}", if resumed { "resumed" } else { "new" }));
                        done();
                    }
                }
            }
        }
    }
}

/// A model's name as Claude Code resolves it: `sonnet` is `claude-sonnet-5-5`.
fn resolved(name: &str) -> String {
    if name.starts_with("claude-") { name.to_string() } else { format!("claude-{name}-5-5") }
}
