//! `server/mode.js`: Sleep, Away, Nerd, Driving — how awake the machine stays while sessions work,
//! and the route that changes it.
//!
//! Two levers, both in `platform::power`: the idle inhibitor (`caffeinate`) and the lid flag
//! (`SleepDisabled`, root through the sudoers rule). The mode is remembered in `pref`; what the
//! machine is really doing is read back after every change rather than assumed.

use crate::App;
use crate::api::{Res, body_obj, send};
use crate::http::Req;
use crate::services::launcher;
use crate::services::platform::power::{self, Supply};
use crate::services::run::Child;
use k0_core::Db;
use k0_core::js;
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// What `mode.js` keeps at module level.
#[derive(Default)]
pub struct State {
    /// `mode`: the mode in force; empty until `start` or a change, which reads as the default.
    mode: Mutex<String>,
    /// `lidHeld`: the lid block really in force right now.
    lid_held: AtomicBool,
    /// `supply`: the power as it was last looked at.
    supply: Mutex<Supply>,
    /// `stopped`: shutting down; nothing is switched on again.
    stopped: AtomicBool,
    /// One `apply` at a time: two at once would start two `caffeinate`.
    applying: Mutex<()>,
    /// `guard` latched: the loop never waits for it and never stacks two.
    guarding: AtomicBool,
    /// power.js's `child` and `activeLevel`: the `caffeinate` running, and for which level.
    pub(crate) caffeinate: Mutex<Option<(Child, String)>>,
}

/// One mode of `MODES`: the level handed to the platform, whether the lid is covered, whether
/// the text goes large.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mode {
    pub inhibit: Option<&'static str>,
    pub lid: bool,
    pub driving: bool,
}

/// `MODES[m]`.
pub fn modes(m: &str) -> Mode {
    match normalise(m) {
        "sleep" => Mode { inhibit: None, lid: false, driving: false },
        "nerd" => Mode { inhibit: Some("display"), lid: true, driving: false },
        "driving" => Mode { inhibit: Some("display"), lid: true, driving: true },
        _ => Mode { inhibit: Some("system"), lid: true, driving: false },
    }
}

/// `ORDER`: sleepiest to most awake, the order of the buttons.
pub const ORDER: [&str; 4] = ["sleep", "away", "nerd", "driving"];

/// `DEFAULT`.
pub const DEFAULT: &str = "away";

/// `KEY` and `LEGACY_KEYS`.
pub const KEY: &str = "mode";
pub const LEGACY_KEYS: [&str; 2] = ["modo", "caffe"];

/// `THRESHOLD`: below this charge, on battery, the lid is let go.
pub const THRESHOLD: f64 = 15.0;

/// `normalise(m)`: a mode, an old name for one, or the default.
pub fn normalise(m: &str) -> &'static str {
    match m {
        "sleep" | "sonno" => "sleep",
        "away" | "caffe" => "away",
        "nerd" => "nerd",
        "driving" => "driving",
        _ => DEFAULT,
    }
}

/// `normalise(v)` of a JSON value: `String(v)` first, so `undefined` and anything that is not a
/// word fall back to the default.
pub fn normalise_value(v: Option<&Value>) -> &'static str {
    match v {
        None => DEFAULT,
        Some(v) => normalise(&js::to_string(v)),
    }
}

/// `lidWanted({mode, onAcPower, charge, supported})`: the whole rule for the lid.
pub fn lid_wanted(mode: &str, on_ac_power: bool, charge: Option<f64>, supported: bool) -> bool {
    if !supported || !modes(mode).lid {
        return false;
    }
    match charge {
        _ if on_ac_power => true,
        None => true,
        Some(c) => c >= THRESHOLD,
    }
}

fn supported(app: &App) -> bool {
    power::capabilities(app)["lidSleep"] == true
}

/// The mode in memory (`mode` of mode.js).
fn in_force(app: &App) -> &'static str {
    normalise(&app.svc.mode.mode.lock().unwrap())
}

/// `current()`: the mode, read from `pref` (what the board has always answered with).
pub fn current(_app: &App, db: &Db) -> &'static str {
    normalise(&db.get_pref(KEY).ok().flatten().unwrap_or_else(|| DEFAULT.to_string()))
}

/// `lid()`: whether the lid block is really in force.
pub fn lid(app: &App) -> bool {
    app.svc.mode.lid_held.load(Ordering::SeqCst)
}

/// `isDriving()`: whether the text goes large.
pub fn is_driving(app: &App) -> bool {
    modes(in_force(app)).driving
}

