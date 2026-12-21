//! On Windows a program started from a window flashes a console of its own unless it is told not to,
//! and k0 starts some every few seconds. Every place that starts one says so (`launch::quiet`), or
//! says, in the lines before it, that it is only for the Mac.

use std::path::{Path, PathBuf};

fn rust(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let path = e.path();
        if path.is_dir() {
            rust(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") && !path.ends_with("tests.rs") && !path.ends_with("app/src/terminal.rs") {
            // `terminal.rs` opens a terminal on purpose.
            out.push(path);
        }
    }
}

#[test]
fn nothing_flashes_on_windows() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for dir in ["app/src", "board/src", "core/src", "engine/src", "server/src"] {
        rust(&root.join(dir), &mut files);
    }
    assert!(files.len() > 50, "the sources are there");
    let mut loud = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
        let text = text.split("#[cfg(test)]\nmod tests").next().unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (at, _) in lines.iter().enumerate().filter(|(_, l)| l.contains("Command::new(") && !l.trim_start().starts_with("//")) {
            let after = lines[at..lines.len().min(at + 26)].join("\n");
            let before = lines[at.saturating_sub(3)..at].join("\n");
            let quiet = after.contains("quiet(&mut") || after.contains("creation_flags(");
            if !quiet && !before.contains("Mac only") {
                loud.push(format!("{}:{}", file.strip_prefix(root).unwrap().display(), at + 1));
            }
        }
    }
    assert!(loud.is_empty(), "started without `launch::quiet`, or a line saying “Mac only”: {loud:#?}");
}
