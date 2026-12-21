//! The first page: what k0 needs, looked at by itself, one line for each thing. It is in the
//! board's place until everything is there, and is never seen again after that.
//!
//! Claude Code first: k0 works through it and does not install it, so without it the page stops
//! there and says so. Then the sign-in to it, the k0 account, git, and the folder the projects are in, which is all k0
//! reads. Each line turns green on its own; only the first one left has something to press.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::serving;

/// How often what is missing is looked for: somebody is installing it meanwhile.
const LOOK: Duration = Duration::from_secs(2);
const CLAUDE_PAGE: &str = "https://code.claude.com/docs/en/setup";
const GIT_PAGE: &str = "https://git-scm.com/downloads/win";

struct Wanted;
impl Global for Wanted {}

/// From here on the window looks at what is missing when it opens. The tests leave it out.
pub fn init(cx: &mut App) {
    cx.set_global(Wanted);
}

/// The first page for a window being made, when [`init`] was called.
pub fn view(cx: &mut App) -> Option<Entity<SetupView>> {
    cx.has_global::<Wanted>().then(|| cx.new(SetupView::new))
}

/// What was found, the last time it was looked for. `None`: not looked at yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub claude: Option<bool>,
    pub signed_in: Option<bool>,
    pub git: Option<bool>,
    /// What `/api/setup` says of the folder: `chosen`, `missing`, `unchosen`, `home`.
    pub folder: Option<String>,
    /// Which folder it is.
    pub path: String,
    /// Why Claude Code could not be given k0's commands.
    pub commands: Option<String>,
    /// What `/api/setup` says of the k0 account: `in`, `out`, `waiting` to be let in, `unknown`
    /// while k0 Cloud has not said, `off` where it is not used.
    pub account: Option<String>,
    /// The board was sent to the account already, this time round.
    moving: bool,
}

/// The lines, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Claude,
    SignIn,
    Account,
    Git,
    Folder,
}

pub const STEPS: [Step; 5] = [Step::Claude, Step::SignIn, Step::Account, Step::Git, Step::Folder];

impl Found {
    fn done(&self, step: Step, without_git: bool) -> bool {
        match step {
            Step::Claude => self.claude == Some(true),
            Step::SignIn => self.signed_in == Some(true),
            Step::Account => matches!(self.account.as_deref(), Some("in" | "off")),
            Step::Git => self.git == Some(true) || without_git,
            Step::Folder => matches!(self.folder.as_deref(), Some("chosen" | "home")),
        }
    }

    /// The first line left to do.
    pub fn next(&self, without_git: bool) -> Option<Step> {
        STEPS.into_iter().find(|s| !self.done(*s, without_git))
    }

    /// Whether somebody who has used k0 has to be stopped here. A sign-in that ran out is not a
    /// reason: the session it stops has its own button. Nor is git, where it can be done without.
    /// The k0 account is one, but only when it is certain: with no network the last answer stands, and
    /// `unknown` stops nobody.
    fn stops(&self) -> bool {
        self.claude == Some(false)
            || matches!(self.account.as_deref(), Some("out" | "waiting"))
            || matches!(self.folder.as_deref(), Some("unchosen" | "missing"))
            || git_needed() && self.git == Some(false)
    }
}

/// On Windows Claude Code runs k0's commands in the Bash that comes with git.
fn git_needed() -> bool {
    cfg!(windows)
}

fn port(cx: &App) -> u16 {
    cx.try_global::<serving::Serving>().map_or_else(serving::port, |s| s.port)
}

/// Nobody has used the k0 whose settings are here: the page is there from the first frame, and not
/// the board for a moment.
fn never_used(config: &std::path::Path) -> bool {
    match std::fs::read_to_string(config) {
        Err(_) => true,
        Ok(text) => serde_json::from_str::<Value>(&text).is_ok_and(|v| v["projectsRoot"] == ""),
    }
}

