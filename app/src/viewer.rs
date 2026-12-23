//! A file, shown inside the window: markdown laid out, code coloured, pictures as pictures —
//! and, for a document, Export PDF: k0's server lays it out on A4 and prints it
//! (`GET /api/file/pdf`), the PDF is saved in Downloads, and the viewer offers to show it in the
//! Finder or open it.

use std::path::{Path, PathBuf};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::*;

/// More than this is cut: a viewer is for reading, not for a log of a hundred megabytes.
const LIMIT: usize = 400 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Markdown,
    Code(&'static str),
    Text,
    Image,
}

/// How a file is shown, from its name.
pub fn kind(path: &Path) -> Kind {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" | "mdx" => Kind::Markdown,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" => Kind::Image,
        "rs" => Kind::Code("rust"),
        "js" | "mjs" | "cjs" | "jsx" => Kind::Code("javascript"),
        "ts" | "tsx" | "mts" => Kind::Code("typescript"),
        "py" => Kind::Code("python"),
        "sh" | "bash" | "zsh" => Kind::Code("bash"),
        "css" | "scss" => Kind::Code("css"),
        "html" | "htm" => Kind::Code("html"),
        "sql" => Kind::Code("sql"),
        "yml" | "yaml" => Kind::Code("yaml"),
        "json" | "jsonl" => Kind::Code("json"),
        "toml" => Kind::Code("toml"),
        "diff" | "patch" => Kind::Code("diff"),
        _ => Kind::Text,
    }
}

/// A markdown file's front matter (`---` … `---` at the top) is not shown as text: its `title`
/// (or `name`) heads the page instead, unless the document opens with a heading of its own —
/// the way the PDF lays it out.
pub fn without_front_matter(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let Some(rest) = text.strip_prefix("---\n") else { return text };
    let Some(end) = rest.find("\n---\n").map(|i| (i, i + 5)).or_else(|| rest.strip_suffix("\n---").map(|r| (r.len(), rest.len()))) else {
        return text;
    };
    let (head, body) = (&rest[..end.0], rest[end.1..].trim_start_matches('\n'));
    let title = ["title", "name"].iter().find_map(|key| {
        head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            let v = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            (k.trim() == *key && !v.is_empty()).then(|| v.to_string())
        })
    });
    match title {
        Some(t) if !body.trim_start().starts_with("# ") => format!("# {t}\n\n{body}"),
        _ => body.to_string(),
    }
}

/// The file as markdown for the text view: itself, or inside a fence that colours it.
pub fn as_markdown(kind: &Kind, text: &str) -> String {
    let fence = if text.contains("```") { "~~~~" } else { "```" };
    match kind {
        Kind::Markdown => without_front_matter(text),
        Kind::Code(lang) => format!("{fence}{lang}\n{text}\n{fence}\n"),
        Kind::Text | Kind::Image => format!("{fence}\n{text}\n{fence}\n"),
    }
}

/// Where an Export PDF stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Export {
    Idle,
    Working,
    /// Saved there.
    Saved(PathBuf),
    Failed(String),
}

/// The repository a file belongs to: the nearest folder above it with `.git` in it.
pub fn repo_of(path: &Path) -> Option<PathBuf> {
    path.ancestors().skip(1).find(|d| d.join(".git").exists()).map(Path::to_path_buf)
}

/// `GET /api/file/pdf` for a file inside `root`.
pub fn pdf_route(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?.to_string_lossy().into_owned();
    let enc = k0_server::services::files::form_encode;
    Some(format!("/api/file/pdf?repo={}&path={}", enc(&root.to_string_lossy()), enc(&rel)))
}

/// The name the server gives the PDF (`content-disposition`), made safe for a file name; failing
/// that, the file's own name with `.pdf`.
pub fn pdf_name(disposition: Option<&str>, path: &Path) -> String {
    let said = disposition.and_then(|d| {
        let star = d.split(';').find_map(|p| p.trim().strip_prefix("filename*=UTF-8''"));
        star.and_then(|v| k0_server::services::files::decode_uri_component(v).ok())
            .or_else(|| d.split(';').find_map(|p| p.trim().strip_prefix("filename=")).map(|v| v.trim_matches('"').to_string()))
    });
    let name = said.unwrap_or_else(|| {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
        format!("{stem}.pdf")
    });
    let name: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0') { '-' } else { c }).collect();
    if name.trim_start_matches('.').is_empty() { "document.pdf".into() } else { name }
}

/// Where PDFs are saved: `K0_DESK_DOWNLOADS`, else `~/Downloads`.
pub fn downloads() -> PathBuf {
    if let Some(d) = std::env::var_os("K0_DESK_DOWNLOADS").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    // Windows has no HOME: the person's folder is USERPROFILE.
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    PathBuf::from(home).join("Downloads")
}

/// `name` in `dir`, or `name (2)`, `name (3)`… when it is taken: an export never overwrites.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).expect("a free name")
}

