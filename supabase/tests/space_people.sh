#!/bin/sh
# The people of a project against a real Supabase on this computer (never the one online): links,
# coming in, what each one sees, requests, files, limits. Everything goes over HTTP, as the pages do
# it. Needs Docker, the supabase CLI, psql, curl and node.
#
#   supabase start -x studio,imgproxy,edge-runtime,logflare,vector,realtime,mailpit,postgres-meta
#   sh supabase/tests/space_people.sh
#   supabase stop --no-backup
set -eu
# The sh of a Mac would otherwise take the braces of the JSON below for its own.
(set +B) 2>/dev/null && set +B
cd "$(dirname "$0")/../.."

[ -n "${API_URL:-}" ] || eval "$(supabase status -o env 2>/dev/null | grep -E '^(API_URL|DB_URL|ANON_KEY|JWT_SECRET)=')"
case "$API_URL" in http://127.0.0.1:*|http://localhost:*) ;; *) echo "not a local Supabase: $API_URL" >&2; exit 1 ;; esac

TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
BAD=0
sql() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "$1"; }
is() { [ $# = 3 ] || { echo "FAIL $1: $# words"; BAD=1; return; }; if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected <$3>, got <$2>"; BAD=1; fi; }
has() { case "$2" in *"$3"*) echo "ok   $1" ;; *) echo "FAIL $1: no <$3> in <$2>"; BAD=1 ;; esac; }
hasnt() { case "$2" in *"$3"*) echo "FAIL $1: <$3> is in <$2>"; BAD=1 ;; *) echo "ok   $1" ;; esac; }
field() { node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>{let v=JSON.parse(t);for(const k of process.argv[1].split("."))v=v?.[k];console.log(typeof v==="object"?JSON.stringify(v):String(v))})' "$1"; }
uid() { node -p 'crypto.randomUUID()'; }
# call <token> <function> <json>: the answer, and its status in $TMP/code.
call() { curl -sS -o "$TMP/body" -w '%{http_code}' -X POST "$API_URL/rest/v1/rpc/$2" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $1" -H 'content-type: application/json' -d "$3" > "$TMP/code"; cat "$TMP/body"; }
# no <what> <status> <words> <token> <function> <json>
no() { R=$(call "$4" "$5" "$6"); is "$1" "$(cat "$TMP/code")" "$2"; has "  and says why" "$R" "$3"; }

# Only Google and GitHub sign anybody in, so the people are made here and their tokens signed with
# this computer's own secret.
person() { # <email> <name>: makes the account, prints its token
  ID=$(uid)
  sql "insert into auth.users (id, aud, role, email, raw_user_meta_data, raw_app_meta_data) values ('$ID', 'authenticated', 'authenticated', '$1', '{\"full_name\":\"$2\"}', '{\"provider\":\"google\"}')"
  node -e 'const c=require("crypto"),b=o=>Buffer.from(JSON.stringify(o)).toString("base64url");const h=b({alg:"HS256",typ:"JWT"})+"."+b({sub:process.argv[1],aud:"authenticated",role:"authenticated",exp:Math.floor(Date.now()/1000)+3600});console.log(h+"."+c.createHmac("sha256",process.argv[2]).update(h).digest("base64url"))' "$ID" "$JWT_SECRET"
}
clean() { sql "delete from auth.users where email like '%@people.test'"; }
clean
OWNER=$(person owner@people.test Owner); ANNA=$(person anna@people.test 'Anna Verdi'); BEA=$(person bea@people.test bea@people.test); OUT=$(person out@people.test Out)
sql "update accounts set approved = true where email in ('owner@people.test', 'out@people.test')"
id() { sql "select id from accounts where email = '$1@people.test'"; }
WS=$(sql "select id from workspaces where owner_id = '$(id owner)'")
SPACE=$(uid); OTHER=$(uid)
sql "insert into records (workspace_id, kind, uid, data) values
  ('$WS', 'space', '$SPACE', '{\"name\":\"Shop\",\"repos\":[\"secret-repo\"],\"modules\":[{\"name\":\"Map\",\"hint\":\"secret-hint\"}]}'),
  ('$WS', 'space', '$OTHER', '{\"name\":\"Other\"}')"
S="\"space\":\"$SPACE\""

echo '-- links'
I=$(call "$OWNER" k0_new_invite "{$S}"); CODE=$(printf "%s" "$I" | field code)
is "a new link shows everything" "$(printf "%s" "$I" | field sees)" all
is "and lasts 30 days" "$(sql "select expires_at::date - created_at::date from space_invites where code = '$CODE'")" 30
OWN=$(call "$OWNER" k0_new_invite "{$S,\"sees\":\"own\"}" | field code)
no "somebody else cannot make one" 404 'no such project' "$OUT" k0_new_invite "{$S}"
no "nor read who is in" 403 'not a member' "$OUT" k0_people "{\"ws\":\"$WS\"}"
no "an invented code opens nothing" 404 'does not exist' "$ANNA" k0_join '{"code":"nope"}'

is "the page names the project before anybody signs in" "$(call "$ANON_KEY" k0_invite "{\"code\":\"$CODE\"}")" '{"name": "Shop", "trouble": null}'

echo '-- coming in'
is "in at once, with the name of the project" "$(call "$ANNA" k0_join "{\"code\":\"$CODE\"}" | field name)" Shop
call "$ANNA" k0_join "{\"code\":\"$CODE\"}" >/dev/null
call "$BEA" k0_join "{\"code\":\"$OWN\"}" >/dev/null
is "twice is once" "$(sql "select joined from space_invites where code = '$CODE'")" 1
P=$(call "$OWNER" k0_people "{\"ws\":\"$WS\"}")
is "the owner sees both" "$(printf "%s" "$P" | field people.length)" 2
is "and what one sees" "$(printf "%s" "$P" | field people.1.sees)" own
is "the owner's own link does not make them a client" "$(call "$OWNER" k0_join "{\"code\":\"$CODE\"}" | field own)" true
ME=$(call "$ANNA" k0_me '{}')
is "still not a user of k0" "$(printf "%s" "$ME" | field approved)" false
is "but somebody's client" "$(printf "%s" "$ME" | field projects.0.name)" Shop
AWS=$(printf "%s" "$ME" | field workspace)
is "no row of the board is theirs to read" "$(curl -sS "$API_URL/rest/v1/records?select=uid" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $ANNA")" '[]'
W=$(curl -sS -o /dev/null -w '%{http_code}' -X POST "$API_URL/rest/v1/records" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $ANNA" -H 'content-type: application/json' -d "{\"workspace_id\":\"$AWS\",\"kind\":\"story\",\"uid\":\"$(uid)\"}")
is "nor to write, not even in a board of their own" "$W" 403
for T in space_members space_invites client_acts; do
  is "$T is closed" "$(curl -sS -o /dev/null -w '%{http_code}' "$API_URL/rest/v1/$T?select=*" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $OWNER")" 403
