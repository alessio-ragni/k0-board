//! Cmd+V of an image into a session still in Terminal.
//!
//! Terminal swallows Cmd+V with an image on the clipboard, and an image would not go through a
//! terminal anyway. So, **while Terminal is in front**, an image on the clipboard is saved to a
//! file and its path put in its place: an ordinary Cmd+V pastes the path, and Claude Code
//! attaches it as `[Image #1]`. Leave Terminal and the image goes back exactly as copied. No
//! permission needed: this works on the clipboard, not on the keystroke.
//!
//! Ported from `ImagePaste` in `menubar/K0MenuBar.swift`. Behind a setting: the app calls
//! [`ImagePaste::tick`] every 0.3 s and [`sweep`] every ten minutes only when it is on. What is
//! tracked is what is on the clipboard NOW (image, its path, or the image put back), not whether
//! a swap ever happened — so the path goes on every time you come back into Terminal.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The clipboard, as far as this needs it. [`crate::macos`] implements it on NSPasteboard.
pub trait Pasteboard {
    /// Changes every time anybody writes to the clipboard.
    fn change_count(&self) -> i64;
    /// The image as PNG — only when it holds an image and NO text (text means an ordinary paste,
    /// which must not be touched).
    fn image_png(&self) -> Option<Vec<u8>>;
    /// Replaces the contents; returns the new change count.
    fn set_string(&mut self, s: &str) -> i64;
    fn set_png(&mut self, png: &[u8]) -> i64;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holding {
    Original,
    Path,
    Restored,
}

/// Where the images go: `<k0 home>/cache/images`.
pub fn folder(k0_home: &Path) -> PathBuf {
    k0_home.join("cache/images")
}

/// `clipboard-<launch>-<n>.png`: one file per copy, never reusing a name a session may still be
/// holding from an earlier launch.
pub fn file_name(launch: u64, n: u32) -> String {
    format!("clipboard-{launch}-{n}.png")
}

#[derive(Debug)]
pub struct ImagePaste {
    folder: PathBuf,
    launch: u64,
    image: Option<Vec<u8>>,
    file: Option<PathBuf>,
    holding: Holding,
    our_change: i64,
    counter: u32,
}

impl ImagePaste {
    /// `launch`: any number unique to this run of the app (seconds since the epoch will do).
    pub fn new(folder: PathBuf, launch: u64) -> ImagePaste {
        ImagePaste { folder, launch, image: None, file: None, holding: Holding::Original, our_change: -1, counter: 0 }
    }

    /// One look. `write` saves the PNG to the path and says whether it worked.
    pub fn tick(
        &mut self,
        pb: &mut impl Pasteboard,
        terminal_in_front: bool,
        mut write: impl FnMut(&Path, &[u8]) -> bool,
    ) {
        // Changed at somebody else's hand: read what is on it now.
        if pb.change_count() != self.our_change {
            self.image = pb.image_png();
            self.file = None;
            self.holding = Holding::Original;
            self.our_change = -1;
        }
        let Some(png) = &self.image else { return };

        if terminal_in_front && self.holding != Holding::Path {
            // The file is written once per copy: every session pasted into gets the same one.
            if self.file.is_none() {
                self.counter += 1;
                let fresh = self.folder.join(file_name(self.launch, self.counter));
                if !write(&fresh, png) {
                    return;
                }
                self.file = Some(fresh);
            }
            let path = self.file.as_ref().expect("just set").to_string_lossy().into_owned();
            self.our_change = pb.set_string(&path);
            self.holding = Holding::Path;
        } else if !terminal_in_front && self.holding == Holding::Path {
            // Left Terminal: the image goes back where it was, once.
            self.our_change = pb.set_png(png);
            self.holding = Holding::Restored;
        }
    }
}

/// How long an image is worth keeping, and how much of them there may be at once: past the
/// ceiling the oldest go first.
pub const KEEP_FOR: Duration = Duration::from_secs(86_400);
pub const KEEP_UNDER: u64 = 200 * 1024 * 1024;

/// Which files to delete, given `(path, modified, size)` for each.
pub fn to_remove(files: &[(PathBuf, SystemTime, u64)], now: SystemTime) -> Vec<PathBuf> {
    let cutoff = now.checked_sub(KEEP_FOR).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut gone = Vec::new();
    let mut kept: Vec<&(PathBuf, SystemTime, u64)> = Vec::new();
    for f in files {
        if f.1 < cutoff { gone.push(f.0.clone()) } else { kept.push(f) }
    }
    let mut total: u64 = kept.iter().map(|f| f.2).sum();
    if total > KEEP_UNDER {
        kept.sort_by_key(|f| f.1);
        for f in kept {
            if total <= KEEP_UNDER {
                break;
            }
            gone.push(f.0.clone());
            total -= f.2;
        }
    }
    gone
}

/// Yesterday's images are of no use to anybody, and neither is a gigabyte of today's.
pub fn sweep(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let files: Vec<(PathBuf, SystemTime, u64)> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (e.path(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()))
        })
        .collect();
    for f in to_remove(&files, SystemTime::now()) {
        let _ = std::fs::remove_file(f);
    }
}

