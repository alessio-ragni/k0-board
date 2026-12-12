//! What only a Mac does for K0 Desk: the menu-bar item, notifications, the power-mode toggles,
//! the two helpers for sessions still in Terminal (image paste, Shift+Enter), and k0 Dictate.
//!
//! Pure parts (tested anywhere): [`board`], [`tray`], [`notify`], [`clipboard`], [`dictate`],
//! [`shift_enter`], [`cmd`]. AppKit parts (macOS only, main thread): [`status_item`],
//! [`notifications`], [`terminal`], [`pasteboard`]. See docs/mac.md.

pub mod board;
pub mod clipboard;
pub mod cmd;
pub mod dictate;
pub mod notify;
pub mod shift_enter;
pub mod tray;

#[cfg(target_os = "macos")]
pub mod notifications;
#[cfg(target_os = "macos")]
pub mod pasteboard;
#[cfg(target_os = "macos")]
pub mod status_item;
#[cfg(target_os = "macos")]
pub mod terminal;

pub use board::{Live, Mode, Snapshot, Story};
pub use tray::{Action, NotificationsSwitch, TrayModel};