fn look(port: u16, before: Found) -> Found {
    let claude = k0_engine::launch::find_claude().filter(|p| p.is_file());
    // Once seen it is not asked again: it is a program to run each time.
    let signed_in = match &claude {
        Some(_) if before.signed_in == Some(true) => Some(true),
        Some(claude) => Some(crate::login::signed_in(claude).is_some()),
        None => None,
    };
    let mut now = Found {
        claude: Some(claude.is_some()),
        signed_in,
        git: Some(before.git == Some(true) || k0_engine::launch::git_here()),
        moving: before.moving,
        ..Found::default()
    };
    match serving::get(port, "/api/setup") {
        Ok(a) if a.code == 200 => {
            let said = a.json();
            now.folder = said["folder"].as_str().map(str::to_string);
            now.path = said["projects_root"].as_str().unwrap_or_default().to_string();
            now.commands = said["commands_trouble"].as_str().map(str::to_string);
            // A k0 from before the account was asked here says nothing of it, and stops nobody.
            now.account = Some(said["account"].as_str().unwrap_or("off").to_string());
            // Stories made before signing in: they are given the account's numbers and go up, with a
            // copy of the board kept first. One that does not go through is asked again at the next start.
            if now.account.as_deref() == Some("in") && said["needs_move"] == true && !before.moving {
                let _ = serving::request(port, "POST", "/api/cloud/move", Some(&json!({})), Duration::from_secs(120));
                now.moving = true;
            }
        }
        // A k0 that does not know the question has a board of its own already.
        Ok(a) if a.code == 404 => {
            now.folder = Some("home".into());
            now.account = Some("off".into());
        }
        _ => {}
    }
    now
}

pub struct SetupView {
    port: u16,
    found: Found,
    /// The page is up, and stays until every line is green.
    up: bool,
    /// It was chosen to go on without git, or without the folder that is not there now.
    without_git: bool,
    without_folder: bool,
    /// The terminal for the sign-in was opened.
    signing: bool,
    /// The browser was opened for the k0 account.
    joining: bool,
    trouble: Option<String>,
    _looking: Task<()>,
}

