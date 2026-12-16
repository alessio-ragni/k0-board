# k0's patch to gpui-base 0.13.0

A copy of `gpui-base` 0.13.0 from crates.io, with two changes, used through `[patch.crates-io]`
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
(`list_marker_button`), the pointer over the line is a link's hand, and the whole line takes the click; `ListItemClickEvent` says the number
shown and the line's text, without the lists inside it. Without a handler nothing changes. It is
tested by `a_line_is_quoted_with_a_click` in `app/tests/window.rs`.

**Why:** a line of Claude's answer is quoted in the box with a click, to be commented on.

## Moving on

**Moving to a newer gpui-base:** copy the new version over this folder (drop `.cargo-ok`,
`.cargo_vcs_info.json`, `Cargo.toml.orig`), apply the same change to `link_underline` and its
callers, carry `list_item_click` over, keep this file. `grep -rn "link_underline\|list_item_click\|k0:" src`
finds them all.