done
no "nobody signed in reads nothing" 401 'permission denied' "$ANON_KEY" k0_client_tickets "{$S}"
no "a helper is not a door" 403 'permission denied' "$ANNA" k0_client_row "{\"ws\":\"$WS\",\"row_kind\":\"story\",\"row_uid\":\"$(uid)\",\"row_data\":{}}"

echo '-- asking'
A=$(uid); ASK="{$S,\"request\":\"$A\",\"original\":\"  The map is blank\\nsince yesterday\",\"blocking\":true,\"blocking_scope\":\"everyone\",\"module\":\"Map\"}"
R=$(call "$ANNA" k0_client_ask "$ASK")
is "it has its number at once" "$(printf "%s" "$R" | field key)" T1
is "and is New" "$(printf "%s" "$R" | field status)" New
is "named by its first line" "$(printf "%s" "$R" | field title)" 'The map is blank'
is "sent twice it is one" "$(call "$ANNA" k0_client_ask "$ASK" | field key) $(sql "select count(*) from records where workspace_id = '$WS' and kind = 'ticket'")" 'T1 1'
no "nobody else takes its id" 409 'another request' "$BEA" k0_client_ask "$ASK"
B=$(uid); is "the next one" "$(call "$BEA" k0_client_ask "{$S,\"request\":\"$B\",\"original\":\"Mine\"}" | field key)" T2
no "an empty one" 400 'Write what' "$ANNA" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\" \"}"
node -e 'console.log(JSON.stringify({space:process.argv[1],request:process.argv[2],original:"x".repeat(20001)}))' "$SPACE" "$(uid)" > "$TMP/long"
no "one too long" 400 'too long' "$ANNA" k0_client_ask "@$TMP/long"
no "a module it has not" 400 'no such module' "$ANNA" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\"x\",\"module\":\"Nope\"}"
no "blocking, but whom" 400 'who it blocks' "$ANNA" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\"x\",\"blocking\":true}"
no "somebody who is not in" 403 'not in this project' "$OUT" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\"x\"}"
no "another project of the same board" 403 'not in this project' "$ANNA" k0_client_tickets "{\"space\":\"$OTHER\"}"

