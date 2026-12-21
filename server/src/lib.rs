//! k0's HTTP API in Rust: the same routes, bodies and answers as `~/k0/server/index.js`, on the
//! loopback address only, over the same database. See `docs/contract.md`.

pub mod api;
pub mod desk;
pub mod http;
pub mod mobile;
pub mod relay;
pub mod services;
pub mod shipped;
pub mod tick;

use k0_core::Db;
use k0_core::projects::Projects;
use k0_core::settings::Settings;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

/// Where everything is, from the environment the way the Node server reads it.
#[derive(Clone, Debug)]
pub struct Config {
    pub port: u16,
    pub k0_home: PathBuf,
    pub db: PathBuf,
    pub config: PathBuf,
    pub home: PathBuf,
    /// Where the files k0 ships with live (CHANGELOG.md, the skills): `K0_ROOT`, else this
    /// repository.
    pub root: PathBuf,
    /// `K0_CLOUD` is not `off`.
    pub cloud: bool,
    /// The k0 somebody uses, and not one a test or a trial makes: it asks where the projects are
    /// the first time, and gives Claude Code the `k0-*` commands.
    pub installed: bool,
}

impl Config {
    pub fn from_env() -> Config {
        // Windows has no HOME: the person's folder is USERPROFILE.
        let home = PathBuf::from(std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| "/".into()));
        let k0_home = std::env::var("K0_HOME").map(PathBuf::from).unwrap_or_else(|_| home.join(".k0"));
        let db = std::env::var("K0_DB")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| k0_home.join("k0.db"));
        let config = std::env::var("K0_CONFIG")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| k0_home.join("config.json"));
        let port = std::env::var("K0_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(4319);
        let root =
            std::env::var("K0_ROOT").ok().filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| shipped::root(&k0_home));
        let cloud = std::env::var("K0_CLOUD").as_deref() != Ok("off");
        Config { port, k0_home, db, config, home, root, cloud, installed: true }
    }

    /// Everything under one scratch directory: `<dir>/home`, `<dir>/k0`, port 0 (any free one),
    /// the cloud off. For tests and for anything that must not touch the real k0.
    pub fn scratch(dir: &std::path::Path) -> Config {
        Config {
            port: 0,
            k0_home: dir.join("k0"),
            db: dir.join("k0/k0.db"),
            config: dir.join("k0/config.json"),
            home: dir.join("home"),
            root: default_root(),
            cloud: false,
            installed: false,
        }
    }

    /// `~/.claude`, which Claude Code writes and k0 only reads (and, for a finished session's
    /// name, appends to).
    pub fn claude_dir(&self) -> PathBuf {
        self.home.join(".claude")
    }
}

fn default_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().map(PathBuf::from).unwrap_or_default()
}

/// The pace of the watching loop: see `tick.rs`.
pub struct Pace {
    pub next_at: Mutex<i64>,
    pub cv: Condvar,
    pub last_board: Mutex<i64>,
    pub pace: Mutex<i64>,
    /// `lastRun` of index.js: when each once-a-minute job last ran.
    pub last_run: Mutex<std::collections::HashMap<String, i64>>,
}

pub struct App {
    pub cfg: Config,
    pub db: Mutex<Db>,
    pub settings: Settings,
    pub projects: Projects,
    pub desk: desk::Desk,
    pub swept: Mutex<HashSet<String>>,
    pub pace: Pace,
    /// The one way out to the machine: processes, signals, HTTP. See `services::run`.
    pub run: Arc<dyn services::run::Runner>,
    /// What each service keeps between calls.
    pub svc: services::State,
    /// Set by `Handle::shutdown`: the loops end at their next turn.
    pub stopping: std::sync::atomic::AtomicBool,
    /// The app's own `Arc`, for the jobs that outlive a request (a thread holds the app).
    me: std::sync::OnceLock<std::sync::Weak<App>>,
}

impl App {
    pub fn open(cfg: Config) -> k0_core::Result<Arc<App>> {
        App::open_with(cfg, services::run::from_env())
    }

