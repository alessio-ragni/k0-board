//! `platform/index.js` and `platform/contract.js`: the line between k0 and the operating system.
//! Everything below it differs per machine and reaches the machine only through the
//! [`Runner`](super::run::Runner) of the app. macOS (`platform/darwin`) is the one adapter so far;
//! elsewhere every capability reads false with a note, as `unsupported` does in index.js.
//!
//! One file per part of the adapter contract: `terminal`, `power`, `shell`, `metrics`,
//! `listeners` (darwin's servers.js), `dictate`.
//! `report()` puts their capabilities together — keep the key order of `NO_CAPABILITIES`.

pub mod dictate;
pub mod listeners;
pub mod metrics;
pub mod power;
pub mod shell;
pub mod terminal;

use crate::App;
use serde_json::{Map, Value, json};

/// `name`.
pub fn name() -> &'static str {
    if cfg!(target_os = "macos") { "macOS" } else { std::env::consts::OS }
}

/// `NO_CAPABILITIES` of contract.js.
pub fn no_capabilities() -> Value {
    json!({
        "terminal": {"windows": false, "font": false, "readScreen": false, "pasteWithoutSending": false, "title": false, "commands": false},
        "power": {"keepAwake": false, "keepDisplayAwake": false, "lidSleep": false, "battery": false},
        "metrics": {"pressure": false, "swap": false},
        "servers": {"run": false, "ports": false, "adopt": false},
        "service": {"autostart": false},
        "tray": false,
        "revealInFileManager": false,
        "openInFileManager": false,
        "dictation": false,
    })
}

/// `capabilities`, assembled from the parts.
pub fn capabilities(app: &App) -> Value {
    let mut c = no_capabilities();
    if !cfg!(target_os = "macos") {
        return c;
    }
    let m = c.as_object_mut().unwrap();
    m.insert("terminal".into(), terminal::capabilities(app));
    m.insert("power".into(), power::capabilities(app));
    m.insert("metrics".into(), metrics::capabilities(app));
    m.insert("servers".into(), listeners::capabilities(app));
    m.insert("service".into(), json!({"autostart": true}));
    m.insert("tray".into(), true.into());
    m.insert("revealInFileManager".into(), true.into());
    m.insert("openInFileManager".into(), true.into());
    m.insert("dictation".into(), dictate::capabilities(app));
    c
}

/// `can('a.b')`.
pub fn can(app: &App, dotted: &str) -> bool {
    let caps = capabilities(app);
    dotted.split('.').try_fold(&caps, |node, k| node.get(k)) == Some(&Value::Bool(true))
}

/// `notes`.
pub fn notes(app: &App) -> Map<String, Value> {
    let mut n = Map::new();
    if !cfg!(target_os = "macos") {
        n.insert("platform".into(), format!("k0 has no adapter for {} yet. The board and the file viewer work, but k0 cannot open terminals, keep the machine awake, or install itself as a service here. Adding a platform means filling in one directory under platform/ — see CONTRIBUTING.md.", name()).into());
        return n;
    }
    n.extend(dictate::notes(app));
    n.extend(listeners::notes(app));
    n
}

/// `why('a.b')`.
pub fn why(app: &App, dotted: &str) -> Option<String> {
    notes(app).get(dotted).and_then(|v| v.as_str()).map(String::from)
}

/// `report()`: sent with `/api/board`.
pub fn report(app: &App) -> Value {
    json!({"name": name(), "capabilities": capabilities(app), "notes": notes(app)})
}
