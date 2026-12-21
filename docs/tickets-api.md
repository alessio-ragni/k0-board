# The requests of a project, for your programs

A client's requests (tickets: **T12**, with the states a client reads) can be opened, read, commented,
corrected and closed by a program of yours, and a program of yours can be told when something
happens to one. k0 itself sends no email and talks to no chat: this is what you build that on.

It is for whoever has the project and for their programs, not for the project's clients; those have
their own page and [their own doors](client-api.md). To leave a *story* on your board instead, see
[cloud-api.md](cloud-api.md): it is another key.

## The key

Make one at **k0-board.com/app/projects.html**, in *API & webhooks* of the project. It is shown once.

- It belongs to **one project** and reaches **every request in it**, with the name and the email of who
  asked. Keep it on a server, never in a web page. **Revoke** stops it at once, files included: a key
  cannot make a link to a file that others open without it.
- It never shows what is inside: no story or K number, no plan, log or decision, no repository.
- Its name is what the history of a request says when the program changes something.

**Update k0 on every computer that has the board before you make the first key.** A k0 from before this
reads a correction or a closing, does not know what it is, and passes over it: the request then goes
back to how it was, for you and for the client.

## Calling

Every call is a `POST` with a JSON body to `https://pegjzrbsogextluajmjm.supabase.co/rest/v1/rpc/…`
and three headers. `apikey` is k0 Cloud's public key, the same for everybody; yours is `x-k0-key`.

```sh
curl -X POST https://pegjzrbsogextluajmjm.supabase.co/rest/v1/rpc/k0_ticket_create \
  -H 'apikey: sb_publishable_Q-kGvSLvbsxiFikQxO1UEA_QiDsCamH' \
  -H "x-k0-key: $K0_KEY" \
  -H 'content-type: application/json' \
  -d '{ "external_id": "form-88", "original": "The map is empty since yesterday.", "requester": "Anna" }'
```

`ticket` in the calls below is a request's `id` or its number, `"T12"`. Every call that changes
something answers with the whole request, as `k0_ticket_get` gives it. Your computer may be off: the
answer already counts the change, and the computer writes it on the board when it wakes up.

| Call | |
|---|---|
| `k0_ticket_list {status?, since?, after?, page_size?}` | `{tickets, next}`, the newest request first. `since` is a time in milliseconds, compared with `requested_at`; `page_size` is 50 and at most 100; `next`, when it is not null, goes in `after` for the page that follows |
| `k0_ticket_get {ticket}` | one request, with everything on it |
| `k0_ticket_create {original, title?, type?, module?, blocking?, blocking_scope?, requester?, requester_email?, external_id?}` | opens one. It has its number at once |
| `k0_ticket_comment {ticket, text, voice?, author?, comment?}` | adds a comment. `voice` is `owner` (when left out), `ai` or `client`; `author` is the key's name when left out, or who asked when the voice is `client` |
| `k0_ticket_update {ticket, title?, type?, module?, blocking?, blocking_scope?, links?}` | changes what is said and leaves the rest. `links` is the whole new list of addresses; an empty `type` or `module` takes it off |
| `k0_ticket_validate {ticket}` | says that it is fine: only for one that is *Online* or *Answered* |
| `k0_ticket_close {ticket}` | says that it is over, from any state but *Validated* |
| `k0_ticket_upload_path {ticket, file}`, `k0_ticket_attach {ticket, file, name?}` | a file, below |
| `k0_ticket_events {after?, page_size?}` | what happened, below |

**What is not there.** Nothing deletes a request: close it. Nothing reopens one: the client does, from
their page. A status is never chosen: `k0_ticket_update` refuses `status`, and `original` too, because
what was asked stays in the words it was asked in. Closing or validating a request does not move the
story behind it.

**Sent twice.** The same `external_id` in a project is the same request: the answer is the first one,
whatever else is said. `comment` and `file` are ids (UUIDs) you may make up for the same reason.
Validating, closing or correcting again what is already so changes nothing.

### The fields of a request

