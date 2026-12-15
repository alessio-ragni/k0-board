//! The week's allowance, day by day: how much of it each day took, and what is left.
//!
//! Claude Code says how full the week is with every answer, and only as of now. k0 writes each
//! reading down in `<k0 home>/usage/limits.jsonl` — the file k0's server has always read, one line
//! for each — and asks the server for them back (`GET /api/usage`). What a day took is how far the
//! reading rose in it. Where nothing was written, the rise is shared out among the days it may
//! have happened in by how much Claude worked in each, and those days are marked as estimates.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use k0_engine::conversation::Limits;
use serde_json::{Value, json};

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;

/// An even day: more than this and the week ends before its days do.
pub const FAIR: f64 = 100. / 7.;

/// Two readings this close belong to the day of the later one, midnight between them or not.
const CLOSE: i64 = 3 * HOUR;

/// The same reading is written again only after this long.
const AGAIN: i64 = 5 * 60;

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// How full the week was at a moment, from 0 to 100, and when that week ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub at: i64,
    pub pct: f64,
    pub resets: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    Past,
    Today,
    Ahead,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    /// `Mon`, `Tue`, …
    pub name: &'static str,
    pub when: When,
    /// Of the whole week, from 0 to 100.
    pub pct: f64,
    /// Worked out from how much Claude did, not read.
    pub guessed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Week {
    pub days: Vec<Day>,
    /// How much is gone, from 0 to 100; nothing until Claude says so for the first time this week.
    pub used: Option<f64>,
    pub resets: i64,
}

impl Week {
    /// How much is left for each day from now to the reset; nothing on the last day.
    pub fn a_day(&self, now: i64) -> Option<f64> {
        let days = (self.resets - now) as f64 / DAY as f64;
        Some((100. - self.used?).max(0.) / days).filter(|_| days > 1.)
    }

    /// `Resets Sunday 20:00`.
    pub fn reset_said(&self, offset: impl Fn(i64) -> i64) -> String {
        const FULL: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
        let local = self.resets + offset(self.resets);
        let minutes = local.rem_euclid(DAY) / 60;
        format!("Resets {} {:02}:{:02}", FULL[weekday(local)], minutes / 60, minutes % 60)
    }
}

/// Monday is 0. 1 January 1970 was a Thursday.
fn weekday(local: i64) -> usize {
    (local.div_euclid(DAY) + 3).rem_euclid(7) as usize
}

/// The week's seven days, as (start, end): cut at every midnight here. A week that does not begin
/// at midnight touches eight days: the shorter of its two ends goes with the day beside it.
fn slices(start: i64, end: i64, offset: &impl Fn(i64) -> i64) -> Vec<(i64, i64)> {
    let mut cuts = vec![start];
    let first = (start + offset(start)).div_euclid(DAY);
    for day in first + 1..first + 9 {
        // The offset in force at that midnight, not at the start of the week.
        let guess = day * DAY - offset(start);
        let midnight = day * DAY - offset(guess);
        if midnight > start && midnight < end {
            cuts.push(midnight);
        }
    }
    cuts.push(end);
    let mut out: Vec<(i64, i64)> = cuts.windows(2).map(|w| (w[0], w[1])).collect();
    if out.len() > 7 {
        let (head, tail) = (out[0], out[out.len() - 1]);
        if head.1 - head.0 <= tail.1 - tail.0 {
            out.remove(0);
            out[0].0 = head.0;
        } else {
            out.pop();
            out.last_mut().expect("seven days").1 = tail.1;
        }
    }
    out
}

/// The week `now` is in, from the last reset known, whenever that was.
fn ends(readings: &[Reading], now: i64) -> Option<i64> {
    let last = readings.iter().map(|r| r.resets).max()?;
    Some(if last > now { last } else { last + ((now - last) / WEEK + 1) * WEEK })
}

