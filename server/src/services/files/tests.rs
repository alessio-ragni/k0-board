//! `test/files.test.mjs` (the server's half) and the server side of `test/refs.test.mjs`, with
//! their labels; then the routes, called in-process.
use super::*;
use crate::services::run::{Fake, Output, Real};
use crate::testing::{scratch, temp_dir};
use std::fs;

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, bytes).unwrap();
}

/// The fake repository of files.test.mjs: a plain folder of notes with no git.
fn notes() -> PathBuf {
    let r = temp_dir("files-repo").join("repo");
    put(&r, "README.md", b"# Title\n\nA paragraph.\n");
    put(&r, "docs/audit-report.md", b"# Audit\n");
    put(&r, "docs/backlog/note.txt", b"hello");
    put(&r, "node_modules/stuff/index.js", b"no");
    put(&r, ".hidden/secret.md", b"no");
    put(&r, "binary.bin", &[0, 1, 2, 3, 0, 255]);
    put(&r, ".env", b"TOKEN=abc\n");
    put(&r, "docs/settings.json", b"{\"a\":1}\n");
    put(&r, "out/report.pdf", b"%PDF-1.4\n");
    put(&r, "out/report.html", b"<h1>what printed it</h1>\n");
    put(&r, "out/sizes.json", b"{\"pages\":7}\n");
    r
}

fn fake() -> Arc<dyn Runner> {
    Fake::new()
}

fn rel_of(repo: &Path, p: Option<PathBuf>) -> Option<String> {
    let base = fs::canonicalize(repo).unwrap();
    p.map(|p| p.strip_prefix(&base).unwrap().to_string_lossy().into_owned())
}

#[test]
fn the_path_guard() {
    let repo = notes();
    let r = repo.to_str().unwrap();
    assert_eq!(rel_of(&repo, safe_path(r, "README.md")).as_deref(), Some("README.md"), "a file inside the repository gets through");
    assert_eq!(rel_of(&repo, safe_path(r, "docs/audit-report.md")).as_deref(), Some("docs/audit-report.md"), "a subdirectory too");
    assert_eq!(rel_of(&repo, safe_path(r, "docs/../README.md")).as_deref(), Some("README.md"), "dots in the middle are simplified away");
    assert_eq!(safe_path(r, "../../.ssh/id_rsa"), None, "climbing out does not get through");
    assert_eq!(safe_path(r, "docs/../../../etc/passwd"), None, "nor climbing out at the end");
    assert_eq!(safe_path(r, "/etc/passwd"), None, "an absolute path somewhere else does not get through");
    assert_eq!(safe_path(r, "READ\0ME.md"), None, "a zero byte in the name does not get through");
    assert_eq!(safe_path("/no/such/place/at/all", "x.md"), None, "a root that does not exist does not get through");

    let outside = temp_dir("files-outside");
    fs::write(outside.join("secret.md"), "not yours\n").unwrap();
    std::os::unix::fs::symlink(outside.join("secret.md"), repo.join("shortcut")).unwrap();
    std::os::unix::fs::symlink("README.md", repo.join("inside-link")).unwrap();
    assert_eq!(safe_path(r, "shortcut"), None, "a link that leads out does not get through");
    assert_eq!(rel_of(&repo, safe_path(r, "inside-link")).as_deref(), Some("inside-link"), "a link that stays inside gets through");

    // The walk with the links in place: symbolic links stay out.
    let found = list(&fake(), r);
    assert!(!found.files.iter().any(|f| f.p.contains("link")), "symbolic links stay out");
    let _ = fs::remove_dir_all(outside);
    let _ = fs::remove_dir_all(repo.parent().unwrap());
}