    pub fn open_with(cfg: Config, run: Arc<dyn services::run::Runner>) -> k0_core::Result<Arc<App>> {
        if let Some(dir) = cfg.db.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let db = Db::open(&cfg.db.to_string_lossy())?;
        let settings = Settings::new(cfg.config.to_string_lossy().to_string());
        let projects = Projects::new(cfg.home.clone());
        let app = Arc::new(App {
            cfg,
            db: Mutex::new(db),
            settings,
            projects,
            desk: desk::Desk::default(),
            swept: Mutex::new(HashSet::new()),
            pace: Pace {
                next_at: Mutex::new(0),
                cv: Condvar::new(),
                last_board: Mutex::new(0),
                pace: Mutex::new(tick::BUSY),
                last_run: Mutex::new(Default::default()),
            },
            run,
            svc: services::State::default(),
            stopping: std::sync::atomic::AtomicBool::new(false),
            me: std::sync::OnceLock::new(),
        });
        let _ = app.me.set(Arc::downgrade(&app));
        services::setup::look(&app);
        Ok(app)
    }

    /// This app as an `Arc`, for a thread that must outlive the request it was started from.
    pub fn arc(&self) -> Arc<App> {
        self.me.get().and_then(|w| w.upgrade()).expect("an App is only made by App::open_with")
    }

    /// This app as a `Weak`: a background job holds it and lets go when the app is gone.
    pub fn weak(&self) -> std::sync::Weak<App> {
        self.me.get().cloned().unwrap_or_default()
    }

    pub fn backlog_on(&self) -> bool {
        self.settings.read().backlog
    }
}

