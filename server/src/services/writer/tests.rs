//! `test/writer.test.mjs`, with its labels. No `claude` ever runs: the runner below stands in for
//! the stub scripts the Node test wrote (`claude-good`, `-bad`, `-mute`, `-loud`, `-slow`,
//! `-unrunnable`), deciding by the executable's name, and keeps a slow child running until it is
//! signalled.
use super::*;
use crate::services::run::{ChildProc, HttpReq, HttpResp, Output, Runner};
use crate::{App, Config};
use std::collections::HashMap;
use std::sync::Arc;

struct Stub {
    pid: u32,
    out: Mutex<Option<Output>>,
}

impl ChildProc for Stub {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn try_wait(&self) -> Option<Output> {
        self.out.lock().unwrap().clone()
    }
    fn wait_timeout(&self, _: Duration) -> Option<Output> {
        self.try_wait()
    }
    fn kill(&self) {
        self.out.lock().unwrap().get_or_insert(Output { code: None, ..Default::default() });
    }
}

#[derive(Default)]
struct Scripts {
    children: Mutex<HashMap<u32, Arc<Stub>>>,
    next: Mutex<u32>,
    spawned: Mutex<Vec<Cmd>>,
}

impl Runner for Scripts {
    fn run(&self, _: &Cmd) -> Output {
        Output::failure(1, vec![])
    }
    fn spawn(&self, cmd: &Cmd, opts: &SpawnOpts) -> Result<Child, String> {
        assert!(opts.capture);
        self.spawned.lock().unwrap().push(cmd.clone());
        let input = String::from_utf8_lossy(cmd.stdin.as_deref().unwrap_or_default()).into_owned();
        let name = Path::new(&cmd.program).file_name().unwrap().to_string_lossy().into_owned();
        let out = match name.as_str() {
            "claude-good" => Some(Output::success(format!("GOT:{input}\n"))),
            "claude-bad" => Some(Output::failure(1, "no session\n")),
            "claude-mute" => Some(Output::success("")),
            "claude-loud" => Some(Output::success("0123456789\n".repeat(300_000))),
            "claude-slow" => None,
            _ => return Err(format!("spawn {} EACCES", cmd.program)),
        };
        let pid = {
            let mut n = self.next.lock().unwrap();
            *n += 1;
            *n
        };
        let c = Arc::new(Stub { pid, out: Mutex::new(out) });
        self.children.lock().unwrap().insert(pid, c.clone());
        Ok(c)
    }
    fn signal(&self, pid: i32, _: i32) -> Result<(), i32> {
        match self.children.lock().unwrap().get(&(pid as u32)) {
            Some(c) => {
                c.kill();
                Ok(())
            }
            None => Err(3),
        }
    }
    fn http(&self, _: &HttpReq) -> Result<HttpResp, String> {
        Err("no network in tests".into())
    }
}

struct World {
    dir: PathBuf,
    app: Arc<App>,
}

