//! k0 in one window — the board, the Claude Code sessions in tabs, the search, the
//! settings and k0's other pages — with k0's server inside it.

pub mod asks;
pub mod desk;
pub mod launcher;
pub mod link;
pub mod lists;
pub mod login;
pub mod look;
pub mod memory;
#[cfg(target_os = "macos")]
pub mod menubar;
pub mod moving;
pub mod pages;
pub mod serving;
pub mod session_view;
pub mod settings;
pub mod terminal;
pub mod update;
pub mod viewer;
pub mod whereabouts;
