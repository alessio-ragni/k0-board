//! k0 in one window — the board, the Claude Code sessions in tabs, the search, the
//! settings and k0's other pages — with k0's server inside it.

pub mod account;
pub mod asks;
pub mod context_panel;
pub mod copying;
pub mod desk;
pub mod drawing;
pub mod launcher;
pub mod link;
pub mod linked;
pub mod lists;
pub mod login;
pub mod look;
pub mod memory;
#[cfg(target_os = "macos")]
pub mod menubar;
pub mod mobile;
pub mod pages;
pub mod peers;
pub mod places;
pub mod report;
pub mod serving;
pub mod session_view;
pub mod settings;
pub mod setup;
pub mod terminal;
pub mod uat_view;
pub mod update;
pub mod viewer;
pub mod week;
pub mod whereabouts;
pub mod writing;

/// This is k0 Dev: the same program under another name, to try a build beside the k0 one works
/// in. It looks at k0's board and never runs it, keeps its own tabs, and has no Dictate, no
/// updates, no menu bar and no hold on the stories' sessions. Told by the bundle it runs from
/// (`k0 Dev.app`), or by `K0_DEV=1`.
pub fn dev() -> bool {
    static DEV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DEV.get_or_init(|| {
        std::env::var("K0_DEV").is_ok_and(|v| v == "1")
            || std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains("/k0 Dev.app/"))
    })
}