| | |
|---|---|
| `id`, `key` | its id, and its number |
| `status` | *New, Needs info, In evaluation, Accepted, Blocked, In progress, In release, Online, Answered, Validated, Closed* |
| `title`, `original` | what it is called, and what was asked (`original` is not in a list) |
| `type`, `module` | *Bug, Feature, Change, Question, Chore* or a type of the project; a module of the project. Empty when nobody said |
| `blocking`, `blocking_scope` | whether it stops somebody, and whom: `everyone` or `requester` |
| `requester`, `requester_email` | who asked. Given the email of somebody in the project, they find the request among their own |
| `source`, `external_id` | `api`, `portal`, `claude` or `import`; your own id for it, if you gave one |
| `requested_at` | in milliseconds, like every time here |
| `links` | `[{url, label}]`. The addresses in what a client writes get here by themselves: the first 50 of each text, of at most 2,000 characters each |
| `times` | `first_reply`, `taken_on` and `closed`, each `{at, after}`, `after` being how long it took, or null |
| `comments` | in a list, how many, with the `last_comment`; in a single request, `[{voice, author, text, at}]` |
| `attachments` | `[{id, name, mime, size, path, at}]`, only in a single request |
| `events` | its history, `[{kind, status, by, who, at}]`, only in a single request |

**Answers written by the AI are in there too**, with the voice `ai`. In k0 they are only shown on the
client's page; a program that forwards them sends them.

### Files

PNG, JPEG, WebP, GIF, HEIC, PDF and plain text, up to 10 MB. Make up an id for the file (a UUID), then:

1. `k0_ticket_upload_path {ticket, file}` → the path.
2. `POST /storage/v1/object/ticket-attachments/<path>` at the same address, with the file as the body, its
   `content-type`, and the same `apikey` and `x-k0-key`.
3. `k0_ticket_attach {ticket, file, name}`.

To read one: `GET /storage/v1/object/authenticated/ticket-attachments/<path>`, with the same two headers.

## What happened

| `type` | when | beside the request |
|---|---|---|
| `ticket.created` | a request is there | |
| `ticket.status` | its status changed | `from`, `to` |
| `ticket.updated` | a field changed | `changed`, the names of the fields |
| `ticket.comment` | somebody wrote | `comment` |
| `ticket.attachment` | a file arrived | `attachment` |

```json
{ "id": 1841, "type": "ticket.status", "at": 1797430542917, "from": "In progress", "to": "Online",
  "project": { "id": "…", "name": "Shop" },
  "ticket": { "key": "T12", "status": "Online", "title": "…", "original": "…" } }
```

The `ticket` is the request **as it is when you read it**, not as it was then, and null when it is gone.
What your own program does is in there too: a program that answers comments has to skip its own, by
their `author`.

There are two ways to hear of them.

### The stream, for a program nobody can reach

`k0_ticket_events {after}` → `{events, next, latest}`, oldest first. Keep `next` and send it as `after`
the next time: nothing is passed over. To begin from now and not from the beginning, send the
`latest` of the first answer. Events are kept for 90 days.

### Webhooks

In *API & webhooks*, give an address and choose what it hears about; a project has at most ten. Every
event is sent as a `POST` the moment it happens, or within a minute when there are many at once, in
the form above, with:

| Header | |
|---|---|
| `x-k0-signature` | `v1=` and the HMAC-SHA256, in hex, of `<x-k0-timestamp>.<the body, byte for byte>`, with the webhook's secret |
| `x-k0-timestamp` | when it was sent, in seconds: refuse what is more than a few minutes old |
| `x-k0-delivery` | the same when it is sent again: keep it to throw away what you already have |
| `x-k0-event` | the `type`, or `test` for **Send test**, whose `ticket` is null |

Answer with a `2xx` within 5 seconds, and do the work after. Anything else is tried again after 1, 5,
15, 30 and 60 minutes, then after 2, 4, 8 and 8 hours; a day after it happened the event is let go, and
only the Projects page says so. While an address fails it gets one message a minute, to see whether it
is back, and the others wait for it: they arrive together when it is. A redirect is not followed: it
counts as a failure. Events can arrive out of order: `id` grows with time. An event that was let go is still in the
stream.

The address has to be `https`, with a name that anybody on the internet can find: never a number,
never a name of an internal network. Of what it answers, only the number is kept.

## An example

Opens a request, then prints whatever happens in the project. Node 18 or later, nothing to install:
`K0_KEY=k0_… node follow.mjs`.

