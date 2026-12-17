# k0's patch to gpui-base 0.13.0

A copy of `gpui-base` 0.13.0 from crates.io, with four changes, used through `[patch.crates-io]`
in the workspace `Cargo.toml`.

## 1. The line under a link

**What:** `link_underline` in `src/text/node.rs` takes the link's address too. A link to one of
k0's stories (`k0:story/…`) gets a wavy line; every other link a straight one. Both are a hairline
at 30% of the link colour (it was 40%). Its four callers pass the link's `url`.

**Why:** in a conversation a link is read far more than it is clicked. Links have the colour of the
text (k0's theme) and take a colour only under the pointer; the line under them says there is a
link, and the wavy one says it opens a k0 session. GPUI draws no dotted lines: straight and wavy
are all there is.

## 2. Lines of a list that can be clicked

**What:** `TextViewState::on_list_item_click(tooltip, handler)`, carried to the nodes in
`NodeContext::list_item_click`. It is on the state and not on `TextView`, because gpui-component
wraps `TextView` in one of its own and would have to be patched too. With a
handler, `render_list_item_row` in `src/text/node.rs` draws the marker as a button
(`list_marker_button`), which lights up with the pointer anywhere on the line and alone takes the
click; on a line with a box to tick, the box is the marker. `ListItemClickEvent` says the number
shown and the line's text, without the lists inside it. Without a handler nothing changes. It is
tested by `a_line_is_quoted_with_a_click` in `app/tests/window.rs`.

**Why:** a line of Claude's answer is quoted in the box with a click, to be commented on. The text
itself takes no click: it has to be free for a double click that selects a word.

## 3. A copy that keeps its formatting

**What:** `TextSelection::on_copy(cx, handler)` in `src/text_selection.rs`. With a handler, the two
places that answer `Copy` (`src/text/text_view.rs`, `src/root.rs`) hand it a `CopiedText` — the plain
text, and the Markdown of the selection when it has any formatting — instead of writing the plain
text to the clipboard. To ask every view for a format over its own, `effective_format` in
`src/text/state.rs` looks at `format_asked_for` first. Without a handler nothing changes. It is
tested by `a_selection_is_copied_with_its_formatting` in `app/tests/window.rs`.

**Why:** k0 turns that Markdown into HTML and into WhatsApp's marks (`app/src/copying.rs`).

## 4. The dot of a story in its link

**What:** `story_dot` and `push_mark` in `src/text/node.rs`. When a link's address is
`k0:story/…#rrggbb` and its text ends with `●` or `○`, that last character is drawn in that colour,
with no line under it. `push_mark` stands where the three loops over a node's marks pushed the
highlight themselves. Any other link is drawn as before.

**Why:** the dot after a story's name has exactly the colour of its note on the board, which no emoji
has. The address carries it because a Markdown text has no colours of its own.

## Moving on

**Moving to a newer gpui-base:** copy the new version over this folder (drop `.cargo-ok`,
`.cargo_vcs_info.json`, `Cargo.toml.orig`), apply the same change to `link_underline` and its
callers, carry `list_item_click` and `on_copy` over, keep this file. `grep -rn "link_underline\|list_item_click\|on_copy\|push_mark\|k0:" src`
finds them all.
