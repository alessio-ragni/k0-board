//! `platform/darwin/power.js`: keeping a Mac awake — `caffeinate` for idle sleep, and the system
//! flag `SleepDisabled` (through `sudo -n pmset`, the one command the installer's sudoers rule
//! grants) for the sleep the lid forces.
//!
//! Every process goes through `app.run`. The `caffeinate` child is kept in `app.svc.mode`, with
//! the level it was started for. Off macOS each function answers like the `unsupported` adapter.

use crate::App;
use crate::services::run::{self, Cmd, SIGTERM, SpawnOpts};
use serde_json::{Value, json};
use std::time::Duration;

const MAC: bool = cfg!(target_os = "macos");

/// `capabilities` of power.js, or `NO_CAPABILITIES.power`.
pub fn capabilities(_app: &App) -> Value {
    let on = MAC;
    json!({"keepAwake": on, "keepDisplayAwake": on, "lidSleep": on, "battery": on})
}

fn sudo() -> String {
    run::which("sudo", &["/usr/bin/sudo"]).unwrap_or_else(|| "sudo".into())
}
fn pmset() -> String {
    run::which("pmset", &["/usr/bin/pmset"]).unwrap_or_else(|| "pmset".into())
}
fn caffeinate() -> String {
    run::which("caffeinate", &["/usr/bin/caffeinate"]).unwrap_or_else(|| "caffeinate".into())
}

/// `FLAGS`: `-i` idle sleep, `-m` the disk, `-d` the display.
fn flag(level: &str) -> Option<&'static str> {
    match level {
        "system" => Some("-im"),
        "display" => Some("-dim"),
        _ => None,
    }
}

/// Where the power comes from and how much charge is left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Supply {
    pub on_ac_power: bool,
    pub charge: Option<f64>,
}

impl Default for Supply {
    /// The case that does no harm: plugged in, no threshold to trip.
    fn default() -> Supply {
        Supply { on_ac_power: true, charge: None }
    }
}

/// `parseSleepDisabled(out)`: `SleepDisabled` in `pmset -g`; a missing line is 0.
pub fn parse_sleep_disabled(out: Option<&str>) -> bool {
    for line in out.unwrap_or("").split('\n') {
        let l = line.trim_start();
        let Some(rest) = l.strip_prefix("SleepDisabled") else { continue };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let digits: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        return digits != "0";
    }
    false
}

/// `parseBattery(out)`: from `pmset -g batt`. A desktop has no charge to report.
pub fn parse_battery(out: Option<&str>) -> Supply {
    let text = out.unwrap_or("");
    let lower = text.to_lowercase();
    let mut charge = None;
    let b = text.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if *c == b'%' {
            let start = b[..i].iter().rposition(|x| !x.is_ascii_digit()).map(|p| p + 1).unwrap_or(0);
            if start < i {
                charge = text[start..i].parse::<f64>().ok();
                break;
            }
        }
    }
    Supply { on_ac_power: !lower.contains("battery power"), charge }
}

/// `state()`: the power right now, or plugged in when it cannot be asked.
pub fn state(app: &App) -> Supply {
    if !MAC {
        return Supply::default();
    }
    match app.run.run(&Cmd::new(pmset()).args(["-g", "batt"])).result() {
        Ok(out) => parse_battery(Some(&out)),
        Err(_) => Supply::default(),
    }
}

/// `inhibit(level)`: the `caffeinate` for this level, remade when the level changes, with
/// `-w <own pid>` so it stops by itself if the server dies.
pub fn inhibit(app: &App, level: Option<&str>) {
    if !MAC {
        return;
    }
    {
        let held = app.svc.mode.caffeinate.lock().unwrap();
        if let Some((child, lvl)) = held.as_ref() {
            // A child that has already exited is not one: `forget` in Node, on its `exit`.
            if Some(lvl.as_str()) == level && child.try_wait().is_none() {
                return;
            }
        }
    }
    release(app);
    let Some(level) = level else { return };
    let Some(f) = flag(level) else { return };
    let cmd = Cmd::new(caffeinate()).args([f, "-w", &std::process::id().to_string()]);
    if let Ok(child) = app.run.spawn(&cmd, &SpawnOpts::default()) {
        *app.svc.mode.caffeinate.lock().unwrap() = Some((child, level.to_string()));
    }
}