#[test]
fn what_kind_of_file_is_this() {
    assert_eq!(kind_of("a/b/plan.md", b"# x"), "markdown", "markdown gets laid out");
    assert_eq!(kind_of("server/index.js", b"const x"), "text", "a .js is text you read");
    assert_eq!(kind_of("Contract.docx", b"PK"), "binary", "a .docx is mush, it is not shown");
    assert_eq!(kind_of("invoice.pdf", b""), "pdf", "a PDF gets its own frame");
    assert_eq!(kind_of("report/index.html", b"<!doctype html>"), "html", "a page is looked at, not read");
    assert_eq!(kind_of("old.htm", b"<html>"), "html", "and the short spelling counts too");
    assert_eq!(kind_of("web/files.css", b".a{}"), "text", "a stylesheet stays text");
    assert_eq!(kind_of("photo.png", b""), "image", "a PNG is an image");
    assert_eq!(kind_of("Makefile", b"all:\n\techo"), "text", "with no extension it is tasted: text");
    assert_eq!(kind_of("blob", &[0, 1, 2]), "binary", "with no extension it is tasted: binary");
    assert_eq!(kind_of("empty", b""), "text", "an empty file is empty text");
    assert_eq!(mime_of("x.PNG"), "image/png", "the mime type of a PNG");
    assert_eq!(mime_of("x.pdf"), "application/pdf", "the mime type of a PDF");
    assert_eq!(mime_of("x.docx"), "application/octet-stream", "the mime type of something unknown");
    assert_eq!(mime_of("index.HTML"), "text/html; charset=utf-8", "the mime type of a page");
    assert_eq!(mime_of("x.css"), "text/css; charset=utf-8", "the mime type of a stylesheet");
    assert_eq!(mime_of("x.woff2"), "font/woff2", "the mime type of a font");
    assert!(is_page("report/index.html"), "a page is recognised");
    assert!(!is_page("note.md"), "a document is not");
}

#[test]
fn the_name_of_what_gets_downloaded() {
    assert_eq!(attachment("note.md"), "attachment; filename=\"note.md\"; filename*=UTF-8''note.md", "a simple name goes in both forms");
    assert_eq!(
        attachment("café.pdf"),
        "attachment; filename=\"caf_.pdf\"; filename*=UTF-8''caf%C3%A9.pdf",
        "accents survive intact in the long form"
    );
    assert!(!attachment("../../etc/passwd").contains('/'), "slashes never reach the browser");
    assert!(!attachment("a\r\nb.md").contains('\n'), "newlines do not split the header");
    assert!(!attachment("a\"name.md").contains("\"name"), "quotes do not close the name early");
    assert_eq!(attachment("   "), "attachment; filename=\"file\"; filename*=UTF-8''file", "an empty name does not leave the field empty");
}

#[test]
fn the_lines_of_git_status() {
    const Z: &str = "\0";
    assert_eq!(parse_changed(&format!("1 .M N... 100644 100644 100644 aaa bbb server/git.js{Z}"))[0], "server/git.js", "a modified-file line");
    assert_eq!(parse_changed(&format!("? web/new.js{Z}"))[0], "web/new.js", "a file never seen before");
    assert_eq!(
        parse_changed(&format!("u UU N... 100644 100644 100644 100644 a b c web/board.js{Z}"))[0],
        "web/board.js",
        "a conflicted file"
    );
    let out = parse_changed(&format!("2 R. N... 100644 100644 100644 aaa bbb R100 web/new.js{Z}web/old.js{Z}? other.md{Z}"));
    assert_eq!(out[0], "web/new.js", "of a rename it keeps the new name");
    assert!(!out.contains(&"web/old.js".to_string()), "and the old name is thrown away");
    assert_eq!(out[1], "other.md", "the next line is still read");
    assert_eq!(parse_changed(&format!("? docs/my file.md{Z}"))[0], "docs/my file.md", "a path with a space in it stays whole");
    assert!(parse_changed("").is_empty(), "empty output, no paths");
}