/// The week day by day. `work` says how much Claude did between two moments: it is asked only
/// where the readings leave a hole.
pub fn week(readings: &[Reading], now: i64, offset: &impl Fn(i64) -> i64, work: &mut impl FnMut(i64, i64) -> f64) -> Option<Week> {
    let end = ends(readings, now)?;
    let start = end - WEEK;
    let days = slices(start, end, offset);
    let mut took = vec![(0f64, false); days.len()];
    let mut mine: Vec<Reading> = readings.iter().copied().filter(|r| (r.resets - end).abs() < HOUR && r.at >= start && r.at <= now).collect();
    mine.sort_by_key(|r| r.at);
    let used = (!mine.is_empty()).then(|| mine.iter().map(|r| r.pct).fold(0., f64::max));
    let day_of = |at: i64| days.iter().position(|d| at < d.1).unwrap_or(days.len() - 1);
    let (mut at, mut pct) = (start, 0f64);
    for r in mine {
        // A session left alone goes on saying what it heard last: an old, lower reading. What is
        // gone never comes back within a week, so it is passed over, and is no sign of the time.
        if r.pct < pct {
            continue;
        }
        let rise = r.pct - pct;
        let (from, to) = (day_of(at), day_of(r.at));
        if rise > 0. && (from == to || r.at - at <= CLOSE) {
            took[to].0 += rise;
        } else if rise > 0. {
            let parts: Vec<(i64, i64)> = (from..=to).map(|d| (at.max(days[d].0), r.at.min(days[d].1))).collect();
            let mut weights: Vec<f64> = parts.iter().map(|p| work(p.0, p.1)).collect();
            if weights.iter().sum::<f64>() <= 0. {
                weights = parts.iter().map(|p| (p.1 - p.0) as f64).collect();
            }
            let all: f64 = weights.iter().sum();
            for (d, w) in (from..=to).zip(weights) {
                took[d].0 += rise * w / all;
                took[d].1 = true;
            }
        }
        (at, pct) = (r.at, r.pct);
    }
    const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let today = day_of(now);
    let days = days
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let middle = (d.0 + d.1) / 2;
            Day {
                name: NAMES[weekday(middle + offset(middle))],
                when: match i.cmp(&today) {
                    std::cmp::Ordering::Less => When::Past,
                    std::cmp::Ordering::Equal => When::Today,
                    std::cmp::Ordering::Greater => When::Ahead,
                },
                pct: took[i].0,
                guessed: took[i].1,
            }
        })
        .collect();
    Some(Week { days, used, resets: end })
}

/// The readings in an answer of `/api/usage`, of the account heard last.
fn readings(answer: &Value) -> Vec<Reading> {
    let of = |account: &Value| -> Vec<Reading> {
        account["samples"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                Some(Reading { at: (s["at"].as_f64()? / 1000.) as i64, pct: s["week"].as_f64()?, resets: s["week_resets"].as_f64()? as i64 })
            })
            .collect()
    };
    let last = |l: &Vec<Reading>| l.iter().map(|r| r.at).max().unwrap_or(0);
    answer["limits"].as_array().into_iter().flatten().map(of).max_by_key(last).unwrap_or_default()
}

/// How much Claude did, in an answer of `/api/usage`: its tokens, each kind for what it weighs
/// (what is read from the cache is light, what is written is heavy).
fn weight(answer: &Value) -> f64 {
    let n = |k: &str| answer["totals"][k].as_f64().unwrap_or(0.);
    n("input") * 5. + n("output") * 25. + n("cache_read") * 0.5 + n("write") * 6.25
}

/// The last reading any session in this window heard.
static HEARD: Mutex<Option<Reading>> = Mutex::new(None);
/// The last reading written down.
static WRITTEN: Mutex<Option<Reading>> = Mutex::new(None);
/// The last answer, when it was asked for, and the port it came from.
static READ: Mutex<Option<(i64, u16, Week)>> = Mutex::new(None);

/// The week as k0 knows it. Every session's panel asks; k0 is asked once a minute.
pub fn read() -> Result<Week, String> {
    let mut kept = READ.lock().unwrap_or_else(|e| e.into_inner());
    let (now, port) = (now(), crate::serving::port());
    let heard = *HEARD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, from, week)) = kept.as_ref()
        && now - at < 55
        && *from == port
        && heard.is_none_or(|h| h.at <= *at)
    {
        return Ok(week.clone());
    }
    let client = k0_board_view::api::Client { port };
    let ask = |from: i64, to: i64| client.call("GET", &format!("/api/usage?from={}&to={}", from * 1000, to * 1000), None).map_err(|e| e.said);
    let mut known = readings(&ask(now - WEEK, now + 1)?);
    known.extend(heard);
    let mut work = |from: i64, to: i64| ask(from, to).map_or(0., |a| weight(&a));
    let week = week(&known, now, &crate::pages::offset_at, &mut work).ok_or("Claude has not said how full the week is yet.")?;
    *kept = Some((now, port, week.clone()));
    Ok(week)
}