/// `release()`: the `caffeinate` stopped (SIGTERM, as `child.kill()` sends).
pub fn release(app: &App) {
    let Some((child, _)) = app.svc.mode.caffeinate.lock().unwrap().take() else { return };
    if child.try_wait().is_none() {
        let _ = app.run.signal(child.pid() as i32, SIGTERM);
    }
}

/// `setLidSleepBlocked(blocked)`: `sudo -n pmset -a disablesleep 1|0`; without the sudo rule it
/// fails at once, and caffeinate carries on alone.
pub fn set_lid_sleep_blocked(app: &App, blocked: bool) {
    if !MAC {
        return;
    }
    let _ = app.run.run(&Cmd::new(sudo()).args(["-n", &pmset(), "-a", "disablesleep", if blocked { "1" } else { "0" }]));
}

/// `lidSleepBlocked()`: read back from `pmset -g`, not remembered.
pub fn lid_sleep_blocked(app: &App) -> bool {
    if !MAC {
        return false;
    }
    match app.run.run(&Cmd::new(pmset()).arg("-g")).result() {
        Ok(out) => parse_sleep_disabled(Some(&out)),
        Err(_) => false,
    }
}

/// `releaseSync()`: the last gesture on the way out — caffeinate stopped and the lid flag put
/// back to 0, waiting at most four seconds.
pub fn release_sync(app: &App) {
    if !MAC {
        return;
    }
    release(app);
    let _ = app.run.run(
        &Cmd::new(sudo()).args(["-n", &pmset(), "-a", "disablesleep", "0"]).timeout(Duration::from_millis(4000)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    // mode.test.mjs — the ban on sleeping.
    const ON: &str = "System-wide power settings:\nCurrently in use:\n standby              1\n SleepDisabled        1\n hibernatemode        3\n sleep                0 (sleep prevented by caffeinate)\n displaysleep         10";
    const OFF: &str = "System-wide power settings:\nCurrently in use:\n standby              1\n hibernatemode        3\n sleep                1 (sleep prevented by caffeinate, powerd)\n displaysleep         10";

    #[test]
    fn the_ban_on_sleeping() {
        assert!(parse_sleep_disabled(Some(ON)), "the ban switched on is visible");
        assert!(!parse_sleep_disabled(Some(OFF)), "off is a line that is not there");
        assert!(!parse_sleep_disabled(Some(" SleepDisabled        0")), "and if it were there, at zero, it would mean the same");
        assert!(parse_sleep_disabled(Some(" SleepDisabled\t\t1")), "written with tabs too");
        assert!(!parse_sleep_disabled(Some("")), "nothing to read: no ban");
        assert!(!parse_sleep_disabled(None), "and nothing at all does not break it");
        assert!(!parse_sleep_disabled(Some(" sleep 1\n displaysleep 10")), "it is not confused by the other lines");
    }

    const MAINS: &str = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=22937699)\t66%; charging; 0:55 remaining present: true";
    const BATTERY: &str = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=22937699)\t66%; discharging; 3:12 remaining present: true";
    const NEARLY_FLAT: &str = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=22937699)\t7%; discharging; 0:14 remaining present: true";
    const DESKTOP: &str = "Now drawing from 'AC Power'";

    #[test]
    fn where_we_are_with_the_power() {
        assert!(parse_battery(Some(MAINS)).on_ac_power, "plugged in");
        assert_eq!(parse_battery(Some(MAINS)).charge, Some(66.0), "and the charge is read all the same");
        assert!(!parse_battery(Some(BATTERY)).on_ac_power, "unplugged");
        assert_eq!(parse_battery(Some(BATTERY)).charge, Some(66.0), "with its charge");
        assert_eq!(parse_battery(Some(NEARLY_FLAT)).charge, Some(7.0), "nearly flat");
        assert!(parse_battery(Some(DESKTOP)).on_ac_power, "a desktop is always on the mains");
        assert_eq!(parse_battery(Some(DESKTOP)).charge, None, "and has no charge to report");
    }
}