#[test]
fn the_walk_over_a_repository_with_no_git() {
    let repo = notes();
    let r = repo.to_str().unwrap();
    let found = list(&fake(), r);
    let mut names: Vec<&str> = found.files.iter().map(|f| f.p.as_str()).collect();
    names.sort();
    assert!(!found.git, "it is not a git repository");
    assert_eq!(
        names.join(","),
        ".env,README.md,docs/audit-report.md,docs/backlog/note.txt,docs/settings.json,out/report.html,out/report.pdf",
        "every document is there, and the configuration with it"
    );
    let mut config: Vec<&str> = found.files.iter().filter(|f| f.c).map(|f| f.p.as_str()).collect();
    config.sort();
    assert_eq!(config.join(","), ".env,docs/settings.json", "the configuration is marked as such");
    assert!(!found.files.iter().filter(|f| !f.c).any(|f| f.p.ends_with(".json")), "and the documents are not");
    assert!(!names.iter().any(|n| n.ends_with(".bin")), "code and binaries are not listed");
    assert!(!names.iter().any(|n| n.contains("node_modules")), "node_modules stays out");
    assert!(names.contains(&"out/report.pdf"), "the PDF inside a generated directory is listed");
    assert!(names.contains(&"out/report.html"), "and so is the page beside it");
    assert!(!names.contains(&"out/sizes.json"), "what a build leaves behind is not: nobody reads it");
    assert!(!names.iter().any(|n| n.contains("hidden")), "directories starting with a dot stay out");
    assert!(found.files.iter().all(|f| f.m > 0), "every file has a date");
    assert!(changed(fake().as_ref(), r, None).is_empty(), "with no git there is nothing to say about what changed");
    let _ = fs::remove_dir_all(repo.parent().unwrap());
}

#[test]
fn reading() {
    let repo = notes();
    let md = read(&repo.join("README.md")).unwrap();
    assert!(js::s(&md, "text").unwrap().starts_with("# Title"), "markdown comes back with its text");
    assert_eq!(md["truncated"], false, "and it is not cut");
    assert_eq!(js::stringify(&Value::Object(md.clone())).find("\"kind\""), Some(1), "the kind comes first");
    let bin = read(&repo.join("binary.bin")).unwrap();
    assert!(bin.get("text").is_none(), "a binary has no contents read");
    assert_eq!(bin["size"], 6, "but it does have a size");
    let _ = fs::remove_dir_all(repo.parent().unwrap());
}

#[test]
fn the_probe_stops_at_the_surface() {
    let d = temp_dir("files-probe");
    put(&d, "deep/a/b/c/d/x.md", b"# at the bottom");
    assert!(!has_docs(&d.join("deep")), "below two levels it stops looking");
    put(&d, "shallow/a/y.md", b"# near the surface");
    assert!(has_docs(&d.join("shallow")), "but at the surface it does");
    put(&d, "printed/out/report.pdf", b"%PDF-1.4\n");
    assert!(has_docs(&d.join("printed")), "a folder whose documents are all finished PDFs counts");
    put(&d, "built/dist/index.html", b"<h1>a page</h1>\n");
    assert!(has_docs(&d.join("built")), "so does one whose only document is a page down there");
    let _ = fs::remove_dir_all(d);
}

#[test]
fn documents_only_and_generated_directories() {
    assert!(is_doc("docs/plan.md"), "a markdown is a document");
    assert!(is_doc("site/index.html"), "so is an html");
    assert!(is_doc("note.txt"), "so is a text file");
    assert!(is_doc("invoice.pdf"), "so is a PDF");
    assert!(is_doc("Contract.docx"), "so is a Word file, which then opens in the file manager");
    assert!(!is_doc("src/pages/Faq.tsx"), "a component is not");
    assert!(!is_doc("src/config/settings.json"), "a json is not");
    assert!(!is_doc("images/x.png"), "an image is not: it is not a document you read");
    assert!(is_doc("READMEFIRST.MD"), "and the extension does not care about case");

    assert!(in_generated("out/report.pdf"), "a path under out/ is in a generated directory");
    assert!(in_generated("dist/a.pdf") && in_generated("build/b.pdf"), "so is one under dist/ and build/");
    assert!(in_generated("docs/manual/out/report.pdf"), "deeper down too");
    assert!(!in_generated("notes/out.md"), "a file merely called out is not");
    assert!(!in_generated("docs/plan.md"), "nor is an ordinary path");
    assert!(is_finished("report.pdf"), "a PDF is finished");
    assert!(is_finished("Contract.docx"), "so is a Word file");
    assert!(!is_finished("report.html"), "an html is not: something built it");
    assert!(!is_finished("notes.md"), "nor is a markdown");
    assert!(is_listed("out/report.pdf"), "so the PDF down there is listed");
    assert!(is_listed("out/report.html"), "and the page beside it as well");
    assert!(is_listed("site/report.html"), "as is the same page elsewhere");
    assert!(!is_listed("out/sizes.json"), "configuration down there is not listed");
    assert!(is_listed("docs/settings.json"), "while elsewhere configuration still is");
}

