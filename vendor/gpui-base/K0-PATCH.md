# k0's patch to gpui-base 0.13.0

A copy of `gpui-base` 0.13.0 from crates.io, with one change, used through `[patch.crates-io]`
in the workspace `Cargo.toml`.

**What:** `link_underline` in `src/text/node.rs` takes the link's address too. A link to one of
k0's stories (`k0:story/…`) gets a wavy line; every other link a straight one. Both are a hairline
at 30% of the link colour (it was 40%). Its four callers pass the link's `url`.

**Why:** in a conversation a link is read far more than it is clicked. Links have the colour of the
text (k0's theme) and take a colour only under the pointer; the line under them says there is a
link, and the wavy one says it opens a k0 session. GPUI draws no dotted lines: straight and wavy
are all there is.

**Moving to a newer gpui-base:** copy the new version over this folder (drop `.cargo-ok`,
`.cargo_vcs_info.json`, `Cargo.toml.orig`), apply the same change to `link_underline` and its
callers, keep this file. `grep -n link_underline src/text/node.rs` finds them all.
