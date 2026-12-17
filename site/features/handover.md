---
title: Handover between repositories
card: A session that finds work belonging to another repository hands it over as a story there, and the two sessions talk it through.
summary: A Claude Code session hands work to another repository as a k0 story with all the context, and the session that picks it up asks the sender before it asks you.
kicker: this belongs over there
home: yes
order: 900
since: 1.2.0
updated: 2026-12-17
related: arrows, backlog, statuses
---

## Work that belongs to another repository used to travel as a file

A session working in the app finds that a migration has to be applied by another service, or
that an API in another repository has to change first. Until now that was a file written in one
place, read by hand in the other, answered by copy and paste, and closed only if somebody
remembered to delete it. Files piled up, and nobody could tell which were still open.

## A handover is a story

With **`/k0-handover`** the session that found the work creates a story on the board of the
repository that has to do it, with everything the other side needs: who sent it and why, what is
needed, what is already done and decided, how to verify it, what must not be touched. It draws an
arrow from its own story to the new one — the sender waits on it — and answers you with the story
itself, a link you can open.

## The two sessions talk

You start the story from the board, as any other, and it starts in Plan. Its session asks its
questions about the context to the session that sent the work, if that one is still open, through the
Logs of the two stories; you get
only the choices that are yours, or everything when the sender is closed. The plan still waits for
your approval. At the end the receiving session tells the sender what it did and how to check it,
and writes it in the sender's story, so the answer is there even if nobody was listening.

## How to use it

- Say it — *hand this over to the api*, *this needs a change in the website* — or let the session notice
  on its own: `/k0-handover` creates the story and the arrow.
- Start the story from the board when you want to. In **Settings → Handovers** you can let handover
  stories start their own session, in Plan, as soon as they are created.
- The arrow shows the sender as waiting until the handover is done, and a release finds every open
  handover by following its arrows.
- In the side panel, **Story** shows the handover on both sides: who handed the work over, and what
  was handed over to whom, with its repository and the colour of its note. A click goes to the other session, and
  a click comes back.
- k0 has to be running: without it a session stops and says so, instead of leaving a note somewhere.