/// Claude has said how full the week is. `keep` writes it down: k0 does, k0 Dev only listens.
/// True when it is not what was known already.
pub fn heard(limits: &Limits, session: &str, model: &str, keep: bool) -> bool {
    let reading = Reading { at: now(), pct: limits.week.0 * 100., resets: limits.week.1 };
    let before = HEARD.lock().unwrap_or_else(|e| e.into_inner()).replace(reading);
    let news = before.is_none_or(|b| b.pct != reading.pct || b.resets != reading.resets);
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if !keep || !worth_writing(*written, reading) {
        return news;
    }
    *written = Some(reading);
    let (limits, session, model) = (limits.clone(), session.to_string(), model.to_string());
    std::thread::spawn(move || {
        let home = k0_engine::launch::home();
        let account = std::fs::read(home.join(".claude.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
        if let Some(line) = line(&limits, reading.at, &session, &model, &account["oauthAccount"]) {
            let _ = append(&k0_home(&home).join("usage/limits.jsonl"), &line);
        }
    });
    news
}

fn worth_writing(before: Option<Reading>, now: Reading) -> bool {
    before.is_none_or(|b| b.pct != now.pct || b.resets != now.resets || now.at - b.at >= AGAIN)
}

fn k0_home(home: &Path) -> PathBuf {
    std::env::var_os("K0_HOME").filter(|h| !h.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".k0"))
}

/// One line of `limits.jsonl`, as the server reads it. Without an account it would be nobody's.
fn line(limits: &Limits, at: i64, session: &str, model: &str, account: &Value) -> Option<Value> {
    account["accountUuid"].as_str()?;
    let window = |w: (f64, i64)| json!({ "pct": (w.0 * 10_000.).round() / 100., "resets_at": w.1 });
    Some(json!({
        "at": at * 1000,
        "session_id": session,
        "account": {
            "uuid": account["accountUuid"],
            "email": account["emailAddress"],
            "org_type": account["organizationType"],
            "tier": account["organizationRateLimitTier"],
        },
        "model": model,
        "five_hour": limits.five_hours.map(window),
        "seven_day": window(limits.week),
    }))
}

fn append(file: &Path, line: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(file.parent().expect("the file is in a folder"))?;
    // One write for the whole line: another session's never lands in the middle of it.
    std::fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(format!("{line}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sunday 13 December 2026, 20:00 in Rome.
    const SUNDAY: i64 = 1_797_188_400;
    const ROME: i64 = HOUR;

    fn at(pct: f64, at: i64, resets: i64) -> Reading {
        Reading { at, pct, resets }
    }

    fn idle(_: i64, _: i64) -> f64 {
        0.
    }

    fn names(w: &Week) -> String {
        w.days.iter().map(|d| d.name).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_week_is_seven_days_wherever_it_begins() {
        let end = SUNDAY + WEEK;
        let w = week(&[at(7., SUNDAY + 2 * DAY, end)], SUNDAY + 2 * DAY, &|_| ROME, &mut idle).unwrap();
        assert_eq!(names(&w), "Mon Tue Wed Thu Fri Sat Sun", "Sunday evening goes with Monday");
        assert_eq!(w.reset_said(|_| ROME), "Resets Sunday 20:00");
        // From a Wednesday at noon, and from a Monday at midnight.
        let noon = SUNDAY + 2 * DAY + 16 * HOUR;
        let w = week(&[at(1., noon + HOUR, noon + WEEK)], noon + HOUR, &|_| ROME, &mut idle).unwrap();
        assert_eq!((w.days.len(), w.reset_said(|_| ROME).as_str()), (7, "Resets Wednesday 12:00"));
        let midnight = SUNDAY + 4 * HOUR;
        let w = week(&[at(1., midnight + HOUR, midnight + WEEK)], midnight + HOUR, &|_| ROME, &mut idle).unwrap();
        assert_eq!(names(&w), "Mon Tue Wed Thu Fri Sat Sun");
    }

    #[test]
    fn the_clock_going_back_leaves_seven_days() {
        // Rome, the week that ends on Sunday 25 October 2026 at 20:00: an hour longer that night.
        let change = 1_792_890_000;
        let offset = move |t: i64| if t < change { 2 * HOUR } else { HOUR };
        let end = change + 18 * HOUR;
        let cut = slices(end - WEEK, end, &offset);
        assert_eq!(cut.len(), 7);
        assert!(cut.windows(2).all(|w| w[0].1 == w[1].0 && (w[1].0 + offset(w[1].0)).rem_euclid(DAY) == 0), "cut at midnight: {cut:?}");
    }

    #[test]
    fn a_day_took_what_the_reading_rose() {
        let end = SUNDAY + WEEK;
        let monday = SUNDAY + 14 * HOUR;
        let readings = [
            at(1., SUNDAY + HOUR, end),
            at(10., monday, end),
            at(20., monday + 8 * HOUR, end),
            // A session asleep since the morning, saying what it knew then.
            at(10., monday + 9 * HOUR, end),
            at(20., monday + 20 * HOUR, end),
            at(25., monday + 24 * HOUR, end),
            // Another week's: not this one's.
            at(42., monday + 24 * HOUR, SUNDAY),
        ];
        let w = week(&readings, monday + 25 * HOUR, &|_| ROME, &mut |_, _| panic!("no holes to fill")).unwrap();
        let got: Vec<_> = w.days.iter().take(3).map(|d| (d.pct, d.guessed, d.when)).collect();
        assert_eq!(got, [(20., false, When::Past), (5., false, When::Today), (0., false, When::Ahead)]);
        assert_eq!(w.used, Some(25.));
        assert!(w.days[0].pct > FAIR && w.days[1].pct < FAIR);
    }

    #[test]
    fn a_hole_is_shared_by_the_work_done_in_it() {
        let end = SUNDAY + WEEK;
        let tuesday = SUNDAY + 40 * HOUR;
        let mut work = |from: i64, _: i64| if from == SUNDAY { 3. } else { 1. };
        let w = week(&[at(8., tuesday, end)], tuesday, &|_| ROME, &mut work).unwrap();
        assert_eq!((w.days[0].pct, w.days[1].pct), (6., 2.));
        assert!(w.days[0].guessed && w.days[1].guessed && !w.days[2].guessed);
        // With no work written down either, by the hours.
        let w = week(&[at(8., tuesday, end)], tuesday, &|_| ROME, &mut idle).unwrap();
        assert!((w.days.iter().map(|d| d.pct).sum::<f64>() - 8.).abs() < 1e-9);
    }

    #[test]
    fn a_week_nobody_has_spoken_of_yet() {
        // The last reading is three days before the reset; it is two days after it now.
        let now = SUNDAY + 2 * DAY;
        let w = week(&[at(42., SUNDAY - 3 * DAY, SUNDAY)], now, &|_| ROME, &mut idle).unwrap();
        assert_eq!((w.used, w.resets), (None, SUNDAY + WEEK));
        assert_eq!(w.a_day(now), None);
        assert_eq!(week(&[], now, &|_| ROME, &mut idle), None);
    }

    #[test]
    fn what_is_left_is_for_the_days_left() {
        let week = |used| Week { days: vec![], used: Some(used), resets: SUNDAY };
        assert_eq!(week(50.).a_day(SUNDAY - 5 * DAY), Some(10.));
        assert_eq!(week(104.).a_day(SUNDAY - 5 * DAY), Some(0.));
        assert_eq!(week(50.).a_day(SUNDAY - HOUR), None);
    }

    #[test]
    fn written_as_the_server_reads_it() {
        let limits = Limits { week: (0.0712, SUNDAY), five_hours: None };
        assert_eq!(line(&limits, 5, "s", "m", &Value::Null), None);
        let said = line(&limits, 5, "s", "m", &json!({ "accountUuid": "a", "emailAddress": "e" })).unwrap();
        assert_eq!((said["at"].as_i64(), said["account"]["uuid"].as_str()), (Some(5000), Some("a")));
        assert_eq!(said["seven_day"], json!({ "pct": 7.12, "resets_at": SUNDAY }));
        let one = at(7., 0, SUNDAY);
        assert!(worth_writing(None, one) && worth_writing(Some(one), at(8., 1, SUNDAY)));
        assert!(!worth_writing(Some(one), at(7., 60, SUNDAY)) && worth_writing(Some(one), at(7., AGAIN, SUNDAY)));
    }
}
