//! Writes down, inside the program, the `k0-*` commands of `skills/`: whoever downloads k0 has no
//! copy of this repository to read them from (`src/shipped.rs`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let hidden = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if hidden {
            continue;
        }
        if path.is_dir() { walk(&path, out) } else { out.push(path) }
    }
}

fn main() {
    let skills = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the repository").join("skills");
    println!("cargo:rerun-if-changed={}", skills.display());
    let mut files = Vec::new();
    walk(&skills, &mut files);
    let mut code = String::from("pub const SKILLS: &[(&str, &str)] = &[\n");
    for file in files {
        let rel = file.strip_prefix(&skills).expect("inside skills").to_string_lossy().replace('\\', "/");
        let skill = rel.split('/').next().unwrap_or_default();
        // A plugin (`k0-links`) is not a command.
        if skills.join(skill).join("SKILL.md").is_file() {
            println!("cargo:rerun-if-changed={}", file.display());
            writeln!(code, "    ({rel:?}, include_str!({:?})),", file.to_string_lossy()).expect("a string takes it");
        }
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo says where"));
    std::fs::write(out.join("skills.rs"), code).expect("the list is written");
}
