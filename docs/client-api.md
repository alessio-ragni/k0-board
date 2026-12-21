# What a client can do, door by door

A client is a person of a project: somebody who opened an invite link and signed in with Google.
They have no board and read no table. Everything they can do is one of the functions below, in
`supabase/migrations`: `20261216150000_k0_people.sql`, then `20261216180000_k0_file_limits.sql` for the
limits on files, `20261216190000_k0_ticket_now.sql` for what a request is now and
`20261216210000_k0_portal.sql` for what the page of the requests needs; the pages of k0-board.com/app call them, and so
can anything else signed in as that person.

Every call is a `POST` with a JSON body to `https://pegjzrbsogextluajmjm.supabase.co/rest/v1/rpc/…`,
with `apikey` (k0 Cloud's public key) and `Authorization: Bearer <the person's access token>`.
`site/app/cloud.js` has `api()`, which does it. A program of the owner's has a key and doors of its own:
[tickets-api.md](tickets-api.md).

## The rule

**A client only adds rows; the computer that has the board decides.** A request, a comment, "it
works", "it does not" are new rows of `records`. The Mac reads them (`settle_tickets` in
`core/src/tickets.rs`), changes the ticket and marks each one read with `settled_at`. With the Mac
off nothing is lost, and what a client reads already counts the rows that nobody has read yet: that is
`k0_ticket_now`, in `20261216190000_k0_ticket_now.sql`, with the same rules as `settle_tickets`.

**What a client reads is named field by field** (`k0_client_head`, `k0_client_view`). A new field of a
ticket stays hidden until somebody writes it there. The story behind it, its repository, its plan,
prompts, log and decisions, and everybody's email address are never sent.

**Whoever runs the project comes in through the same doors**, sees every request of it, and what they do is
written as `owner`. They do not comment from here: that is done from k0.

**One check for all of it** (`k0_client_sees`): the person is in the project and was not removed, the
project is still there, the ticket is of that project, and, for somebody who sees only their own,
they are the one who asked. Files go through it too.

## Coming in

| | |
|---|---|
| `k0_invite {code}` | for anybody, signed in or not: `{name, trouble}`, the project's name and, when the link no longer works, why |
| `k0_join {code}` | `{space, name, own}`. In at once, with what the link shows; a second time changes nothing. `own` is true for the owner, who does not become a client. Refused: a link that does not exist (404), turned off, expired or of a deleted project (410), a person who was removed (403). Whoever runs the project is told the person's name and email, so a page calls it on a click and never because the link was opened |
| `k0_client_spaces {}` | the projects the person is in: `[{space, name, sees, own, modules: ["…"], types: ["…"], validate_days}]`, `sees` being `all` or `own`. `own` is true for whoever runs it, `types` are all those a request there can have, `validate_days` how long it waits before it is validated by itself. `k0_me` carries the same list as `projects` |

## Reading

| | |
|---|---|
| `k0_client_tickets {space}` | the requests, newest first, each as a *head* |
| `k0_client_ticket {space, ticket}` | one request: the head, and everything on it |
| `k0_client_seen {space, ticket}` | the same, and from now on that person has read it. It is what a page calls to open one, and adds `closable`: whether this person can close it now |

A **head**: `id`, `key` (`T12`; `null` while the cloud has not numbered it), `title` (the first line
of the text until there is a better one), `status`, `type`, `module`, `blocking`, `blocking_scope`
(`everyone`, `requester` or empty), `requester`, `mine`, `requested_at`, `links` (`[{url, label}]`),
`comments` (how many), `last_comment`, `times` (`{first_reply, taken_on, closed}`, each `{at, after}` with
`after` counted from the request, or `null`), `unread`: whether anything
that shows — status, title, type, module, blocking, links, comments, files — is other than when this person
last opened it. One never opened is unread if something happened on it after
they came in. Whatever a person does themselves leaves the request read.

The whole request adds `original`, `comments` as a list (`{voice, author, text, at}`, `voice` being
`client`, `ai` or `owner`), `attachments` (`{id, name, mime, size, path, at}`) and `events`
(`{kind, status, by, who, at}`; `kind` is `status`, `validated`, `reopened`, `closed`, `edited` or
`close_refused`, a close that came once the work had started; `by` is `client`, `owner`, `api`, `ai` or
`k0`, and `who` a name or empty). Times are milliseconds.
Links are found by the Mac, so a request nobody has read yet has none.

## Writing

Each answers the whole request as it is now, read.

| | |
|---|---|
| `k0_client_ask {space, request, original, blocking?, blocking_scope?, module?, requester_id?, requester?}` | a new request, with its T number at once. `request` is a UUID the page makes up: the same one sent twice is one request. `blocking_scope` is required when `blocking` is true; `module` is one of the project's. Only whoever runs the project says who asked: `requester_id`, the account of one of its people, or `requester`, a name |
| `k0_client_comment {space, ticket, comment, said}` | `comment` is a UUID the page makes up, as above |
| `k0_client_validate {space, ticket}` | from Online or Answered. Again, nothing more happens |
| `k0_client_reopen {space, ticket, why}` | from Online, Answered, Validated or Closed. `why` is required and stays as a comment. It becomes New |
| `k0_client_close {space, ticket}` | from New, Needs info, In evaluation, Accepted, or Blocked before the work started. Again, nothing more happens |
| `k0_client_edit {space, ticket, type?, module?}` | one the project has, or `""` for none; what is not sent stays |
| `k0_client_attach {space, ticket, file, name}` | puts on the request a file that has already gone up |

## Files

They are kept in the private bucket `ticket-attachments`, at `<board>/<ticket>/<file>`: `file` is a
UUID the page makes up, and the first part is the one in the `path` of any attachment or, for the
first file, in the answer of `k0_client_upload_path {space, ticket, file}`, which gives the whole path.

1. `k0_client_upload_path` → the path.
2. `POST /storage/v1/object/ticket-attachments/<path>` with the file as the body and its
   `content-type`. If the answer is that it is already there, go on. Over one of the limits below
   it is refused, with the HTTP status `400`, `"statusCode": "403"` and a `message` that can be shown.
3. `k0_client_attach`. Its size and type are read from the bucket, not taken from the page.

Only these two, reading and sending: Storage also makes links that open a file for years, and refuses to
make one for a client, because *Remove* could not take it back.

To read one: `GET /storage/v1/object/authenticated/ticket-attachments/<path>`, with the same headers.

PNG, JPEG, WebP, GIF, HEIC and PDF, 10 MB each. Plain text too, for the record k0
sends with a problem. SVG and HTML are refused because they can carry a script. The type is the one the browser declares: show a file as a picture or a download, never as
a page.

## Limits

| | |
|---|---|
| A request | 20,000 characters, 20 files |
| The links found in a text | 50, of at most 2,000 characters each; the rest stay in the text |
| A comment, or the reason for reopening | 10,000 characters |
| One person | 10 requests an hour and 50 a day; 60 comments an hour; 120 closings and corrections an hour; 100 files a day. Whoever runs the project opens as many requests as they need |
| A project | 1 GB of files, all its requests together |

The limits on files are in one place, `k0_file_limits()`. They are held by a trigger on
`storage.objects` and not by its policy: Storage asks the policy with a row it rolls back and writes
the real one as an administrator, so only a trigger counts files that are sent together.

## When it is not a 200

The body is `{"message": "…"}`, a sentence that can be shown as it is.

| | |
|---|---|
| `400` | something is missing, too long or not one of the choices |
| `401` | not signed in |
| `403` | not in this project, or no longer |
| `404` | no such request, or not one this person sees; a file that has not arrived |
| `409` | it cannot be done from the status it is in, or the id belongs to something else |
| `410` | the link or the project is closed |
| `429` | too many, for now |

## For the owner

The *People* section of k0-board.com/app/projects.html uses `k0_people {ws}`, `k0_set_person {space,
account, sees?, removed?}`, `k0_new_invite {space, sees?}` and `k0_revoke_invite {invite}`. A link lasts
30 days and lets in any number of people. Removing a person shuts out that account, not the link they
came with: while it is on, it lets them in with another one, so the page asks whether to turn it off
too. Nothing here deletes anything: see
[client-data.md](client-data.md) for when somebody asks for that.

## Trying it

`sh supabase/tests/space_people.sh` and `sh supabase/tests/client_portal.sh`, against a Supabase on your own computer; the top of the file
says what it needs.
