//! The phones, tablets and browsers that may come in, and the code that lets a new one.
//!
//! They are in a file of their own, `<k0 home>/mobile.json`, never in the database, which is copied
//! to k0 Cloud. What a device shows at the door is kept only as its SHA-256: whoever reads the file
//! cannot come in with it.

use std::path::PathBuf;
use std::sync::Mutex;

use k0_core::js;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// How long a code can be used, and how many wrong ones are heard before it is thrown away.
pub const CODE_LASTS: i64 = 5 * 60_000;
pub const WRONG: u32 = 5;

/// No 0, O, 1, I or L: a code is read off one screen and written on another.
const LETTERS: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// `iphone`, `android` or `web`: what it said it was.
    pub kind: String,
    hash: String,
    pub added: i64,
    pub seen: i64,
}

struct Code {
    said: String,
    until: i64,
    wrong: u32,
}

#[derive(Default)]
pub struct Devices {
    code: Mutex<Option<Code>>,
    /// Read once, written at every change.
    list: Mutex<Option<Vec<Device>>>,
}

fn random(n: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; n];
    getrandom::getrandom(&mut bytes).expect("the system gives random numbers");
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(secret: &str) -> String {
    hex(&Sha256::digest(secret.as_bytes()))
}

/// `k0-7q4 xm2` is `7Q4XM2`: how a person writes it does not matter.
fn plain(code: &str) -> String {
    let code: String = code.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase();
    code.strip_prefix("K0").unwrap_or(&code).to_string()
}

impl Devices {
    fn with<T>(&self, file: &PathBuf, f: impl FnOnce(&mut Vec<Device>) -> T) -> T {
        let mut list = self.list.lock().unwrap();
        f(list.get_or_insert_with(|| read(file)))
    }

    /// A new code, in place of the one there was: `K0-7Q4-XM2`.
    pub fn new_code(&self, now: i64) -> (String, i64) {
        // 31 letters: the bytes over the last whole multiple are thrown away, so each is as likely.
        let mut letters = String::new();
        while letters.len() < 6 {
            letters.extend(
                random(16).into_iter().filter(|b| *b < 248).map(|b| LETTERS[b as usize % LETTERS.len()] as char),
            );
        }
        letters.truncate(6);
        let until = now + CODE_LASTS;
        *self.code.lock().unwrap() = Some(Code { said: letters.clone(), until, wrong: 0 });
        (format!("K0-{}-{}", &letters[..3], &letters[3..]), until)
    }

    /// Lets a device in with the code: what it has to show from then on. A code is good once.
    pub fn pair(&self, file: &PathBuf, code: &str, name: &str, kind: &str, now: i64) -> Result<(String, Device), String> {
        {
            let mut held = self.code.lock().unwrap();
            let Some(wanted) = held.as_mut().filter(|c| now < c.until) else {
                *held = None;
                return Err("That code is no longer good. Ask for a new one on the Mac.".into());
            };
            if plain(code) != wanted.said {
                wanted.wrong += 1;
                if wanted.wrong >= WRONG {
                    *held = None;
                    return Err("Too many wrong codes. Ask for a new one on the Mac.".into());
                }
                return Err("That is not the code on the Mac.".into());
            }
            *held = None;
        }
        let secret = hex(&random(32));
        let clean: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
        let device = Device {
            id: hex(&random(8)),
            name: if clean.trim().is_empty() { "A device".into() } else { clean.trim().to_string() },
            kind: if matches!(kind, "iphone" | "android" | "web") { kind.into() } else { "web".into() },
            hash: hash(&secret),
            added: now,
            seen: now,
        };
        self.with(file, |list| {
            list.push(device.clone());
            write(file, list)
        })?;
        Ok((secret, device))
    }