#[test]
fn configuration_and_what_can_be_written_back() {
    assert!(is_config(".env"), "a bare .env");
    assert!(is_config(".env.local"), "and the ones next to it");
    assert!(is_config("apps/web/.env.production"), "one in a subdirectory too");
    assert!(!is_config(".envelope"), "a name that merely begins that way is not one");
    assert!(is_config("package.json"), "a json is configuration");
    assert!(is_config(".github/workflows/ci.yml"), "so is a yaml");
    assert!(is_config("pyproject.toml") && is_config("setup.ini"), "so is a toml and an ini");
    assert!(!is_config("server/index.js"), "code is not");
    assert!(!is_config("README.md"), "a document is not configuration");
    assert!(is_listed("README.md") && is_listed(".env"), "but both are listed");
    assert!(!is_listed("server/index.js"), "and code is listed as neither");

    assert!(is_editable(".env"), "an .env can be edited");
    assert!(is_editable("package.json"), "a json can be edited");
    assert!(is_editable("docs/plan.md"), "a note can be edited");
    assert!(is_editable("notes.txt"), "and a plain text file");
    assert!(!is_editable("web/board.js"), "code cannot");
    assert!(!is_editable("invoice.pdf"), "nor a PDF");
    assert!(!is_editable("images/x.png"), "nor an image");
    assert!(!is_editable("site/index.html"), "nor a page, which is looked at and not read");
}

#[test]
fn searching_inside_the_files() {
    let inside = temp_dir("files-grep").join("g");
    put(
        &inside,
        "2026-07-28_note.md",
        "Hello.\n\nThis came out of the session on \"the strap that broke\", because it was over. We met in a café.\n".as_bytes(),
    );
    put(&inside, "shopping.md", b"# Shopping\n\nBread and milk.\n");
    put(&inside, "data.ndjson", b"{\"strap\": true}");
    put(&inside, ".env", b"STRIPE_KEY=sk_live_x\n");
    let r = inside.to_str().unwrap();
    let run = fake();
    let hits = grep(&run, r, "strap", false);
    assert_eq!(hits.len(), 1, "it finds the document by what is in it");
    assert_eq!(hits[0].p, "2026-07-28_note.md", "and it is the right one");
    assert!(hits[0].line.contains("the strap that broke"), "and the line it appears on comes back");
    let slice = |h: &Hit| -> String {
        let u: Vec<u16> = h.line.encode_utf16().collect();
        String::from_utf16_lossy(&u[h.at as usize..(h.at + h.len) as usize])
    };
    assert_eq!(slice(&hits[0]), "strap", "with the exact spot to highlight inside it");
    assert_eq!(grep(&run, r, "true", false).len(), 0, "what is not a document is not even read");
    assert_eq!(grep(&run, r, "stripe", false).len(), 0, "with the configuration hidden, it is not searched");
    let deep = grep(&run, r, "stripe", true);
    assert_eq!(deep.len(), 1, "with it shown, it is");
    assert_eq!(deep[0].p, ".env", "and it is the file you would have gone looking for");
    assert_eq!(grep(&run, r, "strap", true).len(), 1, "the documents are still found either way");
    assert_eq!(grep(&run, r, "strap over", false).len(), 1, "two words scattered through the same file");
    assert_eq!(grep(&run, r, "strap august", false).len(), 0, "if one is missing, the file is not it");
    assert_eq!(grep(&run, r, "   ", false).len(), 0, "with nothing to search for, no results");
    let acc = grep(&run, r, "cafe", false);
    assert_eq!(acc.len(), 1, "\"cafe\" finds \"café\"");
    assert_eq!(slice(&acc[0]), "café", "and highlights the accented word");
    assert_eq!(plain("café").chars().count(), "café".chars().count(), "normalising does not lengthen the string");
    assert_eq!(plain("Café"), "cafe", "and it really does drop the accent");
    let _ = fs::remove_dir_all(inside.parent().unwrap());
}

