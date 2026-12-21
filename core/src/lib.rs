//! k0's engine without the HTTP: the database (`~/.k0/k0.db`, same file and schema as k0), the
//! rules of the backlog, the settings file and the `.k0/` mirror. Each module is the Rust twin of
//! one file of `~/k0/server/`, named after it, except `journal`, `tickets` and `uat`, which old k0 never had.

pub mod backlog;
pub mod db;
pub mod finish;
pub mod journal;
pub mod js;
pub mod mirror;
pub mod names;
pub mod projects;
pub mod settings;
pub mod tickets;
pub mod uat;

pub use db::{Db, Error, Result};