    /// Whose secret this is. `None` for one never let in, or let in no longer.
    pub fn of(&self, file: &PathBuf, secret: &str, now: i64) -> Option<Device> {
        if secret.is_empty() {
            return None;
        }
        let shown = hash(secret);
        self.with(file, |list| {
            let device = list.iter_mut().find(|d| d.hash == shown)?;
            // Kept to the minute: the file is not written at every request.
            if now - device.seen > 60_000 {
                device.seen = now;
                let found = device.clone();
                let _ = write(file, list);
                return Some(found);
            }
            Some(device.clone())
        })
    }

    pub fn still_in(&self, file: &PathBuf, id: &str) -> bool {
        self.with(file, |list| list.iter().any(|d| d.id == id))
    }

    pub fn forget(&self, file: &PathBuf, id: &str) -> bool {
        self.with(file, |list| {
            let before = list.len();
            list.retain(|d| d.id != id);
            list.len() != before && write(file, list).is_ok()
        })
    }

    pub fn list(&self, file: &PathBuf) -> Vec<Value> {
        self.with(file, |list| {
            list.iter()
                .map(|d| json!({"id": d.id, "name": d.name, "kind": d.kind, "added": d.added, "seen": d.seen}))
                .collect()
        })
    }
}

fn read(file: &PathBuf) -> Vec<Device> {
    let said = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    said.iter()
        .flat_map(|v| v["devices"].as_array().into_iter().flatten())
        .map(|d| Device {
            id: text(&d["id"]),
            name: text(&d["name"]),
            kind: text(&d["kind"]),
            hash: text(&d["hash"]),
            added: d["added"].as_i64().unwrap_or(0),
            seen: d["seen"].as_i64().unwrap_or(0),
        })
        .filter(|d| !d.id.is_empty() && d.hash.len() == 64)
        .collect()
}

fn write(file: &PathBuf, list: &[Device]) -> Result<(), String> {
    let devices: Vec<Value> = list
        .iter()
        .map(|d| json!({"id": d.id, "name": d.name, "kind": d.kind, "hash": d.hash, "added": d.added, "seen": d.seen}))
        .collect();
    let text = js::stringify_pretty(&json!({"devices": devices}), 2) + "\n";
    let new = file.with_extension("json.new");
    let done = (|| {
        std::fs::write(&new, text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&new, file)
    })();
    done.map_err(|e: std::io::Error| format!("k0 could not keep the list of devices: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> PathBuf {
        crate::testing::temp_dir(name).join("mobile.json")
    }

    #[test]
    fn a_code_lets_one_device_in_once() {
        let (devices, file) = (Devices::default(), file("pair"));
        let (code, _) = devices.new_code(0);
        assert!(devices.pair(&file, "K0-AAA-AAA", "x", "web", 1).is_err());
        let (secret, device) = devices.pair(&file, &code.to_lowercase().replace('-', " "), "iPhone", "iphone", 2).unwrap();
        assert_eq!(devices.of(&file, &secret, 3).unwrap().id, device.id);
        assert!(devices.pair(&file, &code, "again", "web", 4).is_err(), "a code is good once");
        let kept = std::fs::read_to_string(&file).unwrap();
        assert!(!kept.contains(&secret), "what the device shows is not in the file");
        // Another k0, started later, still knows it.
        assert!(Devices::default().of(&file, &secret, 5).is_some());
        assert!(devices.forget(&file, &device.id));
        assert!(devices.of(&file, &secret, 6).is_none());
        assert!(!devices.still_in(&file, &device.id));
    }

    #[test]
    fn a_code_does_not_last_and_cannot_be_guessed_at() {
        let (devices, file) = (Devices::default(), file("guess"));
        let (code, until) = devices.new_code(0);
        assert!(devices.pair(&file, &code, "late", "web", until).is_err());
        let (code, _) = devices.new_code(0);
        for _ in 0..WRONG {
            assert!(devices.pair(&file, "222222", "guess", "web", 1).is_err());
        }
        assert!(devices.pair(&file, &code, "right, too late", "web", 1).is_err());
        assert!(devices.of(&file, "", 1).is_none());
    }
}