#[test]
fn writing_a_file_back() {
    let repo = notes();
    let target = repo.join("docs/settings.json");
    let before = read(&target).unwrap();
    let was = js::f(&before, "mtime");
    let saved = write(&target, "{\"a\":2}\n", was).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "{\"a\":2}\n", "the file on disk really changed");
    assert!(saved["mtime"].as_i64().unwrap() > 0, "and the new time comes back");
    assert_eq!(saved["size"], 8, "with the new size");

    // Move the file on, as somebody else's write would.
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    fs::File::options().write(true).open(&target).unwrap().set_modified(later).unwrap();
    let refused = write(&target, "later\n", was).unwrap_err();
    assert!(matches!(refused, WriteError::Conflict(_)), "a stale save is refused");
    assert!(refused.message().contains("changed on disk"), "and it says so in words");
    assert_eq!(fs::read_to_string(&target).unwrap(), "{\"a\":2}\n", "and the file is untouched");
    assert!(!PathBuf::from(format!("{}.k0-tmp", target.display())).exists(), "nothing is left lying beside it");
    let not_a_file = write(&repo.join("docs"), "x", 0.0).unwrap_err();
    assert_eq!(not_a_file.message(), "Not a file", "a directory cannot be written as a file");
    let _ = fs::remove_dir_all(repo.parent().unwrap());
}

#[test]
fn the_mode_is_carried_over() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp_dir("files-mode");
    let env = d.join(".env");
    fs::write(&env, "A=1\n").unwrap();
    fs::set_permissions(&env, fs::Permissions::from_mode(0o600)).unwrap();
    let was = js::f(&read(&env).unwrap(), "mtime");
    write(&env, "A=2\n", was).unwrap();
    assert_eq!(fs::metadata(&env).unwrap().permissions().mode() & 0o777, 0o600);
    let _ = fs::remove_dir_all(d);
}

/// Real git, in a scratch directory: the one real program these tests may run.
fn git(dir: &Path, args: &[&str]) -> bool {
    Real.run(&Cmd::new("git").arg("-C").arg(dir.to_string_lossy()).args(args.iter().copied())).ok()
}

#[test]
fn what_git_is_told_to_ignore() {
    let repo = temp_dir("files-git").join("r");
    fs::create_dir_all(&repo).unwrap();
    if !git(&repo, &["init", "-q"]) {
        return;
    }
    put(&repo, ".gitignore", b".env\nout/\n");
    put(&repo, ".env", b"TOKEN=abc\n");
    put(&repo, "README.md", b"# hi\n");
    put(&repo, "package.json", b"{\"name\":\"x\"}\n");
    put(&repo, "out/report.pdf", b"%PDF-1.4\n");
    put(&repo, "out/report.html", b"<h1>what printed it</h1>\n");
    put(&repo, "build/manual.html", b"<h1>a page</h1>\n");
    let real: Arc<dyn Runner> = Arc::new(crate::testing::GitOnly);
    let found = list(&real, repo.to_str().unwrap());
    let mut names: Vec<&str> = found.files.iter().map(|f| f.p.as_str()).collect();
    names.sort();
    assert!(found.git, "git is what provides the listing");
    assert!(names.contains(&".env"), "an ignored .env is listed all the same");
    assert!(names.contains(&"out/report.pdf"), "and so is a PDF under an ignored out/");
    assert!(!names.iter().any(|n| n.ends_with("report.html")), "a page under an ignored out/ does not");
    assert!(names.contains(&"build/manual.html"), "but one git does name comes through");
    assert_eq!(names.join(","), ".env,README.md,build/manual.html,out/report.pdf,package.json", "together with what git did name");
    let unique: HashSet<&&str> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "and nothing is listed twice");

    // What changed: everything is untracked, and only what the listing carries comes back.
    put(&repo, "code.js", b"x");
    let mut ch = changed(real.as_ref(), repo.to_str().unwrap(), None);
    ch.sort();
    // An untracked directory is one line of `git status` (`build/`), which is not a document.
    assert_eq!(ch.join(","), "README.md,package.json");
    let _ = fs::remove_dir_all(repo.parent().unwrap());
}