echo '-- seeing'
tickets() { call "$1" k0_client_tickets "{$S}" | field length; }
one() { call "$1" k0_client_ticket "{$S,\"ticket\":\"$2\"}"; }
is "everything" "$(tickets "$ANNA")" 2
is "only their own" "$(tickets "$BEA")" 1
no "not even by its id" 404 'no such request' "$BEA" k0_client_ticket "{$S,\"ticket\":\"$A\"}"
no "nor a comment on it" 404 'no such request' "$BEA" k0_client_comment "{$S,\"ticket\":\"$A\",\"comment\":\"$(uid)\",\"said\":\"x\"}"
call "$OWNER" k0_set_person "{$S,\"account\":\"$(id bea)\",\"sees\":\"all\"}" >/dev/null
is "until the owner says so" "$(tickets "$BEA")" 2
no "a client does not say so" 404 'no such project' "$BEA" k0_set_person "{$S,\"account\":\"$(id bea)\",\"sees\":\"all\"}"
# What the computer wrote back, with everything a client must not read.
sql "update records set changed_at = 5, data = data || '{\"project_path\":\"/secret-path\",\"story_id_uid\":\"$(uid)\",\"held_status\":\"secret-held\",\"plan\":\"secret-plan\",\"prompt\":\"secret-prompt\",\"log\":\"secret-log\",\"requester\":\"anna@people.test\"}' where uid = '$A'"
call "$ANNA" k0_client_comment "{$S,\"ticket\":\"$A\",\"comment\":\"$(uid)\",\"said\":\"And here too\"}" >/dev/null
V="$(one "$BEA" "$A") $(call "$BEA" k0_client_tickets "{$S}") $(call "$BEA" k0_client_spaces '{}')"
for WORD in secret project_path story_id requester_id people.test "$(id anna)"; do hasnt "never: $WORD" "$V" "$WORD"; done
is "the fields of a request, and no other" "$(one "$BEA" "$A" | node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>console.log(Object.keys(JSON.parse(t)).sort().join(" ")))')" \
  'attachments blocking blocking_scope comments events id key last_comment links mine module original requested_at requester status times title type unread'
is "who wrote a comment is a name" "$(one "$BEA" "$A" | field comments.0.author)" 'Anna Verdi'

echo '-- it works, it does not'
does() { call "$ANNA" "$1" "{$S,\"ticket\":\"$A\"${2:-}}"; }
no "too early to validate" 409 'Online or Answered' "$ANNA" k0_client_validate "{$S,\"ticket\":\"$A\"}"
no "nothing to reopen" 409 'still open' "$ANNA" k0_client_reopen "{$S,\"ticket\":\"$A\",\"why\":\"x\"}"
sql "update records set changed_at = 6, data = data || '{\"status\":\"Online\"}' where uid = '$A'"
is "validated, with the computer off" "$(does k0_client_validate | field status)" Validated
does k0_client_validate >/dev/null
events() { sql "select count(*) from records where workspace_id = '$WS' and kind = 'ticket_event' and data->>'kind' = '$1'"; }
is "twice is once" "$(events validated)" 1
no "no reason, no reopening" 400 'Say why' "$ANNA" k0_client_reopen "{$S,\"ticket\":\"$A\",\"why\":\"  \"}"
R=$(does k0_client_reopen ',"why":"Still blank"')
is "with the reason it is New" "$(printf "%s" "$R" | field status)" New
is "and the reason stays" "$(printf "%s" "$R" | field last_comment.text)" 'Still blank'
is "the ticket itself was never touched" "$(sql "select data->>'status' from records where uid = '$A'")" Online
sql "update records set changed_at = 1, data = data || '{\"settled_at\":1}' where workspace_id = '$WS' and kind = 'ticket_event'"
is "a slow clock's answer is kept, and what it read counts no more" "$(one "$ANNA" "$A" | field status)" Online
for ST in Answered Validated Closed; do
  sql "update records set changed_at = changed_at + 1, data = data || '{\"status\":\"$ST\"}' where uid = '$A'"
  is "reopened from $ST" "$(does k0_client_reopen ',"why":"Again"' | field status)" New
  sql "update records set changed_at = 1, data = data || '{\"settled_at\":1}' where workspace_id = '$WS' and kind = 'ticket_event'"
