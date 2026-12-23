//! How the window looks: light or dark, which font, how big.
//!
//! One small file, `settings.json` in the program's own folder. The window writes it when the
//! person changes something, and reads it again whenever it changes on disk — so Claude, asked
//! for "a bigger font", edits the file and the window follows at once. See `skills/k0-settings`.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::*;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Light,
    Dark,
    /// Light or dark as the Mac is.
    System,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System];

    pub fn key(self) -> &'static str {
        match self {
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
            ThemeChoice::System => "system",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::Light => "Light",
            ThemeChoice::Dark => "Dark",
            ThemeChoice::System => if cfg!(target_os = "macos") { "Follow the Mac" } else { "Follow Windows" },
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text.trim().to_lowercase().as_str() {
            "light" => ThemeChoice::Light,
            "dark" => ThemeChoice::Dark,
            "system" | "auto" | "mac" => ThemeChoice::System,
            _ => return None,
        })
    }
}

pub const SMALLEST: f32 = 10.;
pub const LARGEST: f32 = 28.;
pub const DEFAULT_SIZE: f32 = 16.;
/// The font the system uses for its own windows.
pub const SYSTEM_FONT: &str = "System";

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// A font family installed on this computer, or `System`.
    pub font_family: String,
    /// The size of ordinary text, in points: everything else is drawn in proportion.
    pub font_size: f32,
    /// Notifications when a story needs an answer or an approval (the menu bar's switch).
    pub notifications: bool,
    /// A handover story another repository's session creates starts its own session, in Plan,
    /// without waiting for a click on the board. Off unless switched on.
    pub handover_autostart: bool,
    /// Claude ends a piece of work with what it did and what is left for you, as numbered lines.
    pub closing_summary: bool,
    /// Saturday and Sunday count among the days the week's allowance is shared over.
    pub weekends: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: ThemeChoice::System, font_family: SYSTEM_FONT.into(), font_size: DEFAULT_SIZE, notifications: true, handover_autostart: false, closing_summary: true, weekends: true }
    }
}

impl Settings {
    /// Whatever can be made sense of; the rest stays as it was by default.
    pub fn parse(text: &str) -> Settings {
        let mut out = Settings::default();
        let Ok(v) = serde_json::from_str::<Value>(text) else { return out };
        if let Some(theme) = v["theme"].as_str().and_then(ThemeChoice::parse) {
            out.theme = theme;
        }
        if let Some(family) = v["font_family"].as_str().map(str::trim).filter(|f| !f.is_empty()) {
            out.font_family = family.to_string();
        }
        if let Some(size) = v["font_size"].as_f64() {
            out.font_size = (size as f32).clamp(SMALLEST, LARGEST);
        }
        if let Some(on) = v["notifications"].as_bool() {
            out.notifications = on;
        }
        if let Some(on) = v["handover_autostart"].as_bool() {
            out.handover_autostart = on;
        }
        if let Some(on) = v["closing_summary"].as_bool() {
            out.closing_summary = on;
        }
        if let Some(on) = v["weekends"].as_bool() {
            out.weekends = on;
        }
        out
    }

    pub fn to_text(&self) -> String {
        let v = json!({ "theme": self.theme.key(), "font_family": self.font_family, "font_size": self.font_size, "notifications": self.notifications, "handover_autostart": self.handover_autostart, "closing_summary": self.closing_summary, "weekends": self.weekends });
        serde_json::to_string_pretty(&v).expect("plain JSON") + "\n"
    }

    /// The family as the font system knows it.
    pub fn family(&self) -> SharedString {
        if self.font_family.eq_ignore_ascii_case(SYSTEM_FONT) {
            ".SystemUIFont".into()
        } else {
            self.font_family.clone().into()
        }
    }
}

pub fn file() -> PathBuf {
    crate::memory::folder().join("settings.json")
}

pub fn read() -> (Settings, Option<String>) {
    match std::fs::read_to_string(file()) {
        Ok(text) => (Settings::parse(&text), Some(text)),
        Err(_) => (Settings::default(), None),
    }
}

