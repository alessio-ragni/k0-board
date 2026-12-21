#!/bin/sh
# A problem reported from k0, against a real Supabase on this computer (never the one online): who may
# report one, what whoever reported sees after, and the log that goes after seven days. Needs Docker,
# the supabase CLI, psql, curl and node.
#
#   supabase start -x studio,imgproxy,edge-runtime,logflare,vector,realtime,mailpit,postgres-meta
#   sh supabase/tests/problem_reports.sh
#   supabase stop --no-backup
set -eu
(set +B) 2>/dev/null && set +B
cd "$(dirname "$0")/../.."

[ -n "${API_URL:-}" ] || eval "$(supabase status -o env 2>/dev/null | grep -E '^(API_URL|DB_URL|ANON_KEY|JWT_SECRET|SERVICE_ROLE_KEY)=')"
case "$API_URL" in http://127.0.0.1:*|http://localhost:*) ;; *) echo "not a local Supabase: $API_URL" >&2; exit 1 ;; esac

TMP=$(mktemp -d)
BAD=0
sql() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "$1"; }
is() { [ $# = 3 ] || { echo "FAIL $1: $# words"; BAD=1; return; }; if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected <$3>, got <$2>"; BAD=1; fi; }
field() { node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>{let v=JSON.parse(t);for(const k of process.argv[1].split("."))v=v?.[k];console.log(typeof v==="object"?JSON.stringify(v):String(v))})' "$1"; }
uid() { node -p 'crypto.randomUUID()'; }
call() { curl -sS -o "$TMP/body" -w '%{http_code}' -X POST "$API_URL/rest/v1/rpc/$2" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $1" -H 'content-type: application/json' -d "$3" > "$TMP/code"; cat "$TMP/body"; }
no() {
  GOT=$(call "$4" "$5" "$6"); CODE=$(cat "$TMP/code")
  case "$CODE $GOT" in "$2 "*"$3"*) echo "ok   $1" ;; *) echo "FAIL $1: expected $2 <$3>, got $CODE <$GOT>"; BAD=1 ;; esac
}
person() {
  ID=$(uid)
  sql "insert into auth.users (id, aud, role, email, raw_user_meta_data, raw_app_meta_data) values ('$ID', 'authenticated', 'authenticated', '$1', '{\"full_name\":\"$2\"}', '{\"provider\":\"google\"}')"
  node -e 'const c=require("crypto"),b=o=>Buffer.from(JSON.stringify(o)).toString("base64url");const h=b({alg:"HS256",typ:"JWT"})+"."+b({sub:process.argv[1],aud:"authenticated",role:"authenticated",exp:Math.floor(Date.now()/1000)+3600});console.log(h+"."+c.createHmac("sha256",process.argv[2]).update(h).digest("base64url"))' "$ID" "$JWT_SECRET"
}
# The emails are counted instead of sent: the function is put back at the end.
NOTIFY=$(sql "select pg_get_functiondef('k0_notify(jsonb)'::regprocedure)")
clean() { sql "delete from problem_inbox; delete from auth.users where email like '%@report.test'; drop table if exists told"; }
trap 'clean; printf '%s;\n' "$NOTIFY" | psql "$DB_URL" -q; rm -rf "$TMP"' EXIT; clean
sql "create table told (said jsonb); create or replace function k0_notify(payload jsonb) returns void language sql security definer set search_path = public as 'insert into told values (payload)'"
told() { sql "select count(*) from told where said->>'kind' = 'problem'"; }

OWNER=$(person owner@report.test Alessio); ANNA=$(person anna@report.test 'Anna Verdi'); BEA=$(person bea@report.test Bea)
sql "update accounts set approved = true where email = 'owner@report.test'"
id() { sql "select id from accounts where email = '$1@report.test'"; }
WS=$(sql "select id from workspaces where owner_id = '$(id owner)'")
SPACE=$(uid)
sql "insert into records (workspace_id, kind, uid, data) values ('$WS', 'space', '$SPACE', '{\"name\":\"k0\"}')"
report() { call "$1" k0_report_problem "{\"request\":\"$2\",\"file\":\"$3\",\"note\":\"$4\",\"version\":\"1.5.0\",\"os\":\"macOS 26.6 (aarch64)\"}"; }
send() { curl -sS -o /dev/null -w '%{http_code}' -X POST "$API_URL/storage/v1/object/ticket-attachments/$2" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $1" -H 'content-type: text/plain' --data-binary "$3"; }
S="\"space\":\"$SPACE\""

echo '-- reporting'
T=$(uid); F=$(uid)
no "nobody takes them until a project is chosen" 503 'not taking reports yet' "$ANNA" k0_report_problem "{\"request\":\"$T\",\"file\":\"$F\"}"
sql "insert into problem_inbox (space_uid) values ('$SPACE')"
no "not without an account" 401 '' "$ANON_KEY" k0_report_problem "{\"request\":\"$T\",\"file\":\"$F\"}"
no "nor without an id" 400 'needs an id' "$ANNA" k0_report_problem '{"request":null,"file":null}'
A=$(report "$ANNA" "$T" "$F" 'The map is <b>empty</b>')
P=$(printf %s "$A" | field path)
is "somebody not let in yet has a number" "$(printf %s "$A" | field key | cut -c1)/$(printf %s "$A" | field space)" "T/$SPACE"
is "and is in the project, seeing only their own" "$(sql "select sees from space_members where account_id = '$(id anna)'")" own
is "the path is that of its file" "$P" "$WS/$T/$F"
is "one email, with the number, who and the note" "$(sql "select said->>'key', said->>'email', said->>'name', said->>'note', said->>'from', said->>'address' from told")" "$(printf %s "$A" | field key)|anna@report.test|Anna Verdi|The map is <b>empty</b>|k0 1.5.0 on macOS 26.6 (aarch64)|$SPACE/$T"
report "$ANNA" "$T" "$F" 'Something else' >/dev/null
is "sent twice it is one, and one email" "$(sql "select count(*) from records where kind = 'ticket' and data->>'space_uid' = '$SPACE'")/$(told)" 1/1
is "the log goes up" "$(send "$ANNA" "$P" 'k0 1.5.0')" 200
is "and once is enough" "$(send "$ANNA" "$P" 'k0 1.5.0')" 400
call "$ANNA" k0_client_attach "{$S,\"ticket\":\"$T\",\"file\":\"$F\",\"name\":\"k0-report.txt\"}" >/dev/null
V=$(call "$ANNA" k0_client_ticket "{$S,\"ticket\":\"$T\"}")
is "she finds it, with what she wrote" "$(printf %s "$V" | field original)" 'The map is <b>empty</b>'
is "a bug, with its log" "$(printf %s "$V" | field type)/$(printf %s "$V" | field attachments.0.name)/$(printf %s "$V" | field attachments.0.mime)" 'Bug/k0-report.txt/text/plain'
is "text is saved as text, whatever it is called" "$(sql "select k0_file_name('page.html', 'text/plain')")" page.html.txt

echo '-- only one’s own'
U=$(uid)
B=$(report "$BEA" "$U" "$(uid)" '')
is "with no note it says where it comes from" "$(call "$BEA" k0_client_tickets "{$S}" | field 0.title)" 'No note. Sent from k0 1.5.0 on macOS 26.6 (aarch64).'
is "each sees one" "$(call "$ANNA" k0_client_tickets "{$S}" | field length)/$(call "$BEA" k0_client_tickets "{$S}" | field length)" 1/1
no "and not the other" 404 'no such request' "$BEA" k0_client_ticket "{$S,\"ticket\":\"$T\"}"
no "nor may take its id" 409 'another request' "$BEA" k0_report_problem "{\"request\":\"$T\",\"file\":\"$(uid)\"}"
report "$OWNER" "$(uid)" "$(uid)" 'Mine' >/dev/null
is "whoever runs k0 may report too, and sees them all" "$(call "$OWNER" k0_client_tickets "{$S}" | field length)" 3
is "without becoming one of the people" "$(sql "select count(*) from space_members where account_id = '$(id owner)'")" 0
for n in 1 2 3 4 5 6 7 8 9; do report "$BEA" "$(uid)" "$(uid)" "n$n" >/dev/null; done
no "ten an hour" 429 'Too many requests' "$BEA" k0_report_problem "{\"request\":\"$(uid)\",\"file\":\"$(uid)\"}"
sql "update space_members set removed_at = now() where account_id = '$(id bea)'"
no "somebody shut out stays out" 403 'can no longer report' "$BEA" k0_report_problem "{\"request\":\"$(uid)\",\"file\":\"$(uid)\"}"

echo '-- seven days'
is "nothing is due at first" "$(sql "select k0_reports_due()")" '{}'
O=$(uid)
curl -sS -o /dev/null -X POST "$API_URL/storage/v1/object/ticket-attachments/$WS/$T/$O" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $ANNA" -H 'content-type: application/pdf' --data-binary x
call "$ANNA" k0_client_attach "{$S,\"ticket\":\"$T\",\"file\":\"$O\",\"name\":\"mine.pdf\"}" >/dev/null
sql "update problem_files set at = now() - interval '8 days' where file = '$F'"
is "then the log, and nothing else" "$(sql "select k0_reports_due()")" "{$P}"
no "nobody signed in sweeps" 403 'permission denied' "$ANNA" k0_reports_swept "{\"paths\":[\"$P\"]}"
# The function itself, run here with this Supabase's own keys.
SUPABASE_URL=$API_URL SUPABASE_SERVICE_ROLE_KEY=$SERVICE_ROLE_KEY K0_HOOK_SECRET=pass P="$P" node --input-type=module -e '
  let serve; globalThis.Deno = { env:{ get:k => process.env[k] }, serve:f => { serve = f } }
  await import(process.cwd() + "/supabase/functions/sweep/index.js")
  const ask = (secret, body) => serve(new Request("http://x", { method:"POST", headers:{ "x-k0-hook":secret }, body:JSON.stringify(body) })).then(async r => r.status + " " + await r.text())
  console.log(await ask("wrong", { paths:[process.env.P] })); console.log(await ask("pass", {})); console.log(await ask("pass", { paths:[process.env.P] }))
' > "$TMP/sweep"
is "only with the secret, and with something to do" "$(tr '\n' '|' < "$TMP/sweep")" '401 no|400 paths|200 ok|'
is "the file is gone, the other stays" "$(sql "select string_agg(name, ' ') from storage.objects where name like '$WS/$T/%'")" "$WS/$T/$O"
is "every computer hears of it" "$(sql "select deleted, data, machine from records where uid = '$F'")" 't|{}|portal'
is "the request stays, with her own file" "$(call "$ANNA" k0_client_ticket "{$S,\"ticket\":\"$T\"}" | field attachments | grep -c 'mine.pdf')/$(call "$ANNA" k0_client_ticket "{$S,\"ticket\":\"$T\"}" | field attachments | grep -c 'k0-report')" 1/0
is "and is not asked for again" "$(sql "select k0_reports_due()")" '{}'
sql "insert into records (workspace_id, kind, uid, data, changed_at, machine) values ('$WS', 'ticket_attachment', '$F', '{\"name\":\"old\"}', 1, 'mac') on conflict (workspace_id, kind, uid) do update set data = excluded.data, deleted = false, changed_at = excluded.changed_at, machine = excluded.machine"
is "a computer that was off cannot bring it back" "$(sql "select deleted from records where uid = '$F'")" t
is "the round is there, every hour" "$(sql "select schedule from cron.job where jobname = 'k0-problem-logs'")" '17 * * * *'
exit $BAD
