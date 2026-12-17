//! A selection copied with its formatting. It goes to the clipboard twice: as HTML, for what takes
//! formatted text (Word, Pages, a mail), and as plain text with WhatsApp's own marks (`*bold*`,
//! `- line`), which WhatsApp turns back into formatting and anybody can read as they are.

use gpui_kit::base::{CopiedText, TextSelection};
use gpui_kit::{App, ClipboardItem};
use markdown::mdast::{AlignKind, List, Node, Table};

/// What goes to the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub plain: String,
    /// None for a text with no formatting: a word, a command, a piece of code.
    pub html: Option<String>,
}

/// From here on every selection copied in the window goes through `write`.
pub fn init(cx: &mut App, write: impl Fn(Copied, &mut App) + 'static) {
    TextSelection::on_copy(cx, move |text, cx| write(copied(text), cx));
}

/// Writes it to this computer's clipboard. The formatted form is the Mac's only.
pub fn to_the_clipboard(copied: Copied, cx: &mut App) {
    #[cfg(target_os = "macos")]
    if let Some(html) = &copied.html {
        k0_mac::pasteboard::write_formatted(&copied.plain, html);
        return;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(copied.plain));
}

pub fn copied(text: CopiedText) -> Copied {
    // The parser has panicked on odd texts before: what is shown is copied then, as it is.
    let root = text.markdown.map(|source| k0_engine::links::dots_for_others(&source)).and_then(|source| {
        std::panic::catch_unwind(|| markdown::to_mdast(&source, &markdown::ParseOptions::gfm()).ok()).ok().flatten()
    });
    let Some(root) = root else { return Copied { plain: text.plain, html: None } };
    let blocks = root.children().map(Vec::as_slice).unwrap_or_default();
    let mut html = String::from("<meta charset=\"utf-8\">");
    blocks.iter().for_each(|block| html_block(block, false, &mut html));
    Copied { plain: plain_blocks(blocks, "\n\n"), html: Some(html) }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The end of a line inside a paragraph is a space, as the window shows it.
fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace('\n', " ")
}

/// A tag written in the text is not shown in the window, and is not copied: only a `<br>` says
/// something, a new line.
fn without_tags(html: &str) -> String {
    let mut said = String::new();
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        said.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            rest = &rest[open..];
            break;
        };
        if rest[open + 1..].trim_start_matches('/').to_ascii_lowercase().starts_with("br") {
            said.push('\n');
        }
        rest = &rest[open + close + 1..];
    }
    said.push_str(rest);
    said
}

/// An address somebody else can open: not k0's own links, nor a file of this computer.
fn is_web(url: &str) -> bool {
    ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme))
}

// ---- HTML ----

fn html_inside(node: &Node, out: &mut String) {
    for child in node.children().into_iter().flatten() {
        html_inline(child, out);
    }
}

fn html_wrapped(tag: &str, node: &Node, out: &mut String) {
    out.push_str(&format!("<{tag}>"));
    html_inside(node, out);
    out.push_str(&format!("</{tag}>"));
}

fn html_inline(node: &Node, out: &mut String) {
    match node {
        Node::Text(text) => out.push_str(&escaped(&one_line(&text.value))),
        Node::Strong(_) => html_wrapped("strong", node, out),
        Node::Emphasis(_) => html_wrapped("em", node, out),
        Node::Delete(_) => html_wrapped("s", node, out),
        Node::InlineCode(code) => out.push_str(&format!("<code>{}</code>", escaped(&code.value))),
        Node::Break(_) => out.push_str("<br>"),
        Node::Html(html) => out.push_str(&escaped(&without_tags(&html.value)).replace('\n', "<br>")),
        Node::Link(link) if is_web(&link.url) => {
            out.push_str(&format!("<a href=\"{}\">", escaped(&link.url)));
            html_inside(node, out);
            out.push_str("</a>");
        }
        Node::Image(image) => out.push_str(&escaped(&image.alt)),
        Node::ImageReference(image) => out.push_str(&escaped(&image.alt)),
        Node::FootnoteReference(note) => out.push_str(&format!("[{}]", escaped(&note.identifier))),
        _ => html_inside(node, out),
    }
}