done

echo '-- files'
printf '\211PNG fake' > "$TMP/a.png"; echo '<svg/>' > "$TMP/a.svg"; head -c 10485761 /dev/zero > "$TMP/big.png"
send() { curl -sS -o "$TMP/sent" -w '%{http_code}' -X POST "$API_URL/storage/v1/object/ticket-attachments/$2" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $1" -H "content-type: $4" --data-binary "@$TMP/$3"; }
get() { curl -sS -o "$TMP/got" -w '%{http_code}' "$API_URL/storage/v1/object/authenticated/ticket-attachments/$2" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $1"; }
F=$(uid); AT="$WS/$A/$F"
is "where it goes" "$(call "$ANNA" k0_client_upload_path "{$S,\"ticket\":\"$A\",\"file\":\"$F\"}")" "\"$AT\""
no "not before it has arrived" 404 'not arrived' "$ANNA" k0_client_attach "{$S,\"ticket\":\"$A\",\"file\":\"$F\",\"name\":\"a.png\"}"
is "a picture goes up" "$(send "$ANNA" "$AT" a.png image/png)" 200
R=$(call "$ANNA" k0_client_attach "{$S,\"ticket\":\"$A\",\"file\":\"$F\",\"name\":\"Screen one.png\"}")
is "and is on the request" "$(printf "%s" "$R" | field attachments.0.name) $(printf "%s" "$R" | field attachments.0.size) $(printf "%s" "$R" | field attachments.0.mime)" 'Screen one.png 9 image/png'
is "the other one reads it" "$(get "$BEA" "$AT")" 200
is "the owner's computer too" "$(get "$OWNER" "$AT")" 200
refused() { case "$2" in 2*) echo "FAIL $1: it was let through"; BAD=1 ;; *) echo "ok   $1 ($2)" ;; esac; }
refused "a stranger does not" "$(get "$OUT" "$AT")"
refused "nor sends one" "$(send "$OUT" "$WS/$A/$(uid)" a.png image/png)"
refused "over 10 MB" "$(send "$ANNA" "$WS/$A/$(uid)" big.png image/png)"
refused "an SVG" "$(send "$ANNA" "$WS/$A/$(uid)" a.svg image/svg+xml)"
refused "a path made up" "$(send "$ANNA" "$WS/$A/../x" a.png image/png)"
refused "over one that is there" "$(send "$ANNA" "$AT" a.png image/png)"
sql "insert into storage.objects (bucket_id, name, owner_id) select 'ticket-attachments', '$WS/$A/' || gen_random_uuid(), 'x' from generate_series(1, 19)"
refused "the twenty-first" "$(send "$ANNA" "$WS/$A/$(uid)" a.png image/png)"
has "  and says why" "$(cat "$TMP/sent")" 'at most 20 files'
is "one that is there already is said so, even when full" "$(send "$ANNA" "$AT" a.png image/png >/dev/null; field error < "$TMP/sent")" Duplicate