/// The settings in force, and the file as it was when they were read or written.
pub struct Current {
    pub settings: Settings,
    seen: Option<String>,
}

impl Global for Current {}

pub fn get(cx: &App) -> Settings {
    cx.try_global::<Current>().map(|c| c.settings.clone()).unwrap_or_default()
}

/// Reads the file, applies it, and keeps an eye on it from then on.
pub fn init(cx: &mut App) {
    let (settings, seen) = read();
    cx.set_global(Current { settings, seen });
    crate::look::apply(cx);
    let every = Duration::from_millis(
        std::env::var("K0_DESK_SETTINGS_POLL_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(400),
    );
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(every).await;
            let text = cx.background_executor().spawn(async { std::fs::read_to_string(file()).ok() }).await;
            cx.update(|cx| {
                let changed = cx.try_global::<Current>().is_some_and(|c| c.seen != text);
                if let (true, Some(text)) = (changed, text) {
                    let settings = Settings::parse(&text);
                    let current = cx.global_mut::<Current>();
                    current.seen = Some(text);
                    if current.settings != settings {
                        current.settings = settings;
                        crate::look::apply(cx);
                    }
                }
            });
        }
    })
    .detach();
}

/// Changes something, applies it, and writes it down.
pub fn change(cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    if !cx.has_global::<Current>() {
        cx.set_global(Current { settings: Settings::default(), seen: None });
    }
    let current = cx.global_mut::<Current>();
    edit(&mut current.settings);
    current.settings.font_size = current.settings.font_size.clamp(SMALLEST, LARGEST);
    let text = current.settings.to_text();
    current.seen = Some(text.clone());
    let file = file();
    let _ = std::fs::create_dir_all(file.parent().expect("the file is in a folder"));
    // Written beside and moved over, so a reader never sees half of it.
    let fresh = file.with_extension("new");
    if std::fs::write(&fresh, &text).is_ok() {
        let _ = std::fs::rename(fresh, file);
    }
    crate::look::apply(cx);
}

/// ⌘+
pub fn bigger(cx: &mut App) {
    change(cx, |s| s.font_size = (s.font_size + 1.).round());
}

/// ⌘−
pub fn smaller(cx: &mut App) {
    change(cx, |s| s.font_size = (s.font_size - 1.).round());
}

/// The families offered in the settings page: a few good ones that are installed, and whatever
/// is in force.
pub fn families(cx: &App, current: &str) -> Vec<String> {
    let installed = cx.text_system().all_font_names();
    let mut out = vec![SYSTEM_FONT.to_string()];
    for family in ["Helvetica Neue", "Avenir Next", "Inter", "Iosevka", "SF Mono", "Menlo", "JetBrains Mono", "Georgia"]
    {
        if installed.iter().any(|f| f == family) {
            out.push(family.to_string());
        }
    }
    if !out.iter().any(|f| f.eq_ignore_ascii_case(current)) {
        out.push(current.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_file_is_read_leniently() {
        let s = Settings::parse(r#"{"theme":"dark","font_family":"Menlo","font_size":40}"#);
        assert_eq!(s, Settings { theme: ThemeChoice::Dark, font_family: "Menlo".into(), font_size: LARGEST, notifications: true, handover_autostart: false, closing_summary: true, weekends: true });
        assert!(Settings::parse(r#"{"handover_autostart":true}"#).handover_autostart);
        assert_eq!(Settings::parse("not json"), Settings::default());
        assert_eq!(Settings::parse(r#"{"theme":"purple"}"#).theme, ThemeChoice::System);
        let back = Settings::parse(&s.to_text());
        assert_eq!(back, s);
        let off = Settings { closing_summary: false, weekends: false, ..Settings::default() };
        assert_eq!(Settings::parse(&off.to_text()), off);
        assert_eq!(Settings::default().family().as_ref(), ".SystemUIFont");
    }
}
