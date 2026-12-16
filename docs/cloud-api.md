# Leaving a story from outside

A program of yours — an assistant that takes notes, a form, a script on a server — can put a story
on your k0 board, even while your computer is off. The story waits in k0 Cloud and lands in
**Backlog**, in the repository you named, within a few seconds of k0 running. Nothing starts it:
discussing, planning and working on it happen in k0.

For the requests of a client, which are not stories, there is another key and other calls:
[tickets-api.md](tickets-api.md).

## The key

Make one at **k0-board.com/app/keys.html**, signed in with the same account as k0. It is shown once.
Keep it on a server, never in a web page: whoever has it can leave stories on your board.

A key can leave stories, ask what became of them, and list the names and git addresses of your
repositories. It cannot read the board, change a story or start a session. **Revoke** on the same
page stops it at once; stories it had already left still arrive.

## Calling

Every call is a `POST` with a JSON body to `https://pegjzrbsogextluajmjm.supabase.co/rest/v1/rpc/…`
and three headers. `apikey` is k0 Cloud's public key, the same for everybody; yours is `x-k0-key`.

```sh
curl -X POST https://pegjzrbsogextluajmjm.supabase.co/rest/v1/rpc/k0_deposit_story \
  -H 'apikey: sb_publishable_Q-kGvSLvbsxiFikQxO1UEA_QiDsCamH' \
  -H "x-k0-key: $K0_KEY" \
  -H 'content-type: application/json' \
  -d '{
    "external_id": "note-412",
    "repository": "my-shop",
    "title": "Winter Opening Hours",
    "body": "TLDR: The shop closes at six from November.\n\nOn the contact page and in the footer.",
    "prompt": "Change the opening hours for the winter.",
    "lang": "en"
  }'
```

```json
{ "status": "waiting", "key": "K1800", "external_id": "note-412", "repository": "my-shop" }
```

### `k0_deposit_story`

| Field | |
|---|---|
| `external_id` | required, up to 200 characters: your own id for this story. Sent again, it makes no second story: the answer is the first one, whatever else the request says |
| `repository` | required: its name as k0 shows it, or its git address (`github.com/you/my-shop`) |
| `title` | at most 4 words and 60 characters; k0 joins them with dashes. Left out, k0 makes one from the first words of the text |
| `body`, `prompt` | at least one of the two, up to 50,000 characters each: what the story says, and what its session is told first. Kept exactly as sent |
| `lang` | the language of the text, such as `en` |

The answer's `status` is:

- **`waiting`** — kept, and `key` is already the story's number on the board;
- **`created`** — it is on the board (only when the same `external_id` is sent again);
- **`refused`** — not kept, and `reason` says why: no repository has that name, two share it, the
  title is too long. Put it right and send it again with the same `external_id`.

### `k0_deposit_status`

`{"external_id": "note-412"}` → the same answer, `waiting` or `created`, or `unknown` for an id that
was never accepted.

### `k0_deposit_repositories`

`{}` → `[{"name": "my-shop", "remote": "github.com/you/my-shop"}]`. Two repositories with the same
name are told apart by `remote`. The list is what your computers last sent up; a repository no
computer has any more can still be on it, and a story left for it goes on waiting.

### When it is not a 200

| | |
|---|---|
| `401` | the key is wrong or revoked, or the account is not open |
| `429` | more than 30 stories in a minute, or 500 in a day, with one key |

## On the board

The story is an ordinary one, with a line in its Log saying which key left it and when. Once it is
there, k0 Cloud deletes the copy of its text that was waiting; the story itself goes up with the
rest of your board.

When a story cannot be written, `GET /api/cloud` on your computer says why in `deposits_error`, and
k0 tries again at the next round.
