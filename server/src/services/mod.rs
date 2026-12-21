//! The services k0 reaches outside its own database: one module per file of `~/k0/server/`,
//! with the Node function names. Every effect on the machine goes through `app.run` (see
//! [`run`]): nothing in here calls `std::process` or opens a socket of its own.
//!
//! Each module keeps whatever state its Node file kept at module level in a `State` of its own,
//! gathered in [`State`] and held by the [`App`].

pub mod changelog;
pub mod cloud;
pub mod deposits;
pub mod dictate;
pub mod files;
pub mod git;
pub mod idle;
pub mod launcher;
pub mod logbook;
pub mod machine;
pub mod mode;
pub mod names;
pub mod pdf;
pub mod platform;
pub mod print;
pub mod prices;
pub mod recent;
pub mod report;
pub mod run;
pub mod servers;
pub mod sessions;
pub mod setup;
pub mod sync;
pub mod talks;
pub mod tickets;
pub mod update;
pub mod usage;
pub mod watcher;
pub mod weight;
pub mod worktree;
pub mod writer;

use crate::App;
use serde_json::{Value, json};

/// The module-level state of every service.
#[derive(Default)]
pub struct State {
    pub changelog: changelog::State,
    pub cloud: cloud::State,
    pub deposits: deposits::State,
    pub dictate: dictate::State,
    pub git: git::State,
    pub launcher: launcher::State,
    pub logbook: logbook::State,
    pub machine: machine::State,
    pub mobile: crate::mobile::State,
    pub mode: mode::State,
    pub names: names::State,
    pub pdf: pdf::State,
    pub recent: recent::State,
    pub report: report::State,
    pub servers: servers::State,
    pub setup: setup::State,
    pub sync: sync::State,
    pub talks: talks::State,
    pub tickets: tickets::State,
    pub update: update::State,
    pub usage: usage::State,
    pub watcher: watcher::State,
    pub worktree: worktree::State,
    pub writer: writer::State,
}

/// The answer a route gives while it is not built.
pub fn not_yet() -> (u16, Value) {
    (501, json!({"error": "not yet"}))
}

/// What index.js does at start, after the database and the settings: reconcile the dev servers,
/// start reading usage, start the cloud sync, put the power mode back.
pub fn startup(app: &App) {
    servers::reconcile(app);
    usage::start(app);
    weight::start(app);
    sync::learn_for_modules(app);
    sync::start(app);
    mode::start(app);
    crate::mobile::startup(app);
}

/// What index.js does on SIGTERM/SIGINT/SIGHUP and at exit: release the power mode, stop the
/// writer jobs, stop sync and the dictation engine.
pub fn shutdown(app: &App) {
    crate::mobile::stop(app, false);
    mode::stop_now(app);
    writer::stop(app);
    sync::stop(app);
    dictate::stop(app);
}