impl Drop for World {
    fn drop(&mut self) {
        stop(&self.app);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World {
    fn new(name: &str) -> World {
        let dir = crate::testing::temp_dir(name);
        let app = App::open_with(Config::scratch(&dir), Arc::new(Scripts::default())).unwrap();
        for s in ["good", "bad", "mute", "loud", "slow", "unrunnable"] {
            std::fs::write(dir.join(format!("claude-{s}")), "#!/bin/sh\n").unwrap();
        }
        let w = World { dir, app };
        w.claude("good");
        w
    }
    fn claude(&self, which: &str) {
        *self.app.svc.writer.claude.lock().unwrap() = Some(self.dir.join(format!("claude-{which}")).to_string_lossy().into());
    }
    fn reset(&self, which: &str) {
        stop(&self.app);
        self.claude(which);
    }
    fn state(&self, key: &str) -> Value {
        state(&self.app, key)
    }
    fn run(&self, key: &str, payload: &str) -> Value {
        run(&self.app, "k0-changelog", key, payload)
    }
    /// Waits for a run to finish the way the page does: by asking again.
    fn settle(&self, key: &str) -> Value {
        for _ in 0..400 {
            let s = self.state(key);
            if s["running"] == false {
                return s;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.state(key)
    }
}

fn breathe() {
    std::thread::sleep(Duration::from_millis(150));
}

#[test]
fn before_anything_is_asked() {
    let w = World::new("writer-idle");
    assert_eq!(w.state("a-window-nobody-mentioned"), json!({"running": false, "text": null, "error": null}));
}

#[test]
fn when_claude_code_is_there() {
    let w = World::new("writer-there");
    let can = capability(&w.app, "k0-changelog");
    assert_eq!(can["can"], true, "the write-up can happen");
    assert_eq!(can["why"], Value::Null, "so there is nothing to explain");
    w.run("yesterday:1:2", "THE-FACTS");
    let done = w.settle("yesterday:1:2");
    assert_eq!(done["text"], "GOT:THE-FACTS", "the facts arrived on standard input");
    assert_eq!(done["running"], false, "and it is no longer working");
    w.run("yesterday:1:2", "OTHER");
    assert_eq!(w.settle("yesterday:1:2")["text"], "GOT:THE-FACTS", "asking again gives the same answer, not another run");
    assert_eq!(w.state("today:9:9")["text"], Value::Null, "a window it was never asked about stays empty");
}

#[test]
fn the_command_is_claude_p_with_the_skill_in_the_root() {
    let dir = crate::testing::temp_dir("writer-cmd");
    let scripts = Arc::new(Scripts::default());
    let app = App::open_with(Config::scratch(&dir), scripts.clone()).unwrap();
    std::fs::write(dir.join("claude-good"), "").unwrap();
    *app.svc.writer.claude.lock().unwrap() = Some(dir.join("claude-good").to_string_lossy().into());
    run(&app, "k0-whatsnew", "k", "PAYLOAD");
    let c = scripts.spawned.lock().unwrap()[0].clone();
    assert_eq!(c.args, ["-p", "/k0-whatsnew", "--output-format", "text"]);
    assert_eq!(c.cwd.as_deref(), Some(app.cfg.root.as_path()));
    assert_eq!(c.stdin.as_deref(), Some(&b"PAYLOAD"[..]));
    stop(&app);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_second_window_on_the_same_page() {
    let w = World::new("writer-twice");
    w.claude("slow");
    w.run("twice:1:1", "FIRST-FACTS");
    let again = w.run("twice:1:1", "SECOND-FACTS");
    assert_eq!(again["running"], true, "it is handed the run already going");
}

#[test]
fn two_pages_at_once() {
    let w = World::new("writer-two");
    w.run("today:1:2", "FACTS-A");
    run(&w.app, "k0-whatsnew", "whatsnew:it:normal", "FACTS-B");
    assert_eq!(w.settle("today:1:2")["text"], "GOT:FACTS-A", "the ChangeLog got its own answer");
    assert_eq!(w.settle("whatsnew:it:normal")["text"], "GOT:FACTS-B", "and the What is New page got its own");
    let missing = capability(&w.app, "k0-not-a-skill");
    assert_eq!(missing["can"], false, "a skill that is not installed says so");
    assert!(missing["why"].as_str().unwrap().contains("k0-not-a-skill"), "and names it");
    assert_eq!(capability(&w.app, "../../etc/passwd")["can"], false, "a name that is not a name is refused");
    assert_eq!(capability(&w.app, "")["can"], false, "and so is no name at all");
}

#[test]
fn three_at_a_time_and_no_more() {
    let w = World::new("writer-three");
    w.run("already-written", "FACTS-0");
    let answered = w.settle("already-written");
    w.claude("slow");
    for n in 1..=3 {
        w.run(&format!("busy:{n}"), &format!("FACTS-{n}"));
    }
    let three: Vec<Value> = (1..=3).map(|n| w.state(&format!("busy:{n}"))["running"].clone()).collect();
    assert_eq!(three, [true, true, true], "three keys think at once");
    w.run("busy:4", "FACTS-4");
    assert_eq!(w.state("busy:4")["running"], true, "a fourth still gets a model");
    assert_eq!(w.state("busy:1")["running"], false, "the oldest gives up its place");
    assert_eq!(w.state("busy:2")["running"], true, "the two after it carry on");
    assert_eq!(w.state("busy:3")["running"], true);
    assert_eq!(w.state("busy:1")["error"], Value::Null, "the key it left says nothing went wrong");
    assert_eq!(w.state("already-written")["text"], answered["text"], "and the answer written before any of them is still there");
    breathe();
    assert_eq!(w.state("busy:1")["error"], Value::Null, "and its child dying later writes nothing there either");
    assert_eq!(w.state("busy:4")["running"], true, "the fourth is still thinking");
}

#[test]
fn how_many_answers_are_kept() {
    let w = World::new("writer-kept");
    for n in 1..=9 {
        w.run(&format!("kept:{n}"), &format!("FACTS-{n}"));
        w.settle(&format!("kept:{n}"));
    }
    assert_eq!(w.state("kept:1")["text"], Value::Null, "the ninth answer pushes the first one out");
    assert_eq!(w.state("kept:2")["text"], "GOT:FACTS-2", "the one after it is now the oldest kept");
    assert_eq!(w.state("kept:9")["text"], "GOT:FACTS-9", "and the newest is where it was left");
}

#[test]
fn how_much_of_one_answer_is_kept() {
    let w = World::new("writer-loud");
    w.reset("loud");
    w.run("loud:1:1", "THE-FACTS");
    let done = w.settle("loud:1:1");
    let n = done["text"].as_str().unwrap().len();
    assert!(n < 2 * (1 << 20), "a model that will not stop talking is cut off");
    assert!(n >= (1 << 20) - 16, "and the megabyte it did write is kept");
}

#[test]
fn when_it_goes_wrong() {
    let w = World::new("writer-wrong");
    w.reset("bad");
    w.run("week:3:4", "THE-FACTS");
    let done = w.settle("week:3:4");
    assert_eq!(done["running"], false, "it stops");
    assert_eq!(done["text"], Value::Null, "there is nothing to show");
    assert_eq!(done["error"], "no session", "and it says what happened");
    w.claude("good");
    w.run("week:3:4", "THE-FACTS-AGAIN");
    assert_eq!(w.settle("week:3:4")["text"], "GOT:THE-FACTS-AGAIN", "asking again after a failure starts a new run");
    w.claude("mute");
    w.run("quiet:1:1", "THE-FACTS");
    let mute = w.settle("quiet:1:1");
    assert_eq!(mute["running"], false, "a run that answers nothing at all still ends");
    assert_eq!(mute["error"], "The summary came back empty.", "and admits the summary came back empty");
    w.claude("unrunnable");
    w.run("unrunnable:1:1", "THE-FACTS");
    let dead = w.settle("unrunnable:1:1");
    assert_eq!(dead["running"], false, "a Claude Code that will not start ends too");
    assert!(dead["error"].as_str().unwrap().starts_with("Claude Code would not start:"), "and says it would not start");
}

#[test]
fn when_it_takes_too_long() {
    let w = World::new("writer-slow");
    w.reset("slow");
    *w.app.svc.writer.timeout.lock().unwrap() = Duration::from_millis(50);
    w.run("slow:1:1", "THE-FACTS");
    let gave = w.settle("slow:1:1");
    assert_eq!(gave["running"], false, "it gives up rather than sliding for ever");
    assert_eq!(gave["error"], "The summary took too long to write and was given up on.", "and says so in a sentence");
    breathe();
    assert_eq!(w.state("slow:1:1")["error"], gave["error"], "the child dying after it does not overwrite that");
    assert_eq!(w.state("slow:1:1")["text"], Value::Null, "and leaves nothing to show");
}

#[test]
fn when_claude_code_is_not_there() {
    let w = World::new("writer-absent");
    w.reset("not-a-real-thing");
    let can = capability(&w.app, "k0-changelog");
    assert_eq!(can["can"], false, "it says it cannot");
    assert!(can["why"].as_str().unwrap().contains("Claude Code is not on this machine"), "in a sentence meant for a person");
    let st = w.run("month:5:6", "THE-FACTS");
    assert_eq!(st["running"], false, "asking for it anyway does not hang");
    assert_eq!(st["error"], can["why"], "it explains itself instead");
}

#[test]
fn stopping_signals_every_run_and_forgets_them() {
    let w = World::new("writer-stop");
    w.claude("slow");
    w.run("a", "x");
    stop(&w.app);
    assert_eq!(w.state("a"), json!({"running": false, "text": null, "error": null}));
}
