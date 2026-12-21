# A problem reported from k0

**Report a Problem** — the bug in the top corner of the window, the k0 menu, Settings — sends whoever
makes k0 a request with a technical record beside it. Nothing leaves before **Send** is pressed.

## What is written down on the computer

`<k0 home>/logs/k0.log` keeps the last 24 hours and rewrites itself (`core/src/journal.rs`). A line is a time, a
sentence written in this repository and a short plain detail: a code, a route, a place in the source.
The words of an error are never copied, because they quote paths, titles and pieces of conversations.
A crash of the system's own kind can leave nothing there.

## What is sent

`GET /api/report` makes the text the page shows, and `POST /api/report` sends that text, word for word, with
the note (`server/src/services/report.rs`): the versions of k0, the system, Claude Code and git; how k0 stands
with k0 Cloud; how many stories and sessions; the lines above. Paths, addresses and keys are taken out once
more before it is shown.

It is kept in `<k0 home>/reports/` until it arrives: with no network, or with a k0 Cloud that does not take
reports yet, every round of the sync tries again, at most every 30 seconds, after a restart too. The ids are made
here, so one sent twice is one request, one file and one email. Once it is there only its number and its
address stay, for a week.

## What k0 Cloud does

`supabase/migrations/20261221140000_k0_problem_reports.sql`. `k0_report_problem` takes it from anybody signed in,
let in or not yet, and:

- puts them in the project of k0 as one who sees **only their own** requests, so that they follow it at
  k0-board.com/app/requests.html like any client;
- opens the request, a *Bug*, within the limits every client has (10 an hour, 50 a day);
- sends one email to whoever runs k0 (`supabase/functions/notify`). Whoever reported is sent none.

**After seven days the log goes**, and the request stays. `pg_cron` asks every hour for the ones that are due;
`supabase/functions/sweep` takes the file away through Storage and marks its row deleted, and every computer drops
its copy when it hears of it. A client's own files are never touched.

## Putting it online

1. Make the project on k0-board.com/app/projects.html, and read its id in the database
   (`select uid from records where kind = 'space' and data->>'name' = 'k0'`).
2. `supabase functions deploy notify` and `supabase functions deploy sweep`, both without JWT verification: they
   check `K0_HOOK_SECRET`. `supabase secrets set K0_REPORTS_EMAIL=…` says where the emails go; without it
   they go to `K0_NOTIFY_EMAIL`.
3. Apply the migration, then `insert into problem_inbox (space_uid) values ('<id>')`. Until that row is there
   k0 Cloud answers that it is not taking reports yet, and they wait on the computers.
4. Check that `http://127.0.0.1:4319/auth/callback` is among the addresses Supabase Auth may go back to: the
   sign-in from the window needs it.
5. Publish the privacy page (`site/privacy.html`), and only then a k0 that has the button.

To take it back: `supabase/rollback/20261221140000_k0_problem_reports.sql`. To try it on a Supabase of one's own:
`sh supabase/tests/problem_reports.sh`.