/// `reason()` for a mode: why the machine is in the state it is in.
fn reason_of(app: &App, mode: &str) -> &'static str {
    if mode == "sleep" {
        return "sleep";
    }
    if lid(app) {
        return "full";
    }
    if !supported(app) {
        return "unsupported";
    }
    let s = *app.svc.mode.supply.lock().unwrap();
    if !lid_wanted(mode, s.on_ac_power, s.charge, true) {
        return "battery";
    }
    "no-permission"
}

/// `reason()`.
pub fn reason(app: &App, db: &Db) -> &'static str {
    reason_of(app, current(app, db))
}

/// `apply()`: the world brought into line with the mode, then read back.
pub fn apply(app: &App) {
    let st = &app.svc.mode;
    let _one = st.applying.lock().unwrap();
    if st.stopped.load(Ordering::SeqCst) {
        return;
    }
    let mode = in_force(app);
    let supply = power::state(app);
    *st.supply.lock().unwrap() = supply;
    power::inhibit(app, modes(mode).inhibit);
    power::set_lid_sleep_blocked(app, lid_wanted(mode, supply.on_ac_power, supply.charge, supported(app)));
    st.lid_held.store(power::lid_sleep_blocked(app), Ordering::SeqCst);
}

/// `setMode(m)`: remembered, then applied. The database is held only for the write.
pub fn set_mode(app: &App, m: Option<&Value>) -> Result<(), String> {
    let mode = normalise_value(m);
    *app.svc.mode.mode.lock().unwrap() = mode.to_string();
    app.db.lock().unwrap().set_pref(KEY, mode).map_err(|e| e.0)?;
    apply(app);
    Ok(())
}

/// `migrateLegacyPref()`: `caffe` ('1'/'0') and `modo` read once into `mode` and retired.
pub fn migrate_legacy_pref(db: &Db) {
    for legacy in LEGACY_KEYS {
        let Some(value) = db.get_pref(legacy).ok().flatten() else { continue };
        if db.get_pref(KEY).ok().flatten().is_none() {
            let m = match value.as_str() {
                "0" => "sleep",
                "1" => "away",
                v => normalise(v),
            };
            let _ = db.set_pref(KEY, m);
        }
        let _ = db.drop_pref(legacy);
    }
}

/// `start()` and the `applyModeToWindows` that follows it in index.js: the remembered mode put
/// back in force — the levers on a thread of their own, so the server is not held up starting.
pub fn start(app: &App) {
    {
        let db = app.db.lock().unwrap();
        migrate_legacy_pref(&db);
        *app.svc.mode.mode.lock().unwrap() = current(app, &db).to_string();
    }
    let app = app.arc();
    std::thread::spawn(move || {
        apply(&app);
        let windows = launcher::apply_mode_to_windows(&app, &launcher::window_handles(&app));
        if let Some(e) = windows.get("error").filter(|e| js::truthy(e)) {
            eprintln!("k0 — the terminals were left as they were: {}", js::to_string(e));
        }
    });
}

/// `guard()`, once a minute from the watching loop: follow the battery, put a killed inhibitor
/// back. On a thread, latched: the loop does not wait for `pmset`.
pub fn guard(app: &App) {
    let st = &app.svc.mode;
    if st.stopped.load(Ordering::SeqCst) || st.guarding.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.arc();
    std::thread::spawn(move || {
        if !app.stopping.load(Ordering::SeqCst) {
            apply(&app);
        }
        app.svc.mode.guarding.store(false, Ordering::SeqCst);
    });
}

/// `stopNow()`: the last gesture on the way out — nothing left holding the machine awake. The
/// preference is left alone.
pub fn stop_now(app: &App) {
    if app.svc.mode.stopped.swap(true, Ordering::SeqCst) {
        return;
    }
    power::release_sync(app);
    app.svc.mode.lid_held.store(false, Ordering::SeqCst);
}