# Sent together, they are all asked about before any of them is there.
together() { # <how many> <ticket, or - for a new one each> <token>: prints how many got in
  rm -f "$TMP"/p.*; N=0
  while [ $N -lt "$1" ]; do
    N=$((N + 1)); T=$2; [ "$T" != - ] || T=$(sed -n "${N}p" "$TMP/tickets")
    curl -sS -o /dev/null -w '%{http_code}\n' -X POST "$API_URL/storage/v1/object/ticket-attachments/$WS/$T/$(uid)" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $3" -H 'content-type: image/png' --data-binary "@$TMP/a.png" > "$TMP/p.$N" &
  done
  wait; cat "$TMP"/p.* | grep -c '^200' || true
}
ticket() { sql "insert into records (workspace_id, kind, uid, data) values ('$WS', 'ticket', '$1', '{\"space_uid\":\"${2:-$SPACE}\",\"status\":\"New\"}')"; }
files() { sql "select count(*) from storage.objects where bucket_id = 'ticket-attachments' and name like '$WS/$1/%'"; }
fill() { # <ticket> <how many> <owner> <bytes each>: files that are only their rows
  sql "insert into storage.objects (bucket_id, name, owner_id, metadata) select 'ticket-attachments', '$WS/$1/' || gen_random_uuid(), '$3', '{\"size\":$4}' from generate_series(1, $2)"
}
C=$(uid); ticket "$C"
is "forty at once on one request: twenty" "$(together 40 "$C" "$ANNA") $(files "$C")" '20 20'
: > "$TMP/tickets"; N=0
while [ $N -lt 20 ]; do N=$((N + 1)); T=$(uid); ticket "$T"; echo "$T" >> "$TMP/tickets"; done
for N in 1 2 3 4; do T=$(uid); ticket "$T"; fill "$T" 18 "$(id anna)" 1; done
# Hers so far: 1, 20 and 72.
is "twenty at once, each on its own request: up to 100 a day" "$(together 20 - "$ANNA")" 7
refused "the hundred and first" "$(send "$ANNA" "$WS/$(head -1 "$TMP/tickets")/$(uid)" a.png image/png)"
has "  and says why" "$(cat "$TMP/sent")" 'at most 100 a day'
is "somebody else still can" "$(send "$BEA" "$WS/$(head -1 "$TMP/tickets")/$(uid)" a.png image/png)" 200
LEFT=$(sql "select (k0_file_limits()).project_bytes - sum((metadata->>'size')::bigint) from storage.objects where bucket_id = 'ticket-attachments' and name like '$WS/%'")
D=$(uid); ticket "$D"; fill "$D" 1 x $((LEFT - 27))
is "ten at once in a project with room for three" "$(together 10 - "$BEA")" 3
refused "a project that is full" "$(send "$BEA" "$WS/$D/$(uid)" a.png image/png)"
has "  and says why" "$(cat "$TMP/sent")" 'no room'
send "$OUT" "$WS/$D/$(uid)" a.png image/png >/dev/null
hasnt "which a stranger is not told" "$(cat "$TMP/sent")" 'no room'
E=$(uid); ticket "$E" "$OTHER"
sql "insert into space_members (workspace_id, space_uid, account_id) values ('$WS', '$OTHER', '$(id bea)')"
is "another project of the same board has its own room" "$(send "$BEA" "$WS/$E/$(uid)" a.png image/png)" 200
# The rows made up here go, so that what follows finds the board as it was.
sql "begin; set local storage.allow_delete_query = 'true'; delete from storage.objects where bucket_id = 'ticket-attachments' and name like '$WS/%' and name <> '$AT'; delete from space_members where space_uid = '$OTHER'; delete from records where workspace_id = '$WS' and kind = 'ticket' and data->>'original' is null; commit"

echo '-- order'
# A write still going on holds back the next one, so no number is seen before a lower one.
FIRST=$(uid); SECOND=$(uid)
put() { echo "insert into records (workspace_id, kind, uid) values ('$WS', 'round', '$1');"; }
psql "$DB_URL" -q -c "begin; $(put "$FIRST") select pg_sleep(1.5); commit" >/dev/null & sleep 0.5
sql "$(put "$SECOND")"
is "the first is there when the second is" "$(sql "select count(*) from records where uid = '$FIRST' and seq < (select seq from records where uid = '$SECOND')")" 1
wait

echo '-- limits'
sql "delete from client_acts"
for N in 1 2 3 4 5 6 7 8 9 10; do call "$ANNA" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\"n\"}" >/dev/null; done
no "the eleventh request in an hour" 429 '10 an hour' "$ANNA" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\"n\"}"
is "it took no number" "$(sql "select next_ticket from workspaces where id = '$WS'")" 13
sql "insert into client_acts (account_id, kind) select '$(id anna)', 'comment' from generate_series(1, 60)"
no "the sixty-first comment" 429 '60 an hour' "$ANNA" k0_client_comment "{$S,\"ticket\":\"$A\",\"comment\":\"$(uid)\",\"said\":\"x\"}"

