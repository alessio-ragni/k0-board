//! Everything K0 Desk knows about Claude Code and about the k0 board, with no window in it.
//!
//! The window is one way to show a conversation; this crate is the conversation. It can be tested
//! against a recorded exchange, on a machine with no screen and no Claude account.

pub mod between;
pub mod board;
pub mod closing;
pub mod commands;
pub mod conversation;
pub mod git;
pub mod history;
pub mod launch;
pub mod links;
pub mod parking;
pub mod process;
pub mod relay;
pub mod session;
pub mod wire;