#[test]
fn the_check_on_disk_on_the_server_side() {
    let root = temp_dir("files-refs").join("r");
    put(&root, "out/report.pdf", b"%PDF-");
    put(&root, "out/report.html", b"<h1>what printed it</h1>");
    put(&root, "out/build.mjs", b"no");
    put(&root, ".claude/SKILL.md", b"no");
    put(&root, "real.md", b"# yes");
    let r = root.to_str().unwrap();
    let names = |rows: Vec<FileRow>| rows.iter().map(|f| f.p.clone()).collect::<Vec<_>>().join(",");
    assert_eq!(names(exist(r, &json!(["out/report.pdf"]))), "out/report.pdf", "a document inside out/ exists and is confirmed");
    assert!(exist(r, &json!(["out/report.pdf"]))[0].m > 0, "and it comes back with a date and a size");
    assert_eq!(names(exist(r, &json!(["out/report.html"]))), "out/report.html", "the page beside it is confirmed too, since a text named it");
    assert!(exist(r, &json!(["out/absent.pdf"])).is_empty(), "one that is not there is not confirmed");
    assert!(exist(r, &json!(["out/build.mjs"])).is_empty(), "code is not confirmed even when it exists");
    assert!(exist(r, &json!([".claude/SKILL.md"])).is_empty(), "nor is anything hidden");
    assert!(exist(r, &json!(["../../../etc/passwd.md"])).is_empty(), "there is no getting out of the repository");
    assert!(exist(r, &json!(["out/../../outside.md"])).is_empty(), "and none sideways either");
    assert!(exist(r, &json!(["out"])).is_empty(), "a directory is not a file");
    assert_eq!(names(exist(r, &json!(["real.md", "fake.md"]))), "real.md", "several paths at once return only the real ones");
    assert!(exist(r, &Value::Null).is_empty(), "a malformed question breaks nothing");
    let _ = fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn front_matter_names_the_pdf() {
    let (data, body) = k0_core::mirror::matter("---\ntitle: Team Profile\ntype: reference\n---\n# The real title\n\nBody.\n");
    assert_eq!(title_of(&data).as_deref(), Some("Team Profile"), "the title is read from the front matter");
    assert!(body.starts_with("# The real title"));
    assert_eq!(title_of(&k0_core::mirror::matter("---\nname: Hello\n---\nx").0).as_deref(), Some("Hello"), "`name` counts as a title too");
    assert_eq!(title_of(&k0_core::mirror::matter("# Just text").0), None, "and no title is invented");
}

#[test]
fn names_and_addresses() {
    assert_eq!(extname(".env"), "");
    assert_eq!(extname(".env.local"), ".local");
    assert_eq!(extname("a/b.tar.gz"), ".gz");
    assert_eq!(extname("Makefile"), "");
    assert_eq!(form_encode("/a b/é&x"), "%2Fa+b%2F%C3%A9%26x");
    assert_eq!(decode_uri_component("%2Fa%20b").unwrap(), "/a b");
    assert!(decode_uri_component("%zz").is_err());
    assert!(decode_uri_component("%E0%A4%A").is_err());
}

// ── The routes ───────────────────────────────────────────────────────────────

#[test]
fn the_routes_answer_like_index_js() {
    let s = scratch("files-routes");
    let repo = s.repo("notes");
    put(Path::new(&repo), "README.md", b"---\ntitle: The Notes\n---\n# Title\n");
    put(Path::new(&repo), "docs/settings.json", b"{\"a\":1}\n");
    put(Path::new(&repo), "site/index.html", b"<h1>page</h1>");
    put(Path::new(&repo), "img.png", b"\x89PNG");
    let q = form_encode(&repo);

    let (code, v) = s.call("GET", "/api/files?repo=/nowhere", None);
    assert_eq!((code, v), (400, json!({"error": "Unknown repository"})));

    let (code, v) = s.call("GET", &format!("/api/files?repo={q}"), None);
    assert_eq!(code, 200);
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["root", "name", "title", "git", "truncated", "changed", "files", "can", "now"]);
    assert_eq!(v["name"], "notes");
    assert_eq!(v["title"], Value::Null);
    assert_eq!(v["git"], false, "the fake runner has no git to give");
    let ps: Vec<&str> = v["files"].as_array().unwrap().iter().map(|f| f["p"].as_str().unwrap()).collect();
    assert!(ps.contains(&"README.md") && ps.contains(&"docs/settings.json"));
    assert!(v["can"].as_object().unwrap().contains_key("whyNot"));

    let (_, v) = s.call("GET", &format!("/api/files?repo={q}&only=text&q=title"), None);
    assert_eq!(v["hits"][0]["p"], "README.md");
    let (_, v) = s.call("GET", &format!("/api/files?repo={q}&only=changed"), None);
    assert_eq!(v["changed"], json!([]));
    assert!(v["now"].is_number());

    let (code, v) = s.call("POST", "/api/files/exist", Some(json!({"repo": repo, "paths": ["README.md", "nope.md", "img.png"]})));
    assert_eq!(code, 200);
    assert_eq!(v["paths"], json!(["README.md"]));
    assert_eq!(v["files"][0]["p"], "README.md");
    let (code, _) = s.call("POST", "/api/files/exist", Some(json!({"repo": 5})));
    assert_eq!(code, 400);

    // One file.
    let (code, v) = s.call("GET", &format!("/api/file?repo={q}&path=README.md"), None);
    assert_eq!(code, 200);
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["path", "kind", "size", "mtime", "text", "truncated"]);
    assert_eq!(v["kind"], "markdown");
    let (code, v) = s.call("GET", &format!("/api/file?repo={q}&path=../../etc/passwd"), None);
    assert_eq!((code, v), (400, json!({"error": "That file is outside the repository"})));
    let (code, v) = s.call("GET", &format!("/api/file?repo={q}&path=gone.md"), None);
    assert_eq!((code, v), (404, json!({"error": "File not found"})));
    let (code, v) = s.call("GET", &format!("/api/file?repo={q}&path=docs"), None);
    assert_eq!((code, v), (500, json!({"error": "Not a file"})));
    let (code, v) = s.call("DELETE", &format!("/api/file?repo={q}&path=README.md"), None);
    assert_eq!((code, v), (404, json!({"error": "No such endpoint"})));

    // The bytes as they are.
    let reply = raw(&s, &format!("/api/file/raw?repo={q}&path=img.png"));
    assert_eq!(reply.code, 200);
    assert_eq!(reply.body, b"\x89PNG");
    assert_eq!(header(&reply, "content-type"), Some("image/png"));
    assert_eq!(header(&reply, "content-length"), Some("4"));
    assert_eq!(header(&reply, "cache-control"), Some("no-store"));
    let reply = raw(&s, &format!("/api/file/raw?repo={q}&path=site/index.html"));
    assert_eq!(header(&reply, "content-security-policy"), Some("sandbox"), "a page is shut in a sandbox");
    let reply = raw(&s, &format!("/api/file/raw?repo={q}&path=site/index.html&dl=1"));
    assert_eq!(header(&reply, "content-security-policy"), None);
    assert_eq!(header(&reply, "content-disposition"), Some("attachment; filename=\"index.html\"; filename*=UTF-8''index.html"));

    // The page served at its own address.
    let reply = raw(&s, &format!("/api/site/{}/site/index.html", encode_uri_component(&repo)));
    assert_eq!(reply.code, 200);
    assert_eq!(header(&reply, "content-type"), Some("text/html; charset=utf-8"));
    assert_eq!(header(&reply, "content-security-policy"), Some("sandbox"));
    let (code, v) = s.call("GET", &format!("/api/site/{}/site", encode_uri_component(&repo)), None);
    assert_eq!((code, v), (404, json!({"error": "File not found"})));
    let (code, v) = s.call("GET", "/api/site/%zz/x.md", None);
    assert_eq!((code, v), (400, json!({"error": "That address does not mean anything"})));
    let (code, _) = s.call("GET", &format!("/api/site/{}", encode_uri_component(&repo)), None);
    assert_eq!(code, 400, "no path is outside the repository");

    // Saving.
    let (_, cur) = s.call("GET", &format!("/api/file?repo={q}&path=docs/settings.json"), None);
    let body = json!({"repo": repo, "path": "docs/settings.json", "text": "{\"a\":2}\n", "mtime": cur["mtime"]});
    let (code, v) = s.call("POST", "/api/file/save", Some(body.clone()));
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["size"], 8);
    let (code, v) = s.call("POST", "/api/file/save", Some(json!({"repo": repo, "path": "docs/settings.json", "text": "x", "mtime": 1})));
    assert_eq!(code, 409);
    assert_eq!(v["error"], "This file changed on disk while you were editing it. Nothing was saved.");
    let (code, v) = s.call("POST", "/api/file/save", Some(json!({"repo": repo, "path": "site/index.html", "text": "x"})));
    assert_eq!((code, v), (400, json!({"error": "This kind of file is not edited here"})));
    let (code, v) = s.call("POST", "/api/file/save", Some(json!({"repo": repo, "path": "README.md"})));
    assert_eq!((code, v), (400, json!({"error": "Nothing to save"})));
    let big = "x".repeat(MAX_SAVE + 1);
    let (code, v) = s.call("POST", "/api/file/save", Some(json!({"repo": repo, "path": "README.md", "text": big})));
    assert_eq!((code, v), (400, json!({"error": "That is too big to save from here"})));

    // Reveal: a file is pointed at, a folder is opened.
    s.fake.answer("", Output::success(""));
    let (code, v) = s.call("POST", "/api/file/reveal", Some(json!({"repo": repo, "path": "README.md"})));
    assert_eq!((code, v), (200, json!({"ok": true})));
    let (code, _) = s.call("POST", "/api/file/reveal", Some(json!({"repo": repo, "path": "docs"})));
    assert_eq!(code, 200);
    let lines = s.fake.lines();
    let opens: Vec<&String> = lines.iter().filter(|l| l.contains("open")).collect();
    // The guard hands back the path under the repository's real path, as `safePath` does.
    let real = fs::canonicalize(&repo).unwrap();
    assert!(opens[0].ends_with(&format!("open -R {}", real.join("README.md").display())), "{opens:?}");
    assert!(opens[1].ends_with(&format!("open {}", real.join("docs").display())), "{opens:?}");

    // A PDF only of documents.
    let (code, v) = s.call("GET", &format!("/api/file/pdf?repo={q}&path=img.png"), None);
    assert_eq!((code, v), (400, json!({"error": "Only documents come out on paper"})));
}