/// Creates the folder and writes one image; what [`ImagePaste::tick`] is normally given.
pub fn write_file(path: &Path, png: &[u8]) -> bool {
    path.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(path, png).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        count: i64,
        png: Option<Vec<u8>>,
        text: Option<String>,
    }

    impl Fake {
        fn copy_image(&mut self, png: &[u8]) {
            self.count += 1;
            self.png = Some(png.to_vec());
            self.text = None;
        }
        fn copy_text(&mut self, s: &str) {
            self.count += 1;
            self.png = None;
            self.text = Some(s.into());
        }
    }

    impl Pasteboard for Fake {
        fn change_count(&self) -> i64 {
            self.count
        }
        fn image_png(&self) -> Option<Vec<u8>> {
            if self.text.is_some() { None } else { self.png.clone() }
        }
        fn set_string(&mut self, s: &str) -> i64 {
            self.copy_text(s);
            self.count
        }
        fn set_png(&mut self, png: &[u8]) -> i64 {
            self.copy_image(png);
            self.count
        }
    }

    fn paste() -> (ImagePaste, Fake, Vec<PathBuf>) {
        (ImagePaste::new(PathBuf::from("/k/cache/images"), 7), Fake::default(), Vec::new())
    }

    #[test]
    fn names_and_folder() {
        assert_eq!(file_name(1700000000, 3), "clipboard-1700000000-3.png");
        assert_eq!(folder(Path::new("/Users/me/.k0")), PathBuf::from("/Users/me/.k0/cache/images"));
    }

    #[test]
    fn path_in_terminal_image_back_outside() {
        let (mut p, mut pb, mut written) = paste();
        pb.copy_image(b"PNG1");
        p.tick(&mut pb, false, |_, _| unreachable!());
        assert_eq!(pb.png.as_deref(), Some(&b"PNG1"[..]));

        p.tick(&mut pb, true, |f, _| {
            written.push(f.to_path_buf());
            true
        });
        assert_eq!(pb.text.as_deref(), Some("/k/cache/images/clipboard-7-1.png"));
        // Staying in Terminal changes nothing.
        let n = pb.count;
        p.tick(&mut pb, true, |_, _| unreachable!());
        assert_eq!(pb.count, n);

        p.tick(&mut pb, false, |_, _| unreachable!());
        assert_eq!(pb.png.as_deref(), Some(&b"PNG1"[..]));
        assert_eq!(pb.text, None);
        // Outside, it is put back once, not on every tick.
        let n = pb.count;
        p.tick(&mut pb, false, |_, _| unreachable!());
        assert_eq!(pb.count, n);

        // Back into Terminal: the path again, the same file, not written twice.
        p.tick(&mut pb, true, |_, _| unreachable!());
        assert_eq!(pb.text.as_deref(), Some("/k/cache/images/clipboard-7-1.png"));
        assert_eq!(written.len(), 1);
    }

    #[test]
    fn a_new_copy_is_a_new_file() {
        let (mut p, mut pb, _) = paste();
        pb.copy_image(b"A");
        p.tick(&mut pb, true, |_, _| true);
        pb.copy_image(b"B");
        let mut got = Vec::new();
        p.tick(&mut pb, true, |f, png| {
            got.push((f.to_path_buf(), png.to_vec()));
            true
        });
        assert_eq!(got, [(PathBuf::from("/k/cache/images/clipboard-7-2.png"), b"B".to_vec())]);
    }

    #[test]
    fn text_is_never_touched() {
        let (mut p, mut pb, _) = paste();
        pb.copy_text("hello");
        p.tick(&mut pb, true, |_, _| unreachable!());
        assert_eq!(pb.text.as_deref(), Some("hello"));
        assert_eq!(pb.count, 1);
    }

    #[test]
    fn a_failed_write_leaves_the_image() {
        let (mut p, mut pb, _) = paste();
        pb.copy_image(b"A");
        p.tick(&mut pb, true, |_, _| false);
        assert_eq!(pb.png.as_deref(), Some(&b"A"[..]));
        assert_eq!(pb.text, None);
    }

    #[test]
    fn sweeps_old_then_oldest_over_the_ceiling() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10 * 86_400);
        let ago = |s: u64| now - Duration::from_secs(s);
        let mb = 1024 * 1024;
        let files = vec![
            (PathBuf::from("old"), ago(86_401), 1),
            (PathBuf::from("a"), ago(300), 120 * mb),
            (PathBuf::from("b"), ago(200), 60 * mb),
            (PathBuf::from("c"), ago(100), 60 * mb),
        ];
        assert_eq!(to_remove(&files, now), [PathBuf::from("old"), PathBuf::from("a")]);
        let small = vec![(PathBuf::from("x"), ago(5), 10)];
        assert!(to_remove(&small, now).is_empty());
    }

    #[test]
    fn sweep_on_disk() {
        let dir = std::env::temp_dir().join(format!("k0-mac-sweep-{}", std::process::id()));
        assert!(write_file(&dir.join(file_name(1, 1)), b"png"));
        sweep(&dir);
        assert!(dir.join(file_name(1, 1)).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