impl SetupView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let port = port(cx);
        let looking = cx.spawn(async move |this, cx| {
            loop {
                let Ok(before) = this.read_with(cx, |this, _| this.found.clone()) else { return };
                let now = cx.background_executor().spawn(async move { look(port, before) }).await;
                let Ok(over) = this.update(cx, |this, cx| this.seen(now, cx)) else { return };
                if over {
                    return;
                }
                cx.background_executor().timer(LOOK).await;
            }
        });
        SetupView {
            port,
            found: Found::default(),
            up: never_used(&serving::config(port).config),
            without_git: false,
            without_folder: false,
            signing: false,
            joining: false,
            trouble: None,
            _looking: looking,
        }
    }

    /// Takes in what was found; `true` once there is nothing more to look for.
    fn seen(&mut self, now: Found, cx: &mut Context<Self>) -> bool {
        if now != self.found {
            self.found = now;
            cx.notify();
        }
        self.settle(cx)
    }

    fn settle(&mut self, cx: &mut Context<Self>) -> bool {
        // The server is still starting: nothing is known of the folder.
        if self.found.folder.is_none() && self.found.claude != Some(false) {
            return false;
        }
        let was = self.up;
        self.up = self.up || self.found.stops();
        let left = match self.found.next(self.without_git) {
            Some(Step::Folder) if self.without_folder => None,
            left => left,
        };
        if left.is_none() || !self.up {
            self.up = false;
        }
        if was != self.up {
            cx.notify();
        }
        // Signed in, and k0 Cloud has not said who it is: asked until it does.
        !self.up && self.found.account.as_deref() != Some("unknown")
    }

    /// Whether it is in the board's place.
    pub fn showing(&self) -> bool {
        self.up
    }

    /// k0 is not used without an account that is open: the page is in the sessions' place too, and not
    /// only in the board's. What else can be missing stops each session by itself.
    pub fn shut(&self) -> bool {
        self.up && matches!(self.found.account.as_deref(), Some("out" | "waiting"))
    }

    pub fn found(&self) -> &Found {
        &self.found
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(claude) = k0_engine::launch::find_claude() else { return };
        self.trouble = crate::terminal::run(&claude, &["auth", "login"]).err().map(|e| format!("The terminal did not open: {e}"));
        self.signing = self.trouble.is_none();
        cx.notify();
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        let picking = ask_folder(cx);
        cx.spawn(async move |this, cx| {
            if let Some(folder) = picking.await {
                let _ = this.update(cx, |this, cx| this.choose(folder, cx));
            }
        })
        .detach();
    }

    /// The folder the projects are in, as the system's window answers it.
    pub fn choose(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let port = self.port;
        cx.spawn(async move |this, cx| {
            let went = cx.background_executor().spawn(async move { keep_folder(port, folder) }).await;
            let _ = this.update(cx, |this, cx| {
                match went {
                    Ok(said) => {
                        this.trouble = None;
                        this.found.folder = said["folder"].as_str().map(str::to_string);
                        this.found.path = said["projects_root"].as_str().unwrap_or_default().to_string();
                        this.settle(cx);
                    }
                    Err(why) => this.trouble = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn line(&self, step: Step, current: Option<Step>, cx: &mut Context<Self>) -> AnyElement {
        let mac = cfg!(target_os = "macos");
        let found = &self.found;
        let done = found.done(step, self.without_git);
        let here = current == Some(step);
        let muted = cx.theme().muted_foreground;
        let (id, title) = match step {
            Step::Claude => ("setup-claude", "Claude Code"),
            Step::SignIn => ("setup-sign-in", "Your Claude account"),
            Step::Account => ("setup-account", "Your k0 account"),
            Step::Git => ("setup-git", "Git"),
            Step::Folder => ("setup-folder", "Your projects"),
        };
        let looking = match step {
            Step::Claude => found.claude.is_none(),
            Step::SignIn => found.signed_in.is_none(),
            Step::Account => matches!(found.account.as_deref(), None | Some("unknown")),
            Step::Git => found.git.is_none(),
            Step::Folder => found.folder.is_none(),
        };
        let says: String = match step {
            Step::Claude if done => "It is on this computer.".into(),
            Step::Claude if looking => "Looking for it…".into(),
            Step::Claude => "Claude Code is not on this computer. k0 works through it, so it has to be there first: install it, \
                             and k0 goes on by itself as soon as it finds it."
                .into(),
            Step::SignIn if done => "You are signed in.".into(),
            Step::SignIn if !here || looking => "Claude Code signed in with your account.".into(),
            Step::SignIn if self.signing => "Finish in the browser. When it says you are signed in, come back here and close the terminal.".into(),
            Step::SignIn => "A terminal opens, and from it your browser, where you sign in. It is the only time you need one.".into(),
            Step::Account if found.account.as_deref() == Some("off") => "k0 Cloud is switched off on this computer.".into(),
            Step::Account if done => "You are signed in, and your account is open.".into(),
            Step::Account if found.account.as_deref() == Some("waiting") => {
                "You are signed in. Accounts are opened one at a time: yours is waiting, and k0 goes on by itself as soon as it is open.".into()
            }
            Step::Account if here && found.account.as_deref() == Some("unknown") => "Asking k0 Cloud who you are…".into(),
            Step::Account if here && looking => "Starting k0…".into(),
            Step::Account if here && self.joining => "Finish in the browser. When it says you are signed in, k0 goes on by itself.".into(),
            Step::Account => "Your board is kept with it, and found again on any computer. You sign in once, in the browser.".into(),
            Step::Git if found.git == Some(true) => "It is on this computer.".into(),
            Step::Git if done => "Going on without it: no branches and no separate copies to work in.".into(),
            Step::Git if !here || looking => "What keeps the versions of your files.".into(),
            Step::Git if git_needed() => "Git for Windows is not on this computer. Claude Code needs it to run k0’s commands: install it, \
                                          leaving every choice as it is, and k0 goes on by itself."
                .into(),
            Step::Git => "Git is not on this computer. With it k0 shows your branches and gives each story its own copy to work in.".into(),
            Step::Folder if done => found.path.clone(),
            Step::Folder if looking && here => "Starting k0…".into(),
            Step::Folder if found.folder.as_deref() == Some("missing") => {
                format!("{} is not there now. Connect its disk, or choose another folder.", found.path)
            }
            Step::Folder => "Choose the folder that has all your projects in it. Every folder inside becomes a project on the board, and \
                             k0 reads nothing outside it."
                .into(),
        };
        let buttons: Vec<Button> = if !here || looking {
            Vec::new()
        } else {
            match step {
                Step::Claude => vec![
                    Button::new("setup-claude-how").label("How to install it").primary().on_click(|_, _, cx| cx.open_url(CLAUDE_PAGE)),
                ],
                Step::SignIn => vec![
                    Button::new("setup-sign-in-go")
                        .label(if self.signing { "Open it again" } else { "Sign in" })
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
                ],
                Step::Account if found.account.as_deref() == Some("waiting") => Vec::new(),
                Step::Account => crate::account::buttons(self.port, cx, |this, went, _| {
                    this.joining = went.is_ok();
                    this.trouble = went.err();
                }),
                Step::Git => {
                    let install = Button::new("setup-git-how").label("Install Git").primary().on_click(move |_, _, cx| {
                        if mac {
                            // Mac only.
                            let _ = std::process::Command::new("/usr/bin/xcode-select").arg("--install").spawn();
                        } else {
                            cx.open_url(GIT_PAGE);
                        }
                    });
                    let without = Button::new("setup-git-without").label("Go on without it").on_click(cx.listener(|this, _, _, cx| {
                        this.without_git = true;
                        this.settle(cx);
                        cx.notify();
                    }));
                    if git_needed() { vec![install] } else { vec![install, without] }
                }
                Step::Folder => {
                    let choose = Button::new("setup-folder-choose")
                        .label("Choose the folder…")
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| this.pick(cx)));
                    let without = Button::new("setup-folder-without").label("Open the board anyway").on_click(cx.listener(|this, _, _, cx| {
                        this.without_folder = true;
                        this.settle(cx);
                        cx.notify();
                    }));
                    if found.folder.as_deref() == Some("missing") { vec![choose, without] } else { vec![choose] }
                }
            }
        };
        let number = STEPS.iter().position(|s| *s == step).unwrap_or_default() + 1;
        let mark = div()
            .flex_none()
            .size(px(26.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .map(|d| {
                if done {
                    d.bg(cx.theme().success).text_color(cx.theme().success_foreground).child(IconName::Check)
                } else if here {
                    d.bg(cx.theme().button_primary).text_color(cx.theme().button_primary_foreground).child(number.to_string())
                } else {
                    d.bg(cx.theme().muted).text_color(muted).child(number.to_string())
                }
            });
        let state = if done { "done" } else if here { "now" } else { "later" };
        div()
            .id(id)
            .role(Role::ListItem)
            .aria_label(format!("{title}, {state}: {says}"))
            .test_support()
            .flex()
            .gap_4()
            .py_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).when(!done && !here, |d| d.text_color(muted)).child(title))
                    .child(div().text_sm().text_color(muted).child(says))
                    .when(!buttons.is_empty(), |d| d.child(div().flex().gap_2().pt_2().children(buttons)))
                    .when(here, |d| {
                        d.children(self.trouble.clone().map(|why| div().id("setup-trouble").test_support().text_sm().text_color(cx.theme().danger).child(why)))
                    }),
            )
            .into_any_element()
    }
}

impl Render for SetupView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.found.next(self.without_git);
        let lines: Vec<AnyElement> = STEPS.into_iter().map(|s| self.line(s, current, cx)).collect();
        // The server could not start: the folder cannot be kept, and why is said here, since the
        // board that says it is not on the screen.
        let server = serving::notice(&serving::role(cx), self.port).map(|(text, ..)| text);
        let commands = self.found.commands.clone().map(|why| format!("Claude Code could not be given k0’s commands. {why}"));
        div().id("setup").test_support().size_full().overflow_y_scroll().bg(cx.theme().background).child(
            div()
                .max_w(px(680.))
                .mx_auto()
                .px_8()
                .py(px(56.))
                .flex()
                .flex_col()
                .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child("Welcome to k0"))
                .child(
                    div()
                        .pt_1()
                        .pb_4()
                        .text_color(cx.theme().muted_foreground)
                        .child("A few things have to be in place. k0 checks them by itself, and asks you only for what it cannot do."),
                )
                .children(lines)
                .children(server.into_iter().chain(commands).enumerate().map(|(ix, why)| {
                    div().id(("setup-notice", ix)).test_support().pt_4().text_sm().text_color(cx.theme().danger).child(why)
                })),
        )
    }
}