#[test]
fn a_pdf_of_a_document_is_named_after_its_title() {
    let s = scratch("files-pdf");
    if pdf::browser(&s.app).is_none() {
        // Without a Chrome on this machine the route says so instead.
        let repo = s.repo("p");
        put(Path::new(&repo), "a.md", b"# a\n");
        let (code, v) = s.call("GET", &format!("/api/file/pdf?repo={}&path=a.md", form_encode(&repo)), None);
        assert_eq!((code, v), (500, json!({"error": "Install Google Chrome or Chromium to download PDFs"})));
        return;
    }
    let repo = s.repo("p");
    put(Path::new(&repo), "notes/plan.md", b"---\ntitle: The Plan\n---\n# x\n");
    let seen = Arc::new(Mutex::new(String::new()));
    let seen2 = seen.clone();
    s.fake.on_run(move |c| {
        let out = c.args.iter().find_map(|a| a.strip_prefix("--print-to-pdf="))?;
        *seen2.lock().unwrap() = c.args.last().unwrap().clone();
        fs::write(out, b"%PDF").unwrap();
        fs::write(format!("{out}.log"), "4 bytes written to file\n").unwrap();
        Some(Output::success(""))
    });
    let reply = raw(&s, &format!("/api/file/pdf?repo={}&path=notes/plan.md", form_encode(&repo)));
    assert_eq!(reply.code, 200);
    assert_eq!(reply.body, b"%PDF");
    assert_eq!(header(&reply, "content-disposition"), Some("attachment; filename=\"The Plan.pdf\"; filename*=UTF-8''The%20Plan.pdf"));
    assert_eq!(
        *seen.lock().unwrap(),
        format!("http://127.0.0.1:0/files.html?repo={}&f=notes%2Fplan.md&pdf=1", form_encode(&repo))
    );
}

fn raw(s: &crate::testing::Scratch, url: &str) -> Reply {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let req = Req {
        method: "GET".into(),
        path: path.into(),
        query: crate::http::parse_query(query),
        raw_body: Ok(String::new()),
        host: "127.0.0.1:0".into(),
    };
    crate::api::api(&s.app, &req)
}

fn header<'a>(r: &'a Reply, name: &str) -> Option<&'a str> {
    r.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}
