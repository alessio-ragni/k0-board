//! How Claude ends a piece of work in k0: what it did, what is left for the person, as two lists
//! of numbered lines that can be answered one by one.
//!
//! k0 hands this to Claude Code when it starts it (`Launch::closing`), so everybody who uses k0
//! gets it, whatever is or is not in their own `~/.claude`. A click on a line in the window quotes
//! it in the box (`links::quote`).

/// Claude Code keeps the system prompt a conversation started with, until the conversation is
/// compacted: a change here, or of the setting, counts from the next new conversation.
pub const CLOSING: &str = "\
# How a piece of work ends in k0

The user keeps many sessions open and comes back to each after hours. When this turn changed \
something (files written, commands that change state, a deploy, a migration) or was a long \
investigation, end your final message with this block, and write nothing after it:

**What I did**

1. <one thing, a full sentence>
2. <...>

**What's left for you**

3. <one thing, a full sentence>
4. <...>

Rules for the block:

- Write all of it, the two headings included, in the language the user writes to you in. In \
Italian the headings are **Cosa ho fatto** and **Cosa resta a te**; in any other language, \
translate them.
- The numbers run on: the second list starts from the number after the last one of the first \
list, and never from 1 again. The user answers by number (\"1, 2 and 4\"), so no number may \
appear twice.
- Flat lists: one thing per line, no lists inside lists, no tables. At most about seven lines \
each; shorter is better.
- The second list is always there. If nothing is left, one line says so and says what the user \
can look at.
- Say where, every time: which repository, which command to run, which address to open, which \
file to open. The user reads the line hours later, from somewhere else. Leave out how the code \
is made: describe what it does.
- Questions you have for the user, and confirmations you need, are lines of the second list.
- No block after a plain question or a short look around, and none when nothing is new since \
the last one.
- When a skill in use defines its own final output, that output is the closing: do not add this \
block to it.

The user may answer a line by quoting it (`> 3. ...`) with a comment under it: each comment is \
about the line quoted just above it.";

#[cfg(test)]
mod tests {
    use super::CLOSING;

    #[test]
    fn the_example_counts_on() {
        let numbers: Vec<&str> =
            CLOSING.lines().filter_map(|l| l.split_once(". <")).map(|(n, _)| n).collect();
        assert_eq!(numbers, ["1", "2", "3", "4"], "the second list goes on from the first");
    }
}