/// `tight`: in a list whose lines have no space between them, a paragraph is its words alone.
fn html_block(node: &Node, tight: bool, out: &mut String) {
    match node {
        Node::Paragraph(_) if tight => html_inside(node, out),
        Node::Paragraph(_) => html_wrapped("p", node, out),
        Node::Heading(heading) => html_wrapped(&format!("h{}", heading.depth), node, out),
        Node::Blockquote(quote) => {
            out.push_str("<blockquote>");
            quote.children.iter().for_each(|child| html_block(child, false, out));
            out.push_str("</blockquote>");
        }
        Node::List(list) => {
            let tag = if list.ordered { "ol" } else { "ul" };
            match list.start.filter(|start| list.ordered && *start != 1) {
                Some(start) => out.push_str(&format!("<ol start=\"{start}\">")),
                None => out.push_str(&format!("<{tag}>")),
            }
            let tight = is_tight(list);
            for item in &list.children {
                out.push_str("<li>");
                out.push_str(checkbox(item));
                item.children().into_iter().flatten().for_each(|child| html_block(child, tight, out));
                out.push_str("</li>");
            }
            out.push_str(&format!("</{tag}>"));
        }
        Node::Code(code) => out.push_str(&format!("<pre><code>{}</code></pre>", escaped(&code.value))),
        Node::ThematicBreak(_) => out.push_str("<hr>"),
        Node::Table(table) => html_table(table, out),
        Node::Html(html) => {
            let said = without_tags(&html.value);
            if !said.trim().is_empty() {
                out.push_str(&format!("<p>{}</p>", escaped(said.trim()).replace('\n', "<br>")));
            }
        }
        Node::Definition(_) => {}
        Node::FootnoteDefinition(note) => note.children.iter().for_each(|child| html_block(child, false, out)),
        _ => html_inline(node, out),
    }
}