```js
// follow.mjs
const API = process.env.K0_API ?? 'https://pegjzrbsogextluajmjm.supabase.co'
const PUBLIC = process.env.K0_PUBLIC ?? 'sb_publishable_Q-kGvSLvbsxiFikQxO1UEA_QiDsCamH'

async function k0(call, body = {}) {
  const r = await fetch(`${API}/rest/v1/rpc/${call}`, {
    method: 'POST',
    headers: { apikey: PUBLIC, 'x-k0-key': process.env.K0_KEY, 'content-type': 'application/json' },
    body: JSON.stringify(body)
  })
  const answer = await r.json()
  if (!r.ok) throw new Error(answer.message)
  return answer
}

let { latest: after } = await k0('k0_ticket_events')
const mine = await k0('k0_ticket_create', { external_id: 'hello-1', original: 'Hello from a program.' })
console.log(`${mine.key} is ${mine.status}`)

while (true) {
  const { events, next } = await k0('k0_ticket_events', { after })
  for (const e of events) console.log(e.type, e.ticket?.key, e.comment?.text ?? e.to ?? '')
  after = next
  await new Promise(done => setTimeout(done, 5000))
}
```

And a webhook that believes only k0: `K0_SECRET=whsec_… node listen.mjs`.

```js
// listen.mjs
import { createServer } from 'node:http'
import { createHmac, timingSafeEqual } from 'node:crypto'

createServer(async (req, res) => {
  const parts = []
  for await (const part of req) parts.push(part)
  const body = Buffer.concat(parts)
  const at = req.headers['x-k0-timestamp'] ?? ''
  const good = Buffer.from('v1=' + createHmac('sha256', process.env.K0_SECRET).update(at + '.').update(body).digest('hex'))
  const said = Buffer.from(req.headers['x-k0-signature'] ?? '')
  const fresh = Math.abs(Date.now() / 1000 - Number(at)) < 300
  if (!fresh || said.length !== good.length || !timingSafeEqual(said, good)) return res.writeHead(401).end()
  res.writeHead(204).end()
  const event = JSON.parse(body)
  console.log(event.type, event.ticket?.key ?? '')
}).listen(process.env.PORT ?? 8787)
```

## Limits

| | |
|---|---|
| One key | 60 changes and 300 reads a minute; 100 files a day |
| A request | 20,000 characters, a title of 200, 50 links, 20 files |
| A comment | 10,000 characters |
| A project | 10 webhooks; 1 GB of files, all its requests together |

## When it is not a 200

The body is `{"message": "…"}`, a sentence that says what to put right.

| | |
|---|---|
| `400` | something is missing, too long or not one of the choices. From Storage: the file was refused |
| `401` | the key is wrong, revoked or of another kind, or the account is not open |
| `404` | no such request in this project; a file that has not arrived; a call or a field that does not exist |
| `409` | it cannot be done from the status it is in, or the id belongs to something else |
| `410` | the project of this key is gone |
| `429` | too many, for now |

## How it is put together

`supabase/migrations/20261216200000_k0_tickets_api.sql`. Like a client, a program only adds rows: the
computer with the board reads them (`settle_tickets` in `core/src/tickets.rs`), and until then
`k0_ticket_now` counts them in. The stream (`ticket_feed`) is written by a trigger on `records` that
compares what a client would see with how it looked the last time, so a computer that sends the same
row again makes no event. It holds references and no words. The line is written whatever happens to the
webhooks.

The database writes and signs what a webhook sends, with a secret kept in Supabase Vault, and hands it
to the function `supabase/functions/webhook`, which carries it out, follows no redirect and brings back
the number of the answer and nothing else. `pg_cron` reads those numbers every minute and sends what is
due; k0 on your computer talks to none of those addresses.

Two limits to know. A name that points at a private address passes the check on the address: it would
be looked for from where the functions run, not from the database, and all that could come back is a
number. And the way out of the database (`pg_net`) is shared with the emails k0 Cloud sends: an address
that hangs can hold it for 5 seconds, which is why one in trouble gets a single message at a time.

### Putting it online, and taking it back

The function first, then the migrations, in order: `supabase functions deploy webhook` (it uses the
secret `K0_HOOK_SECRET`, as `notify` does), then `20261216180000`, `20261216190000` and `20261216200000`. Then try that a
key reads a file: it is allowed by the name Storage gives to that operation, and a Storage that called it
something else would refuse, never let too much through.

To take it back: `supabase/rollback/20261216200000_k0_tickets_api.sql`, which says what is lost and what stays.

To try it: `sh supabase/tests/tickets_api.sh`, `ticket_now.sh` and `rollback.sh` in the same folder, against a Supabase on your own
computer; the top of each file says what it needs.