/// `POST /api/mode`: the mode changed, the open terminals following at once, and the answer says
/// whether the lid is really covered.
pub fn api(app: &App, req: &Req) -> Res {
    let b = body_obj(&req.body()?, "mode")?;
    set_mode(app, b.get("mode"))?;
    let windows = launcher::apply_mode_to_windows(app, &launcher::window_handles(app));
    if let Some(e) = windows.get("error").filter(|e| js::truthy(e)) {
        eprintln!("k0 — the terminals did not follow the mode: {}", js::to_string(e));
    }
    let m = in_force(app);
    send(200, json!({"mode": m, "lid": lid(app), "reason": reason_of(app, m)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    // mode.test.mjs — the four modes.
    #[test]
    fn the_four_modes() {
        assert_eq!(ORDER.join(" "), "sleep away nerd driving", "there are four of them, in order");
        assert_eq!(modes("sleep").inhibit, None, "in sleep nothing is switched on");
        assert!(!modes("sleep").lid, "and the machine is free to sleep");
        assert_eq!(modes("away").inhibit, Some("system"), "away lets the screen sleep");
        assert_eq!(modes("nerd").inhibit, Some("display"), "nerd does not, you are sitting there");
        assert_eq!(modes("driving").inhibit, Some("display"), "and neither does driving");
        let large: Vec<&str> = ORDER.iter().copied().filter(|m| modes(m).driving).collect();
        assert_eq!(large.join(","), "driving", "large type belongs to driving alone");
        let lid: Vec<&str> = ORDER.iter().copied().filter(|m| modes(m).lid).collect();
        assert_eq!(lid.join(","), "away,nerd,driving", "from away up the lid is covered");
        assert!(
            modes("nerd").inhibit == modes("driving").inhibit && modes("nerd").lid == modes("driving").lid,
            "nerd and driving do the same things to the machine"
        );
        assert_eq!(normalise("turbo"), "away", "an invented word falls back to away");
        assert_eq!(normalise_value(None), "away", "and so does nothing at all");
        assert_eq!(normalise("driving"), "driving", "a good one stays as it is");
        assert_eq!(normalise("sonno"), "sleep", "the old Italian name for sleep is understood");
        assert_eq!(normalise("caffe"), "away", "and the old name for away");
    }

    // mode.test.mjs — who decides whether to cover the lid.
    #[test]
    fn who_decides_whether_to_cover_the_lid() {
        let wants = |m: &str, ac: bool, c: Option<f64>| lid_wanted(m, ac, c, true);
        assert!(!wants("sleep", true, Some(100.0)), "in sleep the machine is free to sleep");
        assert!(!wants("sleep", false, Some(90.0)), "and it stays free on a full battery");
        assert!(wants("away", true, Some(30.0)), "away on the mains: it is covered");
        assert!(wants("nerd", true, Some(30.0)), "nerd too");
        assert!(wants("driving", true, Some(30.0)), "driving too");
        assert!(wants("away", false, Some(80.0)), "on battery, but with charge to spare");
        assert!(!wants("away", false, Some(7.0)), "on a nearly flat battery: it lets go");
        assert!(!wants("driving", false, Some(7.0)), "and it lets go in driving as well");
        assert!(wants("nerd", false, Some(THRESHOLD)), "the threshold is inclusive, it does not let go right there");
        assert!(!wants("nerd", false, Some(THRESHOLD - 1.0)), "one point below it does");
        assert!(wants("away", false, None), "with no battery no threshold holds");
        assert!(wants("turbo", true, Some(50.0)), "and an invented word follows away");
        assert!(!lid_wanted("driving", true, Some(100.0), false), "unsupported beats everything");
    }

    // mode.test.mjs — remembering it.
    #[test]
    fn remembering_it() {
        let s = crate::testing::scratch("mode-pref");
        let db = s.app.db.lock().unwrap();
        assert_eq!(db.get_pref(KEY).unwrap().unwrap_or(DEFAULT.into()), "away", "never touched: it starts from away");
        db.set_pref(KEY, "driving").unwrap();
        assert_eq!(db.get_pref(KEY).unwrap().as_deref(), Some("driving"), "driving chosen, driving stays");
        db.set_pref(KEY, "sleep").unwrap();
        let n = db.get("SELECT count(*) n FROM pref WHERE key = ?", &[k0_core::db::bind(&json!(KEY), 0).unwrap()]).unwrap();
        assert_eq!(n.unwrap()["n"], 1, "and changing it does not make duplicate rows");
        assert_eq!(db.get_pref("never-seen").unwrap(), None, "a key that is not there is worth the fallback");
        db.drop_pref(KEY).unwrap();
        assert_eq!(db.get_pref(KEY).unwrap(), None, "and one removed is gone");

        let migrate = |key: &str, old: &str| {
            for k in [KEY, LEGACY_KEYS[0], LEGACY_KEYS[1]] {
                db.drop_pref(k).unwrap();
            }
            db.set_pref(key, old).unwrap();
            migrate_legacy_pref(&db);
            db.get_pref(KEY).unwrap()
        };
        assert_eq!(migrate("caffe", "1").as_deref(), Some("away"), "the old switch, on, becomes away");
        assert_eq!(migrate("caffe", "0").as_deref(), Some("sleep"), "the old switch, off, becomes sleep");
        assert_eq!(migrate("modo", "nerd").as_deref(), Some("nerd"), "the old scale keeps its step");
        assert_eq!(migrate("modo", "sonno").as_deref(), Some("sleep"), "the old scale's Italian name is translated");
        assert_eq!(db.get_pref("modo").unwrap(), None, "and the old keys are retired");
    }
}
