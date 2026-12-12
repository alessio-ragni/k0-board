//! The page a document is printed from: `GET /files.html?repo=<root>&f=<path>&pdf=1`.
//!
//! Old k0 printed its whole file viewer (`web/files.html`) and hid the interface with print CSS.
//! The Rust server has no web pages, so it serves the document alone, laid out for paper and
//! self-contained: no script, no font or stylesheet to fetch, only the pictures the document
//! itself shows (through `/api/file/raw`, on this same address). `GET /api/file/pdf` hands this
//! address to the headless browser (`pdf.rs`), which prints it with the margins and the page
//! numbers of the `@page` rules below.
//!
//! Markdown is laid out (GitHub's flavour: tables, task lists, strikethrough, footnotes; raw HTML
//! is shown as text, never run), any other text file is set in a monospaced block, wrapped so no
//! line is lost off the edge of the sheet.
use crate::App;
use crate::http::{Reply, Req};
use crate::services::files::{self, basename, form_encode, safe_path, title_of};
use k0_core::js;
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

/// The address `GET /api/file/pdf` prints for a file.
pub fn url(port: u16, root: &str, rel: &str) -> String {
    format!("http://127.0.0.1:{port}/files.html?repo={}&f={}&pdf=1", form_encode(root), form_encode(rel))
}

/// No script at all, styles only inline, pictures only from this server or inline.
const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:";