echo '-- leaving'
LATE=$(call "$OWNER" k0_new_invite "{$S}" | field code); DEAD=$(call "$OWNER" k0_new_invite "{$S}" | field code)
DEADID=$(sql "select id from space_invites where code = '$DEAD'")
no "a stranger does not turn it off" 404 'no such link' "$OUT" k0_revoke_invite "{\"invite\":\"$DEADID\"}"
call "$OWNER" k0_revoke_invite "{\"invite\":\"$DEADID\"}" >/dev/null
sql "update space_invites set expires_at = now() - interval '1 minute' where code = '$LATE'"
no "a link turned off" 410 'turned off' "$OUT" k0_join "{\"code\":\"$DEAD\"}"
no "a link too old" 410 'expired' "$OUT" k0_join "{\"code\":\"$LATE\"}"
has "and the page says so at once" "$(call "$ANON_KEY" k0_invite "{\"code\":\"$DEAD\"}" | field trouble)" 'turned off'
is "neither is listed" "$(call "$OWNER" k0_people "{\"ws\":\"$WS\"}" | field invites.length)" 2
call "$OWNER" k0_set_person "{$S,\"account\":\"$(id bea)\",\"removed\":true}" >/dev/null
no "removed, they read nothing" 403 'not in this project' "$BEA" k0_client_tickets "{$S}"
refused "nor a file" "$(get "$BEA" "$AT")"
no "nor come back with the link" 403 'no longer have access' "$BEA" k0_join "{\"code\":\"$OWN\"}"
is "what they wrote stays" "$(sql "select count(*) from records where uid = '$B' and not deleted")" 1
# Only the account is shut out: with another one the same link still works, until it is turned off.
BIS=$(person bis@people.test 'Bea again')
is "the link lets in another account of theirs" "$(call "$BIS" k0_join "{\"code\":\"$OWN\"}" | field name)" Shop
call "$OWNER" k0_set_person "{$S,\"account\":\"$(id bis)\",\"removed\":true}" >/dev/null
call "$OWNER" k0_revoke_invite "{\"invite\":\"$(sql "select id from space_invites where code = '$OWN'")\"}" >/dev/null
TER=$(person ter@people.test 'Bea once more')
no "and no more once it is off" 410 'turned off' "$TER" k0_join "{\"code\":\"$OWN\"}"
call "$OWNER" k0_set_person "{$S,\"account\":\"$(id bea)\",\"removed\":false}" >/dev/null
is "until they are let back in" "$(call "$BEA" k0_client_spaces '{}' | field length)" 1
ROWS=$(sql "select count(*) from records where workspace_id = '$WS'")
sql "update records set deleted = true, changed_at = 9 where uid = '$SPACE'"
no "the project deleted, nobody is in" 403 'not in this project' "$ANNA" k0_client_tickets "{$S}"
no "nor comes in" 410 'closed' "$OUT" k0_join "{\"code\":\"$CODE\"}"
refused "its files are shut" "$(get "$ANNA" "$AT")"
is "and nothing was deleted" "$(sql "select count(*) from records where workspace_id = '$WS'") $(sql "select count(*) from storage.objects where name = '$AT'")" "$ROWS 1"

echo '-- emails'
# pg_net keeps what it was asked to send; the secret exists only for this.
sql "select vault.create_secret('x', 'k0_hook_secret') where not exists (select 1 from vault.secrets where name = 'k0_hook_secret')" >/dev/null
sql "update records set deleted = false, changed_at = 10 where uid = '$SPACE'"
sql "create table if not exists public.told (body jsonb); truncate public.told;
  create or replace function public.told() returns trigger language plpgsql as 'begin insert into public.told values (convert_from(new.body, ''UTF8'')::jsonb); return new; end';
  drop trigger if exists told on net.http_request_queue" 2>/dev/null || true
sql "create or replace function public.k0_notify(payload jsonb) returns void language sql security definer as 'insert into public.told values (payload)'"
NEW=$(person new@people.test Nina); LOST=$(person lost@people.test Lost)
is "an account alone says nothing" "$(sql "select count(*) from told")" 0
call "$NEW" k0_join "{\"code\":\"$CODE\"}" >/dev/null; call "$NEW" k0_join "{\"code\":\"$CODE\"}" >/dev/null; call "$NEW" k0_me '{}' >/dev/null
is "one who joins is told once, to the owner" "$(sql "select string_agg(concat_ws(' ', body->>'kind', body->>'name', body->>'project', body->>'owner'), ',') from told")" 'joined Nina Shop owner@people.test'
call "$LOST" k0_me '{}' >/dev/null; call "$LOST" k0_me '{}' >/dev/null
is "one who only opens k0 waits to be let in, said once" "$(sql "select count(*) from told where body->>'kind' = 'account' and body->>'email' = 'lost@people.test'")" 1
no "who is a client is for admins" 403 'admins only' "$OUT" k0_clients '{}'
sql "update accounts set is_admin = true where email = 'owner@people.test'"
has "and an admin sees it" "$(call "$OWNER" k0_clients '{}')" '["Shop"]'

clean
echo "The local database has a stand-in k0_notify now: supabase db reset puts the real one back."
exit $BAD