fn html_table(table: &Table, out: &mut String) {
    out.push_str("<table border=\"1\" style=\"border-collapse:collapse\">");
    for (at, row) in table.children.iter().enumerate() {
        let tag = if at == 0 { "th" } else { "td" };
        out.push_str("<tr>");
        for (column, cell) in row.children().into_iter().flatten().enumerate() {
            let align = match table.align.get(column) {
                Some(AlignKind::Right) => "right",
                Some(AlignKind::Center) => "center",
                _ => "left",
            };
            out.push_str(&format!("<{tag} style=\"text-align:{align};padding:4px 8px\">"));
            html_inside(cell, out);
            out.push_str(&format!("</{tag}>"));
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
}

// ---- Plain text, with WhatsApp's marks ----

/// The marks already open around a text: WhatsApp does not read one inside itself.
#[derive(Clone, Copy, Default)]
struct Open {
    bold: bool,
    italic: bool,
    struck: bool,
}

/// The mark against the words, as WhatsApp wants it, the spaces left outside; on each line its own,
/// since a mark does not go over the end of a line.
fn marked(mark: &str, text: &str) -> String {
    let line = |line: &str| {
        let words = line.trim();
        if words.is_empty() {
            return line.to_string();
        }
        let start = line.len() - line.trim_start().len();
        format!("{}{mark}{words}{mark}{}", &line[..start], &line[start + words.len()..])
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

fn plain_inside(node: &Node, open: Open) -> String {
    node.children().into_iter().flatten().map(|child| plain_inline(child, open)).collect()
}

fn plain_inline(node: &Node, open: Open) -> String {
    match node {
        Node::Text(text) => one_line(&text.value),
        Node::Strong(_) if !open.bold => marked("*", &plain_inside(node, Open { bold: true, ..open })),
        Node::Emphasis(_) if !open.italic => marked("_", &plain_inside(node, Open { italic: true, ..open })),
        Node::Delete(_) if !open.struck => marked("~", &plain_inside(node, Open { struck: true, ..open })),
        Node::InlineCode(code) => format!("`{}`", code.value),
        Node::Break(_) => "\n".into(),
        Node::Html(html) => without_tags(&html.value),
        Node::Link(link) if is_web(&link.url) => {
            let said = plain_inside(node, open);
            let bare = |url: &str| {
                let url = url.trim_matches('`');
                let url = ["https://", "http://", "mailto:"].iter().find_map(|s| url.strip_prefix(s)).unwrap_or(url);
                url.trim_end_matches('/').to_string()
            };
            // An address written out is not said twice.
            if bare(&said) == bare(&link.url) { said } else { format!("{said} ({})", link.url) }
        }
        Node::Image(image) => image.alt.clone(),
        Node::ImageReference(image) => image.alt.clone(),
        Node::FootnoteReference(note) => format!("[{}]", note.identifier),
        _ => plain_inside(node, open),
    }
}

fn plain_blocks(blocks: &[Node], between: &str) -> String {
    blocks.iter().map(plain_block).filter(|text| !text.trim().is_empty()).collect::<Vec<_>>().join(between)
}

fn plain_block(node: &Node) -> String {
    match node {
        Node::Heading(_) => marked("*", &plain_inside(node, Open { bold: true, ..Open::default() })),
        Node::Blockquote(quote) => {
            let said = plain_blocks(&quote.children, "\n\n");
            said.lines().map(|line| format!("> {line}").trim_end().to_string()).collect::<Vec<_>>().join("\n")
        }
        Node::List(list) => plain_list(list),
        Node::Code(code) => format!("```\n{}\n```", code.value),
        Node::ThematicBreak(_) => "---".into(),
        Node::Table(table) => {
            let rows = table.children.iter().enumerate().map(|(at, row)| {
                let open = Open { bold: at == 0, ..Open::default() };
                let cells = row.children().into_iter().flatten().map(|cell| {
                    let said = plain_inside(cell, open);
                    if at == 0 { marked("*", &said) } else { said }
                });
                cells.collect::<Vec<_>>().join(" | ")
            });
            rows.collect::<Vec<_>>().join("\n")
        }
        Node::Html(html) => without_tags(&html.value).trim().to_string(),
        Node::Definition(_) => String::new(),
        Node::FootnoteDefinition(note) => plain_blocks(&note.children, "\n\n"),
        _ => plain_inline(node, Open::default()),
    }
}

fn plain_list(list: &List) -> String {
    let tight = is_tight(list);
    let items = list.children.iter().enumerate().map(|(at, item)| {
        let marker = if list.ordered { format!("{}. ", list.start.unwrap_or(1) as usize + at) } else { "- ".into() };
        let blocks = item.children().map(Vec::as_slice).unwrap_or_default();
        let said = plain_blocks(blocks, if tight { "\n" } else { "\n\n" });
        let indent = " ".repeat(marker.len());
        let mut lines = said.lines();
        let mut text = format!("{marker}{}{}", checkbox(item), lines.next().unwrap_or_default());
        for line in lines {
            text.push('\n');
            if !line.is_empty() {
                text.push_str(&indent);
                text.push_str(line);
            }
        }
        text
    });
    items.collect::<Vec<_>>().join(if tight { "\n" } else { "\n\n" })
}

/// No blank line between its lines, nor inside any of them.
fn is_tight(list: &List) -> bool {
    !list.spread && list.children.iter().all(|item| !matches!(item, Node::ListItem(item) if item.spread))
}

fn checkbox(item: &Node) -> &'static str {
    match item {
        Node::ListItem(item) => match item.checked {
            Some(true) => "☑ ",
            Some(false) => "☐ ",
            None => "",
        },
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(markdown: &str) -> (String, String) {
        let copied = copied(CopiedText { plain: "shown".into(), markdown: Some(markdown.into()) });
        (copied.plain, copied.html.unwrap().replace("<meta charset=\"utf-8\">", ""))
    }

    #[test]
    fn an_answer_keeps_its_bold_its_list_and_its_spaces() {
        let (plain, html) = of("They found **no free time**. The entry is «Full».\n\n**Why it is full:** the first is **8 January**.\n\n\
             - **Four people:** see [K1617-Live ●](k0:story/K1617?WORKING#a9c9f5) for it.\n- **Holidays:** until 7/1.\n\n**What I did**");
        assert_eq!(
            plain,
            "They found *no free time*. The entry is «Full».\n\n*Why it is full:* the first is *8 January*.\n\n\
             - *Four people:* see K1617-Live 🔵 for it.\n- *Holidays:* until 7/1.\n\n*What I did*"
        );
        assert_eq!(
            html,
            "<p>They found <strong>no free time</strong>. The entry is «Full».</p>\
             <p><strong>Why it is full:</strong> the first is <strong>8 January</strong>.</p>\
             <ul><li><strong>Four people:</strong> see K1617-Live 🔵 for it.</li><li><strong>Holidays:</strong> until 7/1.</li></ul>\
             <p><strong>What I did</strong></p>"
        );
    }

    #[test]
    fn what_has_no_formatting_is_left_alone() {
        let text = CopiedText { plain: "a*b*c".into(), markdown: None };
        assert_eq!(copied(text), Copied { plain: "a*b*c".into(), html: None });
    }

    #[test]
    fn lists_keep_their_numbers_and_the_lists_inside() {
        let (plain, html) = of("3. three\n4. four\n   - in\n     - deeper\n");
        assert_eq!(plain, "3. three\n4. four\n   - in\n     - deeper");
        assert_eq!(html, "<ol start=\"3\"><li>three</li><li>four<ul><li>in<ul><li>deeper</li></ul></li></ul></li></ol>");
        assert_eq!(of("- [x] done\n- [ ] not").0, "- ☑ done\n- ☐ not");
        assert_eq!(of("- one\n\n- two").0, "- one\n\n- two", "a list with space between its lines");
    }

    #[test]
    fn marks_as_whatsapp_reads_them() {
        assert_eq!(of("## A **big** title").0, "*A big title*", "no mark inside itself");
        assert_eq!(of("*it* ~~no~~ ***both***").0, "_it_ ~no~ _*both*_");
        assert_eq!(of("**one  \ntwo**").0, "*one*\n*two*", "a mark ends with its line");
        assert_eq!(of("one\ntwo").0, "one two", "a paragraph is one line, as it is shown");
        assert_eq!(of("> one\n>\n> two").0, "> one\n>\n> two");
        assert_eq!(of("say `a*b`\n\n```rust\nx < y\n```").0, "say `a*b`\n\n```\nx < y\n```");
        assert_eq!(of("|a|b|\n|-|-:|\n|1|**2**|").0, "*a* | *b*\n1 | *2*");
    }

    #[test]
    fn only_addresses_that_open_elsewhere_stay_links() {
        assert_eq!(of("[here](https://k0-board.com/app)").0, "here (https://k0-board.com/app)");
        assert_eq!(of("[`k0-board.com/app`](https://k0-board.com/app)").0, "`k0-board.com/app`", "not said twice");
        assert_eq!(of("[here](https://k0-board.com/?a=1&b=2)").1, "<p><a href=\"https://k0-board.com/?a=1&amp;b=2\">here</a></p>");
        for own in ["k0:command/x", "src/main.rs", "javascript:alert(1)"] {
            assert_eq!(of(&format!("**see** [it]({own})")), ("*see* it".into(), "<p><strong>see</strong> it</p>".into()));
        }
    }

    #[test]
    fn nothing_in_the_text_becomes_html() {
        assert_eq!(of("**a** < b & `<i>`").1, "<p><strong>a</strong> &lt; b &amp; <code>&lt;i&gt;</code></p>");
        let (plain, html) = of("**a**<br>b <script>x</script>\n");
        assert_eq!(plain, "*a*\nb x");
        assert_eq!(html, "<p><strong>a</strong><br>b x</p>");
    }
}