/// The system's own window to choose a folder.
fn ask_folder<T: 'static>(cx: &mut Context<T>) -> Task<Option<PathBuf>> {
    let picking = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Choose".into()) });
    cx.background_executor().spawn(async move {
        match picking.await {
            Ok(Ok(Some(paths))) => paths.into_iter().next(),
            _ => None,
        }
    })
}

fn keep_folder(port: u16, folder: PathBuf) -> Result<Value, String> {
    if k0_engine::board::only_looking() {
        return Err(k0_engine::board::ONLY_LOOKING.into());
    }
    let body = json!({ "projects_root": folder.to_string_lossy() });
    match serving::request(port, "POST", "/api/setup", Some(&body), Duration::from_secs(15)) {
        Ok(a) if a.code == 200 => Ok(a.json()),
        Ok(a) => Err(a.json()["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("k0 answered {}", a.code))),
        Err(serving::Trouble::Nobody) => Err("k0’s server is not running.".into()),
        Err(serving::Trouble::Broken(why)) => Err(why),
    }
}

/// Settings → Projects: the folder in use, and a button to change it.
pub struct FolderCard {
    port: u16,
    state: Value,
    busy: bool,
    trouble: Option<String>,
}

impl FolderCard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let port = port(cx);
        cx.spawn(async move |this, cx| {
            let said = cx.background_executor().spawn(async move { serving::get(port, "/api/setup") }).await;
            if let Some(said) = said.ok().filter(|a| a.code == 200) {
                let _ = this.update(cx, |this, cx| {
                    this.state = said.json();
                    cx.notify();
                });
            }
        })
        .detach();
        FolderCard { port, state: Value::Null, busy: false, trouble: None }
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        let (picking, port) = (ask_folder(cx), self.port);
        cx.spawn(async move |this, cx| {
            let Some(folder) = picking.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.busy = true;
                cx.notify();
            });
            let went = cx.background_executor().spawn(async move { keep_folder(port, folder) }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match went {
                    Ok(said) => (this.state, this.trouble) = (said, None),
                    Err(why) => this.trouble = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for FolderCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.state["projects_root"].as_str().unwrap_or_default();
        let (now, button) = match self.state["folder"].as_str() {
            Some("chosen") => (path.to_string(), "Change…"),
            Some("missing") => (format!("{path} — not there now"), "Change…"),
            Some("home") => (format!("{path}, and wherever Claude Code has worked"), "Choose a folder…"),
            Some(_) => ("Not chosen yet".into(), "Choose a folder…"),
            // An older k0 serves the board, or none does: there is nothing to choose.
            None => return div().into_any_element(),
        };
        div()
            .id("settings-projects")
            .role(Role::Group)
            .aria_label(format!("Projects: {now}"))
            .test_support()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Projects"))
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(
                "The folder with all your projects in it: every folder inside is one on the board. A repository that has stories stays, wherever it is.",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().min_w_0().child(now))
                    .child(Button::new("settings-projects-choose").label(button).disabled(self.busy).on_click(cx.listener(|this, _, _, cx| this.pick(cx)))),
            )
            .children(self.trouble.clone().map(|why| div().text_sm().text_color(cx.theme().danger).child(why)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Found {
        Found { claude: Some(true), signed_in: Some(true), account: Some("in".into()), git: Some(true), folder: Some("chosen".into()), ..Found::default() }
    }

    #[::core::prelude::v1::test]
    fn one_thing_at_a_time_and_claude_first() {
        assert_eq!(Found::default().next(false), Some(Step::Claude));
        assert_eq!(Found { claude: Some(false), folder: Some("chosen".into()), ..all() }.next(false), Some(Step::Claude), "nothing goes on without it");
        assert_eq!(Found { signed_in: Some(false), ..all() }.next(false), Some(Step::SignIn));
        for not_in in ["out", "waiting", "unknown"] {
            assert_eq!(Found { account: Some(not_in.into()), ..all() }.next(false), Some(Step::Account), "{not_in}");
        }
        assert_eq!(Found { account: Some("off".into()), ..all() }.next(false), None);
        assert_eq!(Found { git: Some(false), ..all() }.next(false), Some(Step::Git));
        assert_eq!(Found { git: Some(false), ..all() }.next(true), None);
        assert_eq!(Found { folder: Some("unchosen".into()), ..all() }.next(false), Some(Step::Folder));
        assert_eq!(all().next(false), None);
    }

    #[::core::prelude::v1::test]
    fn who_uses_k0_already_is_stopped_only_when_it_cannot_work() {
        assert!(!Found { folder: Some("home".into()), ..all() }.stops(), "a k0 from before goes on as it was");
        assert!(!Found { signed_in: Some(false), ..all() }.stops());
        assert!(Found { account: Some("out".into()), ..all() }.stops() && Found { account: Some("waiting".into()), ..all() }.stops());
        assert!(!Found { account: Some("unknown".into()), ..all() }.stops() && !Found { account: None, ..all() }.stops(), "only when it is certain");
        assert!(Found { claude: Some(false), ..all() }.stops());
        assert!(Found { folder: Some("missing".into()), ..all() }.stops());
        assert_eq!(Found { git: Some(false), ..all() }.stops(), cfg!(windows));
    }

    #[::core::prelude::v1::test]
    fn a_k0_nobody_has_used() {
        let dir = std::env::temp_dir().join(format!("k0-never-used-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.json");
        assert!(never_used(&file));
        std::fs::write(&file, r#"{"projectsRoot": ""}"#).unwrap();
        assert!(never_used(&file), "closed before a folder was chosen");
        std::fs::write(&file, r#"{"backlog": true}"#).unwrap();
        assert!(!never_used(&file), "from before it was asked");
        let _ = std::fs::remove_dir_all(dir);
    }
}
