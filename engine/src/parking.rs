//! When a quiet session may give its memory back.
//!
//! A `claude` sitting idle holds between 90 and 800 MB and does nothing with them. The window keeps
//! the conversation on screen either way, and starting again takes a quarter of a second — so the
//! process goes as soon as it is certain that nobody, Claude included, is waiting for it.

use std::time::Duration;

use crate::conversation::{Conversation, Phase};

pub const AFTER: Duration = Duration::from_secs(5 * 60);

pub fn may_park(talk: &Conversation) -> bool {
    talk.phase == Phase::Idle && talk.background == 0 && !talk.has_timers && talk.open_ask().is_none()
}
