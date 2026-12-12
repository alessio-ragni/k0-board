//! "Bring everything here": the sessions open in terminals, moved into windows.
//!
//! A session sitting idle moves at once. One that is working, or showing a question or a plan,
//! moves as soon as it is idle again: a question and a plan exist only on the terminal's screen
//! until they are answered, and closing it would lose them.
//!
//! A story's session moves through k0 — k0 closes its terminal and reopens it, here. A session
//! opened by hand, outside the board, is moved here directly: its Claude is stopped, its Terminal
//! window closed, and the conversation opened in a window.

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use gpui_kit::*;
use k0_engine::board::Story;
use k0_engine::launch::claude_home;
use serde_json::Value;

use crate::desk::{self, Wanted};

#[derive(Default)]
pub struct Moving {
    /// Sessions to move as soon as they are free.
    pub waiting: HashSet<String>,
    pub moved: usize,
    pub trouble: Option<String>,
    started: bool,
}

impl Global for Moving {}

/// A Claude Code session running in a terminal somewhere, as Claude Code itself lists it.
#[derive(Clone, Debug)]
pub struct Loose {
    pub session: String,
    pub pid: u32,
    pub cwd: PathBuf,
    pub name: String,
    pub idle: bool,
}

/// The sessions started in a terminal — not by k0 for K0 Desk, not by another program.
pub fn loose() -> Vec<Loose> {
    let Ok(dir) = std::fs::read_dir(claude_home().join("sessions")) else { return Vec::new() };
    dir.flatten()
        .filter_map(|f| {
            let s: Value = serde_json::from_slice(&std::fs::read(f.path()).ok()?).ok()?;
            if s["entrypoint"] != "cli" {
                return None;
            }
            let pid = u32::try_from(s["pid"].as_u64()?).ok()?;
            alive(pid).then(|| Loose {
                session: s["sessionId"].as_str().unwrap_or_default().to_string(),
                pid,
                cwd: PathBuf::from(s["cwd"].as_str().unwrap_or_default()),
                name: s["name"].as_str().unwrap_or_default().to_string(),
                idle: s["status"] == "idle",
            })
        })
        .filter(|l| !l.session.is_empty())
        .collect()
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// One sweep: what can move now moves, the rest is remembered.
struct Sweep {
    stories: Vec<Story>,
    loose: Vec<Loose>,
}

fn look() -> Result<Sweep, String> {
    // Without k0 there are no stories to move, and the sessions opened by hand still move.
    let stories = desk::board().stories().unwrap_or_default();
    let theirs: HashSet<String> = stories.iter().filter_map(|s| s.session_id.clone()).collect();
    let loose = loose().into_iter().filter(|l| !theirs.contains(&l.session)).collect();
    Ok(Sweep { stories, loose })
}

/// Moves a story's session through k0: its terminal closed, then reopened — here.
fn move_story(story: &Story) -> Result<(), String> {
    let board = desk::board();
    let id = story.session_id.clone().unwrap_or_default();
    board.close_terminal(story.id)?;
    for _ in 0..80 {
        if k0_engine::launch::open_elsewhere(&id, None).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    board.start(story.id, true)
}

/// Stops a hand-opened session's Claude and closes its Terminal window. The conversation is kept.
fn release(one: &Loose) -> Result<(), String> {
    let tty = Command::new("ps")
        .args(["-o", "tty=", "-p", &one.pid.to_string()])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let _ = Command::new("kill").args(["-TERM", &one.pid.to_string()]).status();
    for _ in 0..60 {
        if !alive(one.pid) {
            crate::terminal::close_window_of(&tty);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("“{}” did not stop", if one.name.is_empty() { &one.session } else { &one.name }))
}

/// Everything there is, now or as soon as it can.
pub fn bring_all(cx: &mut App) {
    let mine = desk::open_ids(cx);
    let all = cx.background_executor().spawn(async move {
        let sweep = look()?;
        let mut later = HashSet::new();
        let mut moved = 0;
        let mut fault = None;
        for story in sweep.stories.iter().filter(|s| s.alive && !s.window.starts_with("desk:")) {
            let Some(id) = story.session_id.clone().filter(|id| !mine.contains(id)) else { continue };
            if story.status == "IDLE" {
                match move_story(story) {
                    Ok(()) => moved += 1,
                    Err(why) => fault = Some(format!("{}: {why}", story.key)),
                }
            } else {
                later.insert(id);
            }
        }
        let mut freed = Vec::new();
        for one in sweep.loose.iter().filter(|l| !mine.contains(&l.session)) {
            if one.idle {
                match release(one) {
                    Ok(()) => freed.push(one.clone()),
                    Err(why) => fault = Some(why),
                }
            } else {
                later.insert(one.session.clone());
            }
        }
        Ok::<_, String>((moved, freed, later, fault))
    });
    cx.spawn(async move |cx| {
        let done = all.await;
        cx.update(|cx| {
            let moving = cx.default_global::<Moving>();
            match done {
                Ok((moved, freed, later, fault)) => {
                    moving.moved += moved + freed.len();
                    moving.waiting.extend(later);
                    moving.trouble = fault;
                    for one in freed {
                        desk::open(opened_by_hand(&one), cx);
                    }
                }
                Err(why) => moving.trouble = Some(why),
            }
            keep_watching(cx);
        });
    })
    .detach();
}

fn opened_by_hand(one: &Loose) -> Wanted {
    let mut wanted = Wanted::fresh(one.cwd.clone());
    wanted.session_id = Some(one.session.clone());
    if !one.name.is_empty() {
        wanted.name = one.name.clone();
    }
    wanted
}

/// Every few seconds, the ones still waiting are looked at again.
fn keep_watching(cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Moving>().started, true) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let waiting: HashSet<String> = cx.update(|cx| cx.default_global::<Moving>().waiting.clone());
            if waiting.is_empty() {
                continue;
            }
            let swept = cx
                .background_executor()
                .spawn(async move {
                    let sweep = look()?;
                    let mut done = Vec::new();
                    let mut freed = Vec::new();
                    let mut gone = Vec::new();
                    for id in &waiting {
                        if let Some(story) = sweep.stories.iter().find(|s| s.session_id.as_ref() == Some(id)) {
                            if !story.alive || story.window.starts_with("desk:") {
                                gone.push(id.clone());
                            } else if story.status == "IDLE" && move_story(story).is_ok() {
                                done.push(id.clone());
                            }
                        } else if let Some(one) = sweep.loose.iter().find(|l| &l.session == id) {
                            if one.idle && release(one).is_ok() {
                                freed.push(one.clone());
                            }
                        } else {
                            gone.push(id.clone());
                        }
                    }
                    Ok::<_, String>((done, freed, gone))
                })
                .await;
            cx.update(|cx| {
                let Ok((done, freed, gone)) = swept else { return };
                let moving = cx.default_global::<Moving>();
                moving.moved += done.len() + freed.len();
                for id in done.iter().chain(gone.iter()).chain(freed.iter().map(|f| &f.session)) {
                    moving.waiting.remove(id);
                }
                for one in freed {
                    desk::open(opened_by_hand(&one), cx);
                }
            });
        }
    })
    .detach();
}

/// What the list says about it, when there is something to say.
pub fn summary(cx: &App) -> Option<String> {
    let moving = cx.try_global::<Moving>()?;
    let mut said = Vec::new();
    if moving.moved > 0 {
        said.push(if moving.moved == 1 {
            "1 session moved here".to_string()
        } else {
            format!("{} sessions moved here", moving.moved)
        });
    }
    match moving.waiting.len() {
        0 => {}
        1 => said.push("1 will follow as soon as it is free".into()),
        n => said.push(format!("{n} will follow as soon as they are free")),
    }
    if let Some(why) = &moving.trouble {
        said.push(format!("one could not: {why}"));
    }
    (!said.is_empty()).then(|| said.join(" · "))
}