/// A running server: what `start` hands back to whoever embeds k0 (the app, a test).
pub struct Handle {
    pub app: Arc<App>,
    port: u16,
    server: Mutex<Option<Arc<tiny_http::Server>>>,
    threads: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl Handle {
    /// The port it really listens on (the one asked for, or the free one picked for port 0).
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Stops cleanly: no new request is taken, the watching loop ends, the power mode is
    /// released, writer jobs and sync are stopped. What index.js does on SIGTERM. Idempotent.
    pub fn shutdown(&self) {
        use std::sync::atomic::Ordering;
        if self.app.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(s) = self.server.lock().unwrap().as_ref() {
            s.unblock();
        }
        self.app.pace.cv.notify_all();
        services::shutdown(&self.app);
        for t in self.threads.lock().unwrap().drain(..) {
            let _ = t.join();
        }
        // The last reference: dropping it closes the listening socket.
        self.server.lock().unwrap().take();
    }

    /// Blocks until `shutdown` is called (from another thread or a signal handler).
    pub fn wait(&self) {
        let serve = self.threads.lock().unwrap().pop();
        if let Some(t) = serve {
            let _ = t.join();
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Starts k0 in this process: opens the database (migrating it), writes the settings file if
/// there is none, runs the start-up of the services, starts the watching loop and serves the
/// API on `127.0.0.1:<cfg.port>` on threads of its own. The runner is the one `K0_RUNNER` names.
pub fn start(cfg: Config) -> std::io::Result<Handle> {
    start_with(cfg, services::run::from_env())
}

/// `start` with the runner given: a `Fake` in tests.
pub fn start_with(cfg: Config, run: Arc<dyn services::run::Runner>) -> std::io::Result<Handle> {
    let server = tiny_http::Server::http(("127.0.0.1", cfg.port)).map_err(|e| std::io::Error::other(e.to_string()))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(cfg.port);
    let mut cfg = cfg;
    cfg.port = port;
    let app = App::open_with(cfg, run).map_err(|e| std::io::Error::other(e.0))?;
    services::setup::prepare(&app);
    services::startup(&app);
    let server = Arc::new(server);
    let ticking = tick::start(app.clone());
    let serving = {
        let (app, server) = (app.clone(), server.clone());
        std::thread::spawn(move || http::serve_on(app, &server, port))
    };
    Ok(Handle { app, port, server: Mutex::new(Some(server)), threads: Mutex::new(vec![ticking, serving]) })
}

/// Opens everything, writes the settings file if there is none, starts the loop and serves until
/// the process ends.
pub fn run(cfg: Config) -> std::io::Result<()> {
    let h = start(cfg)?;
    h.wait();
    Ok(())
}

/// For tests (unit and integration): an app on a scratch directory with a [`Fake`] runner, and
/// a way to call a route without a socket.
///
/// [`Fake`]: services::run::Fake
pub mod testing {
    use crate::services::run::Fake;
    use crate::{App, Config};
    use serde_json::Value;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A scratch app. The directory goes when this is dropped.
    pub struct Scratch {
        pub dir: PathBuf,
        pub app: Arc<App>,
        pub fake: Arc<Fake>,
    }

    impl Scratch {
        /// `<dir>/home`, which is `$HOME` for the app (`~/.claude` is `<dir>/home/.claude`).
        pub fn home(&self) -> PathBuf {
            self.dir.join("home")
        }

        /// A directory under the scratch home with a `.git` folder in it, so k0 takes it for a
        /// repository (no git is run).
        pub fn repo(&self, name: &str) -> String {
            let p = self.home().join(name);
            std::fs::create_dir_all(p.join(".git")).unwrap();
            p.to_string_lossy().into_owned()
        }

        /// Calls a route in-process: `(status, body as JSON, or the text when it is not JSON)`.
        pub fn call(&self, method: &str, url: &str, body: Option<Value>) -> (u16, Value) {
            call(&self.app, method, url, body)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// The real machine for `git` alone, with the machine's git configuration out of the way:
    /// anything else run, spawned, signalled or fetched panics or fails. The only real runner a
    /// test may use.
    pub struct GitOnly;

    impl crate::services::run::Runner for GitOnly {
        fn run(&self, cmd: &crate::services::run::Cmd) -> crate::services::run::Output {
            let name = std::path::Path::new(&cmd.program).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            assert_eq!(name, "git", "only git may run in a test, not {}", cmd.line());
            let mut c = cmd.clone();
            c.env.push(("GIT_CONFIG_NOSYSTEM".into(), "1".into()));
            c.env.push(("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()));
            crate::services::run::Real.run(&c)
        }
        fn spawn(&self, cmd: &crate::services::run::Cmd, _: &crate::services::run::SpawnOpts) -> Result<crate::services::run::Child, String> {
            panic!("nothing is spawned in a test: {}", cmd.line())
        }
        fn signal(&self, _: i32, _: i32) -> Result<(), i32> {
            Err(3)
        }
        fn http(&self, _: &crate::services::run::HttpReq) -> Result<crate::services::run::HttpResp, String> {
            Err("no network in a test".into())
        }
    }

    /// A fresh directory under the system's temporary directory.
    pub fn temp_dir(name: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "k0-test-{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home")).unwrap();
        d
    }

    /// An app on a scratch directory with a fake runner and the settings file written.
    pub fn scratch(name: &str) -> Scratch {
        let dir = temp_dir(name);
        let fake = Fake::new();
        let app = App::open_with(Config::scratch(&dir), fake.clone()).unwrap();
        app.settings.ensure();
        Scratch { dir, app, fake }
    }

    /// `api(req, res)` without the socket (the guard is not in the way).
    pub fn call(app: &App, method: &str, url: &str, body: Option<Value>) -> (u16, Value) {
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        let req = crate::http::Req {
            method: method.to_string(),
            path: path.to_string(),
            query: crate::http::parse_query(query),
            raw_body: Ok(body.map(|b| k0_core::js::stringify(&b)).unwrap_or_default()),
            host: format!("127.0.0.1:{}", app.cfg.port),
        };
        let reply = if path.starts_with("/api/") {
            crate::api::api(app, &req)
        } else if path == "/auth/callback" {
            crate::services::cloud::auth_callback(app, &req)
        } else if path == "/files.html" {
            crate::services::print::serve(app, &req)
        } else {
            crate::http::Reply::text(404, None, "Not found")
        };
        let v = serde_json::from_slice(&reply.body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&reply.body).into_owned()));
        (reply.code, v)
    }
}