/// Asks k0 for the PDF and saves it. Blocks: off the main thread.
fn make_pdf(port: u16, path: &Path, cwd: &Path) -> Result<PathBuf, String> {
    let root = repo_of(path).or_else(|| path.starts_with(cwd).then(|| cwd.to_path_buf())).ok_or("This file is not inside a repository")?;
    let route = pdf_route(&root, path).ok_or("This file is not inside a repository")?;
    let answer = match crate::serving::request(port, "GET", &route, None, std::time::Duration::from_secs(45)) {
        Ok(a) => a,
        Err(crate::serving::Trouble::Nobody) => return Err("k0 is not running on this computer".into()),
        Err(crate::serving::Trouble::Broken(why)) => return Err(why),
    };
    if answer.code != 200 || !answer.body.starts_with(b"%PDF") {
        let why = answer.json()["error"].as_str().map(str::to_string);
        return Err(why.unwrap_or_else(|| format!("k0 answered {}", answer.code)));
    }
    let dir = downloads();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = free_name(&dir, &pdf_name(answer.header("content-disposition"), path));
    std::fs::write(&out, &answer.body).map_err(|e| format!("It could not be saved: {e}"))?;
    Ok(out)
}

/// The Export PDF button for a viewer's header, or nothing for a picture or a file outside any
/// repository, which k0 does not print.
pub fn export_button(viewer: &Entity<Viewer>, id: &'static str, cx: &App) -> Option<AnyElement> {
    let v = viewer.read(cx);
    if v.kind == Kind::Image || !v.prints {
        return None;
    }
    let working = v.export == Export::Working;
    let viewer = viewer.clone();
    Some(
        Button::new(id)
            .label(if working { "Exporting…" } else { "Export PDF" })
            .small()
            .ghost()
            .disabled(working)
            .tooltip("Lays it out on A4 and saves the PDF in Downloads")
            .on_click(move |_, _, cx| viewer.update(cx, |v, cx| v.export_pdf(cx)))
            .into_any_element(),
    )
}

pub struct Viewer {
    pub path: PathBuf,
    pub kind: Kind,
    /// Whether k0 can make a PDF of it.
    prints: bool,
    body: Option<Entity<TextViewState>>,
    trouble: Option<String>,
    cut: bool,
    cwd: PathBuf,
    export: Export,
}

