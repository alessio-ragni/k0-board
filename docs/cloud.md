# k0 Cloud — where everything is, and how to run it

The design is in the README, under *How it is put together*; the tables are in `database.md`. This
page is the other half: the accounts, the switches and the chores, so that nobody has to work out
again where a key lives or how somebody is let in.

## The pieces

| What | Where | Owned by |
|---|---|---|
| Database, sign-in, row-level rules | Supabase project `k0-board` (ref `pegjzrbsogextluajmjm`, eu-west-1) | the Supabase organisation that holds the other projects |
| Schema | `supabase/migrations/*.sql`, applied with `supabase db push` | this repository |
| Sign-in settings (redirects, providers) | `supabase/config.toml`, and the project's Auth settings | this repository + the Supabase dashboard |
| Sign in with GitHub | OAuth app **k0** on the GitHub account `alessio-ragni` (Settings → Developer settings → OAuth Apps) | alessio-ragni |
| Sign in with Google | Google Cloud project **k0-board**, Google Auth Platform → client **k0 sign-in** (Web application) | the ISH Consulting Google account |
| Secrets for development | `~/.config/k0-cloud/.env`, mode 600, never in a repository | the machine |
| The board's own copy of a sign-in | `~/.k0/cloud.json`, mode 600 | each user's machine |
| Read-only board and admin page | `site/app/`, static, deployed with the site at `k0-board.com/app/` | this repository |
| Domain | `k0-board.com`, registered at Namecheap, which also serves its DNS (BasicDNS, *Advanced DNS* tab). `www` answers with a permanent redirect to the bare domain | the Namecheap account |
| Waitlist and sign-in emails | Supabase edge function `notify` (`supabase/functions/notify`), called by the database on every early-access request and every account waiting for approval; sends through Resend from `hello@mail.k0-board.com` | Resend team "ISH CONSULTING SRL", domain `mail.k0-board.com`, a sending-only key |
| `hello@k0-board.com` | Namecheap's free email forwarding (domain → *Advanced DNS* → *Mail settings: Email Forwarding*) sends it on to the owner's Gmail as it is; answering from there answers the sender. Nothing is stored on the way | the Namecheap account |
| The site's hosting | Firebase Hosting, site **k0-board** in the Google Cloud project `k0-board` (the same one as Google sign-in), configured by `firebase.json` at the root of this repository. `https://k0-board.web.app` always serves the same release as `k0-board.com` | the ISH Consulting Google account |

Both OAuth apps send people back to the same place: `https://pegjzrbsogextluajmjm.supabase.co/auth/v1/callback`.
Supabase then sends them on to k0 on their own machine (`http://k0.localhost:4319/auth/callback`)
or to the site; those addresses are the redirect allow-list in `supabase/config.toml`.

## What is in `~/.config/k0-cloud/.env`

`SUPABASE_PROJECT_REF`, `SUPABASE_URL`, `SUPABASE_PUBLISHABLE_KEY` (public, it is in the code too),
`SUPABASE_DB_PASSWORD`, `SUPABASE_SERVICE_ROLE_KEY` (bypasses every rule — admin scripts only),
`K0_GITHUB_CLIENT_ID`, `K0_GITHUB_SECRET`, `K0_GOOGLE_CLIENT_ID`, `K0_GOOGLE_SECRET`, `RESEND_API_KEY`
(sending only, only from `mail.k0-board.com`), `K0_HOOK_SECRET` (what the database shows the `notify`
function; also kept in Supabase Vault as `k0_hook_secret`).

The `notify` function's own secrets live in Supabase (`supabase secrets list`): `RESEND_API_KEY`,
`K0_HOOK_SECRET` and `K0_NOTIFY_EMAIL`, the address that gets told about new requests.

Load it with `set -a; . ~/.config/k0-cloud/.env; set +a` before any `supabase` command that needs it.

## Chores

**Letting somebody in.** They sign in once (from k0 or from `k0-board.com/app/`), which creates
their account as waiting. An admin approves them on `k0-board.com/app/admin.html`. Until the site
is online the same thing is one call:

```bash
set -a; . ~/.config/k0-cloud/.env; set +a
curl -sS -X PATCH "$SUPABASE_URL/rest/v1/accounts?email=eq.someone@example.com" \
  -H "apikey: $SUPABASE_SERVICE_ROLE_KEY" -H "Authorization: Bearer $SUPABASE_SERVICE_ROLE_KEY" \
  -H 'content-type: application/json' -d '{"approved": true}'
```

`"is_admin": true` in the same body makes somebody an admin.

**Changing the schema.** A new file in `supabase/migrations/`, then `supabase db push -p "$SUPABASE_DB_PASSWORD"`.
Never edit a migration that has already been pushed.

**Changing sign-in settings.** Edit `supabase/config.toml` and say why in the comment beside it.
`supabase config push` applies the auth part and then fails on storage with CLI 2.106; the
reliable way is the Management API with the CLI's token (`~/.supabase/access-token`):
`PATCH https://api.supabase.com/v1/projects/pegjzrbsogextluajmjm/config/auth`.

**Changing the emails.** Edit `supabase/functions/notify/index.js` and run
`supabase functions deploy notify --project-ref pegjzrbsogextluajmjm --use-api`.

**Rotating a secret.** Generate the new one where it lives (GitHub app page, Google client page,
Supabase dashboard), put it in `~/.config/k0-cloud/.env`, and push it to Supabase's Auth settings
the same way. Nothing in the repository changes.

**Putting the site online.** `npm run site:deploy` publishes `site/` to Firebase Hosting from this
machine and then checks the live site answers for every address in the sitemap; the release runs it.
There is no key anywhere: it uses gcloud signed in as the ISH Consulting account under
`~/.config/gcloud-ish`. By hand:

```bash
GOOGLE_APPLICATION_CREDENTIALS=~/.config/gcloud-ish/application_default_credentials.json \
GOOGLE_CLOUD_QUOTA_PROJECT=k0-board npx -y firebase-tools@15.35.0 deploy --only hosting --project k0-board
```

`K0_SITE_URL=https://k0-board.web.app npm run site:deploy` checks Firebase's own address instead of
the domain. Every release is kept: console → Hosting → Release history → Rollback.

A page that does not exist is answered with `site/404.html` and a 404, which Firebase does by itself.

**The DNS.** On Namecheap: apex `A` → `199.36.158.100` and `www` `CNAME` → `k0-board.web.app`
(Firebase), `TXT hosting-site=k0-board` and the two `_acme-challenge` TXT records Firebase renews its
certificate with, `_dmarc`, and the three Resend records under `mail.` (`resend._domainkey.mail`,
`send.mail`, `rsend.mail`) that sending needs. Mail settings are *Email Forwarding*, which brings its
own `MX` and SPF records and leaves no room for an `MX` on `mail.`: nothing receives mail there, and
nobody needs to — every email k0 sends carries Reply-To `hello@k0-board.com`. Firebase lists what it expects under Hosting → the domain → *View DNS*.

## How it was tested

The waitlist emails were tried with Resend's test address `delivered@resend.dev`: the request was
saved, the function answered `ok`, and the notice reached the owner's inbox (not spam). Mail to
`hello@k0-board.com` was tried after the move to Namecheap's forwarding: it reached the owner's inbox.

Google sign-in is **In production** since 17 October 2026: anybody with a Google account can sign
in (and then waits to be approved). The consent screen points at `k0-board.com`, its privacy page and
its terms.