/// A4, wide margins top and bottom (room for a staple, the text lifted off the edge), narrower at
/// the sides so lines stay long; the page number at the foot of every sheet.
const CSS: &str = r#"
@page {
  size: A4;
  margin: 22mm 18mm 24mm;
  @bottom-center {
    content: counter(page) " / " counter(pages);
    font: 8.5pt ui-sans-serif, system-ui, -apple-system, "Helvetica Neue", sans-serif;
    color: #888;
  }
}
:root { color-scheme: light; }
html, body { margin: 0; padding: 0; background: #fff; color: #1a1a1a; }
body {
  font: 10.5pt/1.5 ui-sans-serif, system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif;
  -webkit-print-color-adjust: exact; print-color-adjust: exact;
}
main { margin: 0; }
.file { font: 600 8.5pt ui-monospace, "SF Mono", Menlo, monospace; color: #888; margin: 0 0 6mm; }
.md > :first-child { margin-top: 0; }
.md h1, .md h2, .md h3, .md h4, .md h5, .md h6 { line-height: 1.25; margin: 1.6em 0 .5em; break-after: avoid; }
.md h1 { font-size: 20pt; }
.md h2 { font-size: 15pt; padding-bottom: .2em; border-bottom: 1px solid #bbb; }
.md h3 { font-size: 12.5pt; }
.md h4, .md h5, .md h6 { font-size: 11pt; }
.md p, .md ul, .md ol, .md table, .md pre, .md blockquote, .md dl { margin: 0 0 1em; }
.md ul, .md ol { padding-left: 1.5em; }
.md li { margin: .2em 0; }
.md li > ul, .md li > ol { margin: .2em 0; }
.md li:has(> input[type=checkbox]) { list-style: none; margin-left: -1.2em; }
.md li > input[type=checkbox] { margin: 0 .45em 0 0; vertical-align: -1px; }
.md a { color: #000; text-decoration: underline; text-decoration-color: #999; }
.md hr { border: 0; border-top: 1px solid #ccc; margin: 2em 0; }
.md blockquote { margin-left: 0; padding: 0 0 0 1em; border-left: 3px solid #ccc; color: #444; }
.md code, .plain {
  font-family: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
}
.md code { font-size: .88em; background: #f2f2f2; padding: .1em .3em; border-radius: 3px; }
.md pre {
  background: #f7f7f7; border: 1px solid #ddd; border-radius: 4px; padding: 8px 10px;
}
.md pre code { background: none; padding: 0; font-size: 8.8pt; line-height: 1.5; }
.md pre, .plain { white-space: pre-wrap; overflow-wrap: anywhere; }
.plain { font-size: 8.8pt; line-height: 1.5; margin: 0; }
.md img { max-width: 100%; height: auto; }
.md table { border-collapse: collapse; width: 100%; font-size: 9.5pt; }
.md th, .md td { border: 1px solid #ccc; padding: 4px 8px; text-align: left; vertical-align: top; }
.md th { background: #f2f2f2; font-weight: 700; }
.md del { color: #666; }
.md .footnotes { font-size: 9pt; color: #444; border-top: 1px solid #ccc; margin-top: 2em; }
.cut { color: #888; font-style: italic; margin-top: 1.5em; }
pre, table, blockquote, img, tr, li { break-inside: avoid; }
h1, h2, h3, h4 { break-after: avoid; }
"#;

/// `&`, `<`, `>`, `"` as entities.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Markdown as HTML: GitHub's flavour, raw HTML shown as text.
pub fn lay_out(text: &str) -> String {
    markdown::to_html_with_options(text, &markdown::Options::gfm())
        .unwrap_or_else(|_| format!("<pre>{}</pre>", esc(text)))
}

/// A picture the document points to next to itself (`![](shots/a.png)`) is fetched from this
/// server, inside the repository; addresses and inline pictures are left as they are.
fn pictures(html: &str, root: &str, rel: &str) -> String {
    static IMG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<img src="([^"]*)""#).unwrap());
    let dir = Path::new(rel).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    IMG.replace_all(html, |c: &regex::Captures| {
        let src = c[1].replace("&amp;", "&");
        let outside = src.is_empty() || src.starts_with('/') || src.starts_with('#') || src.contains(':');
        if outside {
            return c[0].to_string();
        }
        let src = src.split(['?', '#']).next().unwrap_or("");
        // The address as written (`a%20b.png`) is the file's name with its spaces.
        let src = files::decode_uri_component(src).unwrap_or_else(|_| src.to_string());
        let path = if dir.is_empty() { src.to_string() } else { format!("{dir}/{src}") };
        format!(r#"<img src="/api/file/raw?repo={}&amp;path={}""#, form_encode(root), form_encode(&path))
    })
    .into_owned()
}

/// The whole page for one document. `kind` is `markdown` or `text`.
pub fn page(root: &str, rel: &str, kind: &str, text: &str, cut: bool) -> String {
    let name = basename(rel).to_string();
    let (title, body) = if kind == "markdown" {
        let (data, rest) = k0_core::mirror::matter(text);
        let title = title_of(&data);
        let opens_with_heading = rest.trim_start().starts_with("# ");
        let mut body = String::new();
        if let Some(t) = title.as_ref().filter(|_| !opens_with_heading) {
            body.push_str(&format!("<h1>{}</h1>\n", esc(t)));
        }
        body.push_str(&pictures(&lay_out(&rest), root, rel));
        let title = title.or_else(|| first_heading(&rest)).unwrap_or_else(|| name.clone());
        (title, format!("<main class=\"md\">\n{body}</main>"))
    } else {
        let body = format!("<p class=\"file\">{}</p>\n<pre class=\"plain\">{}</pre>", esc(rel), esc(text));
        (name.clone(), format!("<main>\n{body}\n</main>"))
    };
    let cut = if cut { "\n<p class=\"cut\">Only the beginning is printed: the file is longer.</p>" } else { "" };
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\n\
         <title>{}</title>\n<style>{CSS}</style>\n</head>\n<body>\n{body}{cut}\n</body>\n</html>\n",
        esc(&title)
    )
}

/// The text of the first `# ` heading, for the page's title.
fn first_heading(md: &str) -> Option<String> {
    md.lines()
        .find_map(|l| l.strip_prefix("# "))
        .map(|t| t.trim().trim_end_matches('#').trim().to_string())
        .filter(|t| !t.is_empty())
}

fn html(code: u16, body: String) -> Reply {
    Reply::raw(
        code,
        vec![
            ("content-type".into(), "text/html; charset=utf-8".into()),
            ("cache-control".into(), "no-store".into()),
            ("content-security-policy".into(), POLICY.into()),
        ],
        body.into_bytes(),
    )
}

fn refused(code: u16, why: &str) -> Reply {
    html(code, format!("<!doctype html>\n<meta charset=\"utf-8\">\n<title>{0}</title>\n<p>{0}</p>\n", esc(why)))
}

/// `GET /files.html?repo=&f=`: the document, ready for paper. Behind the same guard as every
/// file route: a repository k0 knows, a path inside it, a document.
pub fn serve(app: &App, req: &Req) -> Reply {
    let (repo, rel) = (req.param("repo").unwrap_or(""), req.param("f").unwrap_or(""));
    let root = {
        let db = app.db.lock().unwrap();
        app.projects.root_of(&db, repo).ok().flatten()
    };
    let abs = match &root {
        Some(root) if !rel.is_empty() => safe_path(root, rel),
        _ => None,
    };
    let (Some(root), Some(abs)) = (root, abs) else { return refused(400, "That file is outside the repository") };
    if !abs.is_file() {
        return refused(404, "File not found");
    }
    let f = match files::read(&abs) {
        Ok(f) => f,
        Err(e) => return refused(500, &e),
    };
    let kind = js::s(&f, "kind").unwrap_or("");
    if kind != "markdown" && kind != "text" {
        return refused(400, "Only documents come out on paper");
    }
    let text = js::s(&f, "text").unwrap_or("");
    let cut = f.get("truncated").and_then(|v| v.as_bool()).unwrap_or(false);
    html(200, page(&root, rel, kind, text, cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_is_laid_out_and_code_is_monospaced() {
        let md = "---\ntitle: The Plan\n---\nIntro with `code`.\n\n## Steps\n\n- [x] done\n- [ ] not yet\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n<script>alert(1)</script>\n\n![shot](shots/a%20b.png)\n";
        let p = page("/r", "docs/plan.md", "markdown", md, false);
        assert!(p.contains("<title>The Plan</title>"));
        assert!(p.contains("<h1>The Plan</h1>"), "the title from the front matter heads the page");
        assert!(p.contains("<h2>Steps</h2>"));
        assert!(p.contains("<table>") && p.contains("<td>1</td>"));
        assert!(p.contains(r#"type="checkbox""#));
        assert!(p.contains("<pre><code class=\"language-rust\">fn main() {}"));
        assert!(!p.contains("<script>"), "raw HTML is never run");
        assert!(p.contains("/api/file/raw?repo=%2Fr&amp;path=docs%2Fshots%2Fa+b.png"), "{p}");
        assert!(p.contains("size: A4") && p.contains("counter(page)"));
        assert!(p.contains("Content-Security-Policy"));
        assert!(!p.contains("title: The Plan"), "the front matter is not printed");

        let t = page("/r", "src/main.rs", "text", "fn a() { 1 < 2 }\n", true);
        assert!(t.contains("<pre class=\"plain\">fn a() { 1 &lt; 2 }"));
        assert!(t.contains("<title>main.rs</title>"));
        assert!(t.contains("Only the beginning is printed"));

        let h = page("/r", "a.md", "markdown", "# Hello #\n\ntext", false);
        assert!(h.contains("<title>Hello</title>"));
        assert_eq!(h.matches("<h1>").count(), 1);
    }
}