impl Viewer {
    pub fn new(path: PathBuf, cwd: PathBuf, cx: &mut Context<Self>) -> Self {
        let kind = kind(&path);
        let prints = repo_of(&path).is_some() || path.starts_with(&cwd);
        let this = Viewer { path, kind, prints, body: None, trouble: None, cut: false, cwd, export: Export::Idle };
        if this.kind != Kind::Image {
            let path = this.path.clone();
            let reading = cx.background_executor().spawn(async move { std::fs::read(path) });
            cx.spawn(async move |this, cx| {
                let read = reading.await;
                let _ = this.update(cx, |this, cx| {
                    match read {
                        Ok(bytes) => {
                            this.cut = bytes.len() > LIMIT;
                            let mut text = String::from_utf8_lossy(&bytes[..bytes.len().min(LIMIT)]).into_owned();
                            if this.cut {
                                text.push_str("\n…");
                            }
                            let markdown = as_markdown(&this.kind, &text);
                            let markdown = if this.kind == Kind::Markdown {
                                let repo = crate::places::of(&this.cwd, cx);
                                k0_engine::links::linkify(&markdown, k0_engine::links::Places { repo: repo.as_deref(), ..this.cwd.as_path().into() })
                            } else {
                                markdown
                            };
                            this.body = Some(cx.new(|cx| TextViewState::markdown(&markdown, cx)));
                        }
                        Err(e) => this.trouble = Some(format!("It cannot be read: {e}")),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        this
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn is_ready(&self) -> bool {
        self.body.is_some() || self.kind == Kind::Image || self.trouble.is_some()
    }

    pub fn export(&self) -> &Export {
        &self.export
    }

    /// Export PDF: k0 prints it, the PDF lands in Downloads, and the viewer says where.
    pub fn export_pdf(&mut self, cx: &mut Context<Self>) {
        if self.export == Export::Working || self.kind == Kind::Image {
            return;
        }
        self.export = Export::Working;
        cx.notify();
        let port = cx.try_global::<crate::serving::Serving>().map_or_else(crate::serving::port, |s| s.port);
        let (path, cwd) = (self.path.clone(), self.cwd.clone());
        let making = cx.background_executor().spawn(async move { make_pdf(port, &path, &cwd) });
        cx.spawn(async move |this, cx| {
            let made = making.await;
            let _ = this.update(cx, |this, cx| {
                this.export = match made {
                    Ok(out) => Export::Saved(out),
                    Err(why) => Export::Failed(why),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// The line under the header after an export: where the PDF is, and what to do with it.
    fn export_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = div()
            .id("viewer-pdf")
            .test_support()
            .flex()
            .items_center()
            .gap_2()
            .px_6()
            .py_1p5()
            .text_sm()
            .border_b_1()
            .border_color(cx.theme().border);
        let dismiss = Button::new("viewer-pdf-dismiss").label("Dismiss").small().ghost().on_click(cx.listener(|this, _, _, cx| {
            this.export = Export::Idle;
            cx.notify();
        }));
        Some(match &self.export {
            Export::Idle => return None,
            Export::Working => line
                .text_color(cx.theme().muted_foreground)
                .child("Laying it out on A4 and printing it to PDF…")
                .into_any_element(),
            Export::Saved(out) => {
                let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let place = out.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let (reveal, open) = (out.clone(), out.clone());
                line.bg(cx.theme().secondary)
                    .child(div().min_w_0().flex_1().truncate().child(format!("PDF saved: {name}, in {place}")))
                    .child(Button::new("viewer-pdf-reveal").label(if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in its folder" }).small().ghost().on_click(move |_, _, cx| cx.reveal_path(&reveal)))
                    .child(Button::new("viewer-pdf-open").label("Open").small().ghost().on_click(move |_, _, cx| cx.open_with_system(&open)))
                    .child(dismiss)
                    .into_any_element()
            }
            Export::Failed(why) => line
                .child(div().min_w_0().flex_1().text_color(cx.theme().danger).child(format!("No PDF: {why}")))
                .child(dismiss)
                .into_any_element(),
        })
    }
}

impl Render for Viewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let body = div().id("viewer-body").flex_1().min_h_0().overflow_y_scroll().px_6().py_4();
        let body = if let Some(why) = &self.trouble {
            body.child(div().text_color(muted).child(why.clone()))
        } else if self.kind == Kind::Image {
            body.child(img(self.path.clone()).max_w_full().object_fit(ObjectFit::Contain))
        } else if let Some(text) = &self.body {
            body.child(
                TextView::new(text)
                    .selectable(true)
                    .on_link_click(crate::session_view::follow(self.cwd.clone())),
            )
            .when(self.cut, |d| d.child(div().text_sm().text_color(muted).child("Only the beginning is shown: the file is long.")))
        } else {
            body.child(div().text_color(muted).child("Reading…"))
        };
        let line = self.export_line(cx);
        div().size_full().flex().flex_col().bg(cx.theme().background).children(line).child(body)
    }
}

use gpui_kit::prelude::FluentBuilder as _;

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn each_file_as_it_reads_best() {
        assert_eq!(kind(Path::new("a/README.md")), Kind::Markdown);
        assert_eq!(kind(Path::new("x.RS")), Kind::Code("rust"));
        assert_eq!(kind(Path::new("shot.png")), Kind::Image);
        assert_eq!(kind(Path::new("Makefile")), Kind::Text);
        assert_eq!(as_markdown(&Kind::Code("rust"), "fn a() {}"), "```rust\nfn a() {}\n```\n");
        assert!(as_markdown(&Kind::Text, "a ``` b").starts_with("~~~~\n"));
    }

    #[::core::prelude::v1::test]
    fn front_matter_is_not_text() {
        assert_eq!(as_markdown(&Kind::Markdown, "---\ntitle: \"The Plan\"\nstate: x\n---\nWhy.\n"), "# The Plan\n\nWhy.\n");
        assert_eq!(as_markdown(&Kind::Markdown, "---\ntitle: T\n---\n# Own\n"), "# Own\n", "a heading of its own wins");
        assert_eq!(as_markdown(&Kind::Markdown, "---\nkey: K1\n---\n\nbody"), "body");
        assert_eq!(as_markdown(&Kind::Markdown, "text\n---\nmore"), "text\n---\nmore", "a rule further down is a rule");
        assert_eq!(as_markdown(&Kind::Markdown, "---\nnot closed"), "---\nnot closed");
    }

    #[::core::prelude::v1::test]
    fn a_pdf_is_asked_for_and_named() {
        let dir = std::env::temp_dir().join(format!("k0-desk-pdf-{}", std::process::id()));
        let repo = dir.join("my repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("docs")).unwrap();
        let file = repo.join("docs/a plan.md");
        assert_eq!(repo_of(&file), Some(repo.clone()));
        let route = pdf_route(&repo, &file).unwrap();
        assert!(route.starts_with("/api/file/pdf?repo=") && route.ends_with("&path=docs%2Fa+plan.md"), "{route}");
        assert_eq!(
            pdf_name(Some("attachment; filename=\"The Plan.pdf\"; filename*=UTF-8''The%20Plan%3A%20v2.pdf"), &file),
            "The Plan- v2.pdf"
        );
        assert_eq!(pdf_name(Some("attachment; filename=\"x.pdf\""), &file), "x.pdf");
        assert_eq!(pdf_name(None, &file), "a plan.pdf");
        std::fs::write(dir.join("a plan.pdf"), b"x").unwrap();
        std::fs::write(dir.join("a plan (2).pdf"), b"x").unwrap();
        assert_eq!(free_name(&dir, "a plan.pdf"), dir.join("a plan (3).pdf"), "never over another");
        assert_eq!(free_name(&dir, "b.pdf"), dir.join("b.pdf"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
