#!/bin/sh
# The requests of a project for programs, against a real Supabase on this computer (never the one
# online): keys, every call, files, the stream of events, webhooks and their signature. Everything
# goes over HTTP, as a program does it. Needs Docker, the supabase CLI, psql, curl and node.
#
#   supabase start -x studio,imgproxy,edge-runtime,logflare,vector,realtime,mailpit,postgres-meta
#   sh supabase/tests/tickets_api.sh
#   supabase stop --no-backup
set -eu
(set +B) 2>/dev/null && set +B
cd "$(dirname "$0")/../.."

[ -n "${API_URL:-}" ] || eval "$(supabase status -o env 2>/dev/null | grep -E '^(API_URL|DB_URL|ANON_KEY|JWT_SECRET)=')"
case "$API_URL" in http://127.0.0.1:*|http://localhost:*) ;; *) echo "not a local Supabase: $API_URL" >&2; exit 1 ;; esac

TMP=$(mktemp -d); BAD=0; EAR=; CARRIER=
sql() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "$1"; }
clean() { sql "delete from auth.users where email like '%@api.test'"; }
DOOR=$(sql "select k0_webhook_door()"); door() { sql "create or replace function k0_webhook_door() returns text language sql immutable as 'select ''$1''::text'"; }
trap 'for P in $EAR $CARRIER; do kill "$P" 2>/dev/null || true; wait "$P" 2>/dev/null || true; done; door "$DOOR"; clean; rm -rf "$TMP"' EXIT
is() { [ $# = 3 ] || { echo "FAIL $1: $# words"; BAD=1; return; }; if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected <$3>, got <$2>"; BAD=1; fi; }
has() { case "$2" in *"$3"*) echo "ok   $1" ;; *) echo "FAIL $1: no <$3> in <$2>"; BAD=1 ;; esac; }
hasnt() { case "$2" in *"$3"*) echo "FAIL $1: <$3> is in <$2>"; BAD=1 ;; *) echo "ok   $1" ;; esac; }
field() { node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>{let v=JSON.parse(t);for(const k of process.argv[1].split("."))v=v?.[k];console.log(typeof v==="object"?JSON.stringify(v):String(v))})' "$1"; }
js() { node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>{const v=JSON.parse(t);const r=eval(process.argv[1]);console.log(typeof r==="object"?JSON.stringify(r):String(r))})' "$1"; }
uid() { node -p 'crypto.randomUUID()'; }
# call <token> <function> <json>: as somebody signed in. ask <key> <function> <json>: as a program.
call() { curl -sS -o "$TMP/body" -w '%{http_code}' -X POST "$API_URL/rest/v1/rpc/$2" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $1" -H 'content-type: application/json' -d "$3" > "$TMP/code"; cat "$TMP/body"; }
ask() { curl -sS -o "$TMP/body" -w '%{http_code}' -X POST "$API_URL/rest/v1/rpc/$2" -H "apikey: $ANON_KEY" -H "x-k0-key: $1" -H 'content-type: application/json' -d "$3" > "$TMP/code"; cat "$TMP/body"; }
no() { R=$(ask "$4" "$5" "$6"); is "$1" "$(cat "$TMP/code")" "$2"; has "  and says why" "$R" "$3"; }
noone() { R=$(call "$4" "$5" "$6"); is "$1" "$(cat "$TMP/code")" "$2"; has "  and says why" "$R" "$3"; }
rest() { sql "update api_keys set minute_count = 0, reads_count = 0"; }

person() { # <email> <name>: makes the account, prints its token
  ID=$(uid)
  sql "insert into auth.users (id, aud, role, email, raw_user_meta_data, raw_app_meta_data) values ('$ID', 'authenticated', 'authenticated', '$1', '{\"full_name\":\"$2\"}', '{\"provider\":\"google\"}')"
  node -e 'const c=require("crypto"),b=o=>Buffer.from(JSON.stringify(o)).toString("base64url");const h=b({alg:"HS256",typ:"JWT"})+"."+b({sub:process.argv[1],aud:"authenticated",role:"authenticated",exp:Math.floor(Date.now()/1000)+3600});console.log(h+"."+c.createHmac("sha256",process.argv[2]).update(h).digest("base64url"))' "$ID" "$JWT_SECRET"
}
clean
OWNER=$(person owner@api.test Owner); ANNA=$(person anna@api.test 'Anna Verdi'); OUT=$(person out@api.test Out)
sql "update accounts set approved = true where email in ('owner@api.test', 'out@api.test')"
id() { sql "select id from accounts where email = '$1@api.test'"; }
WS=$(sql "select id from workspaces where owner_id = '$(id owner)'")
SPACE=$(uid); OTHER=$(uid)
sql "insert into records (workspace_id, kind, uid, data) values
  ('$WS', 'space', '$SPACE', '{\"name\":\"Shop\",\"repos\":[\"secret-repo\"],\"modules\":[{\"name\":\"Map\",\"hint\":\"secret-hint\"}],\"types\":[\"Legal\"]}'),
  ('$WS', 'space', '$OTHER', '{\"name\":\"Other\"}')"
sql "insert into space_members (workspace_id, space_uid, account_id) values ('$WS', '$SPACE', '$(id anna)')"

echo '-- keys'
KEY=$(call "$OWNER" k0_new_ticket_key "{\"space\":\"$SPACE\",\"key_name\":\"Robot\"}" | field key)
KEY2=$(call "$OWNER" k0_new_ticket_key "{\"space\":\"$OTHER\",\"key_name\":\"Other robot\"}" | field key)
DEPOSIT=$(call "$OWNER" k0_new_api_key "{\"ws\":\"$WS\",\"key_name\":\"Stories\"}" | field key)
noone "somebody else cannot make one" 404 'no such project' "$OUT" k0_new_ticket_key "{\"space\":\"$SPACE\",\"key_name\":\"x\"}"
noone "nor a client of the project" 404 'no such project' "$ANNA" k0_new_ticket_key "{\"space\":\"$SPACE\",\"key_name\":\"x\"}"
noone "it needs a name" 400 'needs a name' "$OWNER" k0_new_ticket_key "{\"space\":\"$SPACE\",\"key_name\":\" \"}"
is "the key itself is nowhere" "$(sql "select count(*) from api_keys a where a::text like '%$KEY%'")" 0
no "no key" 401 'not valid' '' k0_ticket_list '{}'
no "a key for stories does not read requests" 401 'not valid' "$DEPOSIT" k0_ticket_list '{}'
no "and one for requests does not leave stories" 401 'not valid' "$KEY" k0_deposit_repositories '{}'
is "a program cannot make a key" "$(ask "$KEY" k0_new_ticket_key "{\"space\":\"$SPACE\",\"key_name\":\"x\"}" >/dev/null; cat "$TMP/code")" 401

echo '-- opening'
A=$(ask "$KEY" k0_ticket_create '{"original":"The map is empty.\nhttps://jam.dev/c/1","title":"Empty map","type":"Bug","module":"Map","blocking":true,"blocking_scope":"everyone","requester":"Anna","requester_email":"ANNA@api.test","external_id":"mail-1"}')
T=$(printf '%s' "$A" | field id); N=$(printf '%s' "$A" | field key)
is "it has its number at once" "$N" T1
is "and what was said" "$(printf '%s' "$A" | js '[v.status,v.title,v.type,v.module,v.blocking,v.blocking_scope,v.requester,v.requester_email,v.source,v.external_id].join("|")')" 'New|Empty map|Bug|Map|true|everyone|Anna|anna@api.test|api|mail-1'
is "the history says which key" "$(printf '%s' "$A" | js '[v.events.length,v.events[0].status,v.events[0].by,v.events[0].who].join("|")')" '1|New|api|Robot'
is "the same external_id is the same request" "$(ask "$KEY" k0_ticket_create '{"original":"again","external_id":"mail-1"}' | field id)" "$T"
is "in another project it is another" "$(ask "$KEY2" k0_ticket_create '{"original":"theirs","external_id":"mail-1"}' | js "v.id !== '$T' && v.key === 'T2'")" true
is "who it was for finds it as their own" "$(call "$ANNA" k0_client_tickets "{\"space\":\"$SPACE\"}" | js 'v.length + "|" + v[0].mine')" '1|true'
B=$(ask "$KEY" k0_ticket_create '{"original":"Bare"}')
is "only the words are needed" "$(printf '%s' "$B" | js '[v.title,v.requester,v.requester_email,v.type,v.external_id].join("|")')" 'Bare|Robot|||'
is "two at once with the same id are one" "$(for i in 1 2 3 4 5 6; do curl -sS -X POST "$API_URL/rest/v1/rpc/k0_ticket_create" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" -H 'content-type: application/json' -d '{"original":"same","external_id":"twice"}' > "$TMP/t.$i" & done; wait; for i in 1 2 3 4 5 6; do field id < "$TMP/t.$i"; done | sort -u | wc -l | tr -d ' ')" 1
no "no words" 400 'original is required' "$KEY" k0_ticket_create '{"title":"x"}'
no "a type that does not exist" 400 'one of Bug' "$KEY" k0_ticket_create '{"original":"x","type":"Wish"}'
is "one of the project does" "$(ask "$KEY" k0_ticket_create '{"original":"x","type":"Legal"}' | field type)" Legal
no "a module that does not" 400 'no such module' "$KEY" k0_ticket_create '{"original":"x","module":"Nope"}'
no "blocking, but whom" 400 'who it blocks' "$KEY" k0_ticket_create '{"original":"x","blocking":true}'
no "an address that is none" 400 'not an email' "$KEY" k0_ticket_create '{"original":"x","requester_email":"anna"}'

echo '-- reading'
is "the list has the project and nothing else" "$(ask "$KEY" k0_ticket_list '{}' | js 'v.tickets.length + "|" + v.tickets.some(t => t.title === "theirs") + "|" + v.next')" '4|false|null'
is "a page at a time" "$(P=$(ask "$KEY" k0_ticket_list '{"page_size":3}'); Q=$(printf '%s' "$P" | field next); printf '%s' "$P" | js 'v.tickets.length'; ask "$KEY" k0_ticket_list "{\"page_size\":3,\"after\":\"$Q\"}" | js 'v.tickets.length + "|" + v.tickets[0].key + "|" + v.next')" "3
1|T1|null"
is "by status" "$(ask "$KEY" k0_ticket_list '{"status":"Closed"}' | field tickets.length)" 0
is "by date" "$(ask "$KEY" k0_ticket_list '{"since":99999999999999}' | field tickets.length)" 0
no "a status that does not exist" 400 'no such status' "$KEY" k0_ticket_list '{"status":"Done"}'
is "one, by its number" "$(ask "$KEY" k0_ticket_get '{"ticket":"t1"}' | field id)" "$T"
no "one of another project" 404 'no such request' "$KEY" k0_ticket_get '{"ticket":"T2"}'
no "nor by its id" 404 'no such request' "$KEY2" k0_ticket_get "{\"ticket\":\"$T\"}"
no "nor a word" 404 'no such request' "$KEY" k0_ticket_get '{"ticket":"x"}'
sql "update records set data = data || '{\"story_id_uid\":\"secret-story\",\"project_path\":\"/secret/path\",\"plan\":\"secret-plan\"}' where uid = '$T'"
ALL="$(ask "$KEY" k0_ticket_get '{"ticket":"T1"}')$(ask "$KEY" k0_ticket_list '{}')$(ask "$KEY" k0_ticket_events '{}')"
for X in secret mine unread workspace; do hasnt "never says: $X" "$ALL" "$X"; done

echo '-- commenting'
C=$(uid)
ask "$KEY" k0_ticket_comment "{\"ticket\":\"T1\",\"text\":\" On it. \",\"comment\":\"$C\"}" >/dev/null
is "the owner's voice, when nobody says" "$(ask "$KEY" k0_ticket_comment "{\"ticket\":\"T1\",\"text\":\"On it.\",\"comment\":\"$C\"}" | js '[v.comments.length,v.comments[0].voice,v.comments[0].author,v.comments[0].text].join("|")')" '1|owner|Robot|On it.'
is "or the client's" "$(ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"Thanks","voice":"client"}' | js 'v.comments[1].voice + "|" + v.comments[1].author')" 'client|Anna'
no "or none of the three" 400 'voice is' "$KEY" k0_ticket_comment '{"ticket":"T1","text":"x","voice":"boss"}'
no "nothing to say" 400 'text is required' "$KEY" k0_ticket_comment '{"ticket":"T1","text":" "}'
no "an id used elsewhere" 409 'another comment' "$KEY" k0_ticket_comment "{\"ticket\":\"T3\",\"text\":\"x\",\"comment\":\"$C\"}"
no "a request of another project" 404 'no such request' "$KEY2" k0_ticket_comment '{"ticket":"T1","text":"x"}'

echo '-- changing'
R=$(ask "$KEY" k0_ticket_update '{"ticket":"T1","title":"Map has no tiles","type":"Change","module":"","blocking":false,"links":["https://example.com/a","https://jam.dev/c/2"]}')
is "all five, at once" "$(printf '%s' "$R" | js '[v.title,v.type,v.module,v.blocking,v.blocking_scope,v.links.map(l=>l.label)].join("|")')" 'Map has no tiles|Change||false||Page,Jam'
is "the client reads the same" "$(call "$ANNA" k0_client_ticket "{\"space\":\"$SPACE\",\"ticket\":\"$T\"}" | js 'v.title + "|" + v.events.at(-1).kind + "|" + v.events.at(-1).who')" 'Map has no tiles|edited|Robot'
is "the words of the client are as they were" "$(printf '%s' "$R" | js 'v.original.startsWith("The map is empty.")')" true
rows() { sql "select count(*) from records where workspace_id = '$WS' and kind = 'ticket_event'"; }
WAS=$(rows); ask "$KEY" k0_ticket_update '{"ticket":"T1","title":"Map has no tiles","links":["https://jam.dev/c/2","https://example.com/a"]}' >/dev/null
is "the same again is nothing" "$(rows)" "$WAS"
is "blocking again, for one" "$(ask "$KEY" k0_ticket_update '{"ticket":"T1","blocking":true,"blocking_scope":"requester"}' | js 'v.blocking + "|" + v.blocking_scope')" 'true|requester'
is "now for everyone" "$(ask "$KEY" k0_ticket_update '{"ticket":"T1","blocking_scope":"everyone"}' | js 'v.blocking + "|" + v.blocking_scope')" 'true|everyone'
no "a status is not chosen" 400 'not chosen here' "$KEY" k0_ticket_update '{"ticket":"T1","status":"Online"}'
no "nor are the client's words" 400 'never changed' "$KEY" k0_ticket_update '{"ticket":"T1","original":"x"}'
no "an empty title" 400 'cannot be empty' "$KEY" k0_ticket_update '{"ticket":"T1","title":" "}'
no "a link that is none" 400 'whole list' "$KEY" k0_ticket_update '{"ticket":"T1","links":["javascript:alert(1)"]}'
no "links that are no list" 400 'whole list' "$KEY" k0_ticket_update '{"ticket":"T1","links":"https://a.b"}'
no "another project's" 404 'no such request' "$KEY2" k0_ticket_update '{"ticket":"T1","title":"x"}'

echo '-- validating and closing'
status() { sql "update records set data = data || '{\"status\":\"$2\"}', changed_at = changed_at + 1 where uid = '$1'"; }
no "not before it is Online" 409 'This one is New' "$KEY" k0_ticket_validate '{"ticket":"T1"}'
status "$T" Online; WAS=$(rows)
is "Online, it can be" "$(ask "$KEY" k0_ticket_validate '{"ticket":"T1"}' | field status)" Validated
is "twice is once" "$(ask "$KEY" k0_ticket_validate '{"ticket":"T1"}' | field status) $(($(rows) - WAS))" 'Validated 1'
no "what is validated is not closed" 409 'over already' "$KEY" k0_ticket_close '{"ticket":"T1"}'
status "$(printf '%s' "$B" | field id)" 'In progress'; WAS=$(rows)
is "closed, even while somebody works on it" "$(ask "$KEY" k0_ticket_close '{"ticket":"T3"}' | field status)" Closed
is "twice is once" "$(ask "$KEY" k0_ticket_close '{"ticket":"T3"}' | field status) $(($(rows) - WAS))" 'Closed 1'
is "the list knows" "$(ask "$KEY" k0_ticket_list '{"status":"Closed"}' | field tickets.length)" 1
for X in k0_ticket_delete k0_ticket_remove k0_ticket_reopen; do is "there is no $X" "$(ask "$KEY" $X '{"ticket":"T1"}' >/dev/null; cat "$TMP/code")" 404; done
is "nor another way to delete or change" "$(for M in DELETE PATCH; do curl -sS -o /dev/null -w '%{http_code} ' -X $M "$API_URL/rest/v1/records?uid=eq.$T" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" -H 'content-type: application/json' -d '{"deleted":true}'; done; sql "select deleted from records where uid = '$T'")" '401 401 f'
rest

echo '-- files'
printf '\211PNG\r\n\032\n' > "$TMP/a.png"
send() { curl -sS -o "$TMP/sent" -w '%{http_code}' -X POST "$API_URL/storage/v1/object/ticket-attachments/$2" -H "apikey: $ANON_KEY" ${1:+-H "x-k0-key: $1"} -H "content-type: ${3:-image/png}" --data-binary "@$TMP/a.png"; }
get() { curl -sS -o "$TMP/got" -w '%{http_code}' "$API_URL/storage/v1/object/authenticated/ticket-attachments/$2" -H "apikey: $ANON_KEY" ${1:+-H "x-k0-key: $1"}; }
F=$(uid); AT=$(ask "$KEY" k0_ticket_upload_path "{\"ticket\":\"T1\",\"file\":\"$F\"}" | tr -d '"')
is "a path on the request" "$AT" "$WS/$T/$F"
no "attached before it is there" 404 'not arrived' "$KEY" k0_ticket_attach "{\"ticket\":\"T1\",\"file\":\"$F\"}"
is "nobody without the key sends to it" "$(send '' "$AT")$(send "$KEY2" "$AT")$(send "$DEPOSIT" "$AT")" 400400400
is "a path nobody asked for" "$(send "$KEY" "$WS/$T/$(uid)")" 400
is "a page is not a picture" "$(send "$KEY" "$AT" text/html)" 400
is "the file goes up" "$(send "$KEY" "$AT")" 200
is "and is on the request" "$(ask "$KEY" k0_ticket_attach "{\"ticket\":\"T1\",\"file\":\"$F\",\"name\":\"map.png\"}" | js '[v.attachments.length,v.attachments[0].name,v.attachments[0].mime,v.attachments[0].size].join("|")')" '1|map.png|image/png|8'
is "the key reads it" "$(get "$KEY" "$AT") $(cmp "$TMP/got" "$TMP/a.png" && echo same)" '200 same'
is "another key does not, nor nobody" "$(get "$KEY2" "$AT")$(get '' "$AT")" 400400
made() { curl -sS -o /dev/null -w '%{http_code}' -X POST "$API_URL/storage/v1/object/$1" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" -H 'content-type: application/json' -d "$2"; }
is "no link that outlives the key, to read or to send" "$(made "sign/ticket-attachments/$AT" '{"expiresIn":315360000}') $(made "upload/sign/ticket-attachments/$WS/$T/$(F=$(uid); ask "$KEY" k0_ticket_upload_path "{\"ticket\":\"T1\",\"file\":\"$F\"}" >/dev/null; echo "$F")" '{}')" '400 400'
hasnt "nor many at once" "$(curl -sS -X POST "$API_URL/storage/v1/object/sign/ticket-attachments" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" -H 'content-type: application/json' -d "{\"expiresIn\":999,\"paths\":[\"$AT\"]}")" 'token='
G=$(uid); sql "insert into storage.objects (bucket_id, name, owner_id) values ('ticket-attachments', '$WS/$T/$G', '$(id anna)')"
no "a file of somebody else is not attached" 404 'not arrived' "$KEY" k0_ticket_attach "{\"ticket\":\"T1\",\"file\":\"$G\"}"
sql "insert into api_files (file, ticket, api_key_id) select gen_random_uuid(), '$T', id from api_keys, generate_series(1, 99) where name = 'Robot'"
no "the hundred and first of a day" 429 'at most 100 a day' "$KEY" k0_ticket_upload_path "{\"ticket\":\"T1\",\"file\":\"$(uid)\"}"
sql "delete from api_files where file <> '$F'"

echo '-- the stream'
E=$(ask "$KEY" k0_ticket_events '{"page_size":100}')
is "what happened to the first one, in order" "$(printf '%s' "$E" | js 'v.events.filter(e=>e.ticket.key==="T1").map(e=>e.type.slice(7)+(e.changed?":"+e.changed:"")+(e.to?":"+e.from+">"+e.to:"")).join(" ")')" \
  'created comment comment updated:blocking,blocking_scope,links,module,title,type updated:blocking,blocking_scope updated:blocking_scope status:New>Online status:Online>Validated attachment'
is "with the words, read now" "$(printf '%s' "$E" | js 'const c=v.events.find(e=>e.type==="ticket.comment"),a=v.events.find(e=>e.type==="ticket.attachment");[c.comment.text,c.comment.id.length,a.attachment.name,a.project.name,a.ticket.original.length>0].join("|")')" 'On it.|36|map.png|Shop|true'
hasnt "nothing of another project" "$E" theirs
LAST=$(printf '%s' "$E" | field next)
is "from there on, nothing yet" "$(ask "$KEY" k0_ticket_events "{\"after\":$LAST}")" "{\"next\": $LAST, \"events\": [], \"latest\": $LAST}"
# The computer reads the rows and writes the ticket the way the cloud was already showing it.
sql "begin; with said as (select (k0_ticket_now(r)).data as d from records r where r.uid = '$T'), w as (update records r set data = (said.d - 'links'), changed_at = r.changed_at + 1 from said where r.uid = '$T')
  insert into records (workspace_id, kind, uid, data) select '$WS', 'ticket_link', gen_random_uuid(), jsonb_build_object('ticket_id_uid', '$T', 'url', u, 'label', '', 'at', 1) from unnest(array['https://example.com/a', 'https://jam.dev/c/2']) u;
  update records set data = data || '{\"settled_at\":1}' where workspace_id = '$WS' and kind in ('ticket_event', 'ticket_comment') and data->>'ticket_id_uid' = '$T'; commit"
sql "update records set data = data, changed_at = changed_at + 1 where workspace_id = '$WS' and kind like 'ticket%'"
is "the computer writing down what was said is not news" "$(ask "$KEY" k0_ticket_events "{\"after\":$LAST}" | field events.length)" 0
is "and the request still reads the same" "$(ask "$KEY" k0_ticket_get '{"ticket":"T1"}' | js '[v.status,v.title,v.links.length].join("|")')" 'Validated|Map has no tiles|2'
call "$ANNA" k0_client_reopen "{\"space\":\"$SPACE\",\"ticket\":\"$T\",\"why\":\"Empty again\"}" >/dev/null
is "what a client does in the portal is" "$(ask "$KEY" k0_ticket_events "{\"after\":$LAST}" | js 'v.events.map(e=>e.type).join(" ")')" 'ticket.comment ticket.status'
sql "update records set deleted = true, changed_at = changed_at + 1 where uid = '$T'"
is "one that is gone leaves only its line" "$(ask "$KEY" k0_ticket_events "{\"after\":$LAST}" | js 'v.events.length + "|" + v.events[0].ticket + "|" + v.events[0].comment')" '2|null|null'
sql "update records set deleted = false, changed_at = changed_at + 1 where uid = '$T'"

# Many at once, while somebody reads along: whoever goes on from `next` misses nothing.
rest; FROM=$(ask "$KEY" k0_ticket_events '{}' | field latest); : > "$TMP/seen"
( AT_=$FROM; i=0; while [ $i -lt 40 ]; do i=$((i + 1)); X=$(curl -sS -X POST "$API_URL/rest/v1/rpc/k0_ticket_events" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" -H 'content-type: application/json' -d "{\"after\":$AT_}"); printf '%s' "$X" | js 'v.events.map(e=>e.id).join("\n")' >> "$TMP/seen"; AT_=$(printf '%s' "$X" | field next); done ) & READER=$!
i=0; while [ $i -lt 30 ]; do i=$((i + 1)); curl -sS -o /dev/null -X POST "$API_URL/rest/v1/rpc/k0_client_comment" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $ANNA" -H 'content-type: application/json' -d "{\"space\":\"$SPACE\",\"ticket\":\"$T\",\"comment\":\"$(uid)\",\"said\":\"$i\"}" & W="${W:-} $!"; done; wait $W
wait $READER
is "thirty at once, read along the way, all seen" "$(grep -c . "$TMP/seen")" "$(sql "select count(*) from ticket_feed where space_uid = '$SPACE' and id > $FROM")"
rest

echo '-- webhooks'
noone "somebody else cannot add one" 404 'no such project' "$OUT" k0_new_webhook "{\"space\":\"$SPACE\",\"url\":\"https://example.com/x\"}"
for U in http://example.com https://localhost/x https://127.0.0.1/x https://10.0.0.1 'https://[::1]/x' https://2130706433/x https://0x7f.1/x https://nas.local/x https://example.com:0/x https://example.com:65536/x https://example.com:99999/x https://db.internal https://intranet/x 'https://user@example.com/x' 'https://example.com@10.0.0.1/x' 'https://exa mple.com' ftp://example.com; do
  noone "not $U" 400 'on the internet' "$OWNER" k0_new_webhook "{\"space\":\"$SPACE\",\"url\":\"$U\"}"
done
noone "an event that does not exist" 400 'listens to' "$OWNER" k0_new_webhook "{\"space\":\"$SPACE\",\"url\":\"https://example.com/x\",\"events\":[\"ticket.gone\"]}"
H=$(call "$OWNER" k0_new_webhook "{\"space\":\"$SPACE\",\"url\":\"https://hooks.example.com:8443/k0?a=1\",\"events\":[\"ticket.comment\",\"ticket.status\"]}")
HOOK=$(printf '%s' "$H" | field id); SECRET=$(printf '%s' "$H" | field secret)
has "its secret is shown once" "$SECRET" whsec_
hasnt "and never again" "$(call "$OWNER" k0_webhooks "{\"ws\":\"$WS\"}")" "$SECRET"
is "nor is it in the open" "$(sql "select count(*) from vault.secrets s where s::text like '%$SECRET%'")" 0
noone "somebody else does not see it" 403 'not a member' "$OUT" k0_webhooks "{\"ws\":\"$WS\"}"
for F_ in k0_test_webhook k0_remove_webhook k0_set_webhook; do noone "nor touch it: $F_" 404 'no such webhook' "$OUT" $F_ "{\"webhook\":\"$HOOK\"}"; done

# The function that carries them (supabase/functions/webhook), run by node with the two things of Deno
# it uses, and the database told that it is there.
sql "select vault.create_secret('x', 'k0_hook_secret') where not exists (select 1 from vault.secrets where name = 'k0_hook_secret')" >/dev/null
PASS=$(sql "select decrypted_secret from vault.decrypted_secrets where name = 'k0_hook_secret'")
K0_HOOK_SECRET=$PASS node --input-type=module -e '
import { createServer } from "node:http"; import { pathToFileURL } from "node:url"; import fs from "node:fs"
const [, dir] = process.argv
globalThis.Deno = { env: { get: k => process.env[k] }, serve: answer => createServer(async (q, s) => {
  const parts = []; for await (const p of q) parts.push(p)
  const r = await answer(new Request("http://x/", { method: q.method, headers: q.headers, body: q.method === "POST" ? Buffer.concat(parts) : undefined }))
  s.writeHead(r.status).end(await r.text()) }).listen(0, "0.0.0.0", function () { fs.writeFileSync(dir + "/carrier", String(this.address().port)) }) }
await import(pathToFileURL("supabase/functions/webhook/index.js"))' "$TMP" & CARRIER=$!
while [ ! -s "$TMP/carrier" ]; do sleep 0.1; done
door "http://host.docker.internal:$(cat "$TMP/carrier")/"
is "nobody else can have it carry something" "$(curl -sS -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:$(cat "$TMP/carrier")/" -H 'x-k0-hook: no' -d '{"url":"http://127.0.0.1:1/","body":""}')" 401

# An address on this computer, put there behind the door's back: it checks every signature, and
# answers what $TMP/answer says.
echo 200 > "$TMP/answer"; : > "$TMP/heard"
node -e '
const http = require("http"), fs = require("fs"), c = require("crypto"), [, dir, secret] = process.argv
http.createServer((q, s) => { let b = ""; q.setEncoding("utf8"); q.on("data", d => b += d).on("end", () => {
  const good = q.headers["x-k0-signature"] === "v1=" + c.createHmac("sha256", secret).update(q.headers["x-k0-timestamp"] + "." + b).digest("hex")
  const v = JSON.parse(b), said = Number(fs.readFileSync(dir + "/answer", "utf8"))
  fs.appendFileSync(dir + "/heard", [good ? "signed" : "FORGED", q.headers["x-k0-event"], v.type, v.ticket?.key ?? "-", v.comment?.text ?? "-", q.headers["x-k0-delivery"], said].join("|") + "\n")
  if (said === 0) return
  s.writeHead(said, said === 307 ? { location: "http://127.0.0.1:" + s.socket.localPort + "/inside" } : {}).end("secret answer") }) }).listen(0, "0.0.0.0", function () { fs.writeFileSync(dir + "/port", String(this.address().port)) })' "$TMP" "$SECRET" & EAR=$!
while [ ! -s "$TMP/port" ]; do sleep 0.1; done
sql "update ticket_webhooks set url = 'http://127.0.0.1:$(cat "$TMP/port")/k0' where id = '$HOOK'"
heard() { i=0; while [ "$(grep -c . "$TMP/heard")" -lt "$1" ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i + 1)); done; grep -c . "$TMP/heard" || true; }
about() { i=0; while [ $i -lt 50 ]; do X=$(call "$OWNER" k0_webhooks "{\"ws\":\"$WS\"}" | js "const w=v.find(w=>w.id==='$HOOK'); [w.last_ok,w.last_said,w.waiting,w.gave_up].join('|')"); [ "$X" != "$1" ] || break; sleep 0.1; i=$((i + 1)); done; echo "$X"; }
call "$OWNER" k0_test_webhook "{\"webhook\":\"$HOOK\"}" >/dev/null
is "a test arrives, signed" "$(heard 1) $(cut -d'|' -f1-4 "$TMP/heard")" '1 signed|test|test|-'
is "and the page says so" "$(about 'true|Answered 200.|0|0')" 'true|Answered 200.|0|0'
noone "one test at a time" 429 'has just been sent' "$OWNER" k0_test_webhook "{\"webhook\":\"$HOOK\"}"

echo 503 > "$TMP/answer"
ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"Perché è «vuota»? 😀"}' >/dev/null
is "a comment arrives at once, accents and all" "$(heard 2) $(sed -n 2p "$TMP/heard" | cut -d'|' -f1-5)" '2 signed|ticket.comment|ticket.comment|T1|Perché è «vuota»? 😀'
is "refused, it waits" "$(about 'false|Answered 503.|1|0')" 'false|Answered 503.|1|0'
is "for a minute" "$(sql "select round(extract(epoch from due_at - now()) / 60) from webhook_deliveries where webhook_id = '$HOOK' and done_at is null")" 1
echo 204 > "$TMP/answer"; sql "update webhook_deliveries set due_at = now() where webhook_id = '$HOOK' and done_at is null; select k0_webhook_round()" >/dev/null
is "sent again, with the same name" "$(heard 3) $(sed -n 2,3p "$TMP/heard" | cut -d'|' -f6 | sort -u | wc -l | tr -d ' ')" '3 1'
is "and that was that" "$(about 'true|Answered 204.|0|0')" 'true|Answered 204.|0|0'
ask "$KEY" k0_ticket_update '{"ticket":"T1","title":"Not asked for"}' >/dev/null; sleep 1
is "what it did not ask for does not arrive" "$(heard 3)" 3

echo 500 > "$TMP/answer"; ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"lost"}' >/dev/null; heard 4 >/dev/null; about 'false|Answered 500.|1|0' >/dev/null
SPENT=0; i=0
while [ $i -lt 12 ] && [ "$(sql "select count(*) from webhook_deliveries where webhook_id = '$HOOK' and done_at is null and gave_up_at is null")" = 1 ]; do
  i=$((i + 1)); SPENT=$((SPENT + $(sql "select round(extract(epoch from due_at - now()) / 60) from webhook_deliveries where webhook_id = '$HOOK' and done_at is null and gave_up_at is null")))
  sql "update webhook_deliveries set due_at = now() where webhook_id = '$HOOK' and done_at is null and gave_up_at is null; select k0_webhook_round()" >/dev/null
  heard $((4 + i)) >/dev/null; N_=0; while [ $N_ -lt 50 ] && [ "$(sql "select count(*) from webhook_deliveries where webhook_id = '$HOOK' and request_id is not null and done_at is null and gave_up_at is null")" = 1 ]; do sql "select k0_webhook_answers()" >/dev/null; sleep 0.1; N_=$((N_ + 1)); done
done
is "ten times in a day, then it is let go" "$(sql "select tries from webhook_deliveries where webhook_id = '$HOOK' and gave_up_at is not null") $((SPENT > 1380 && SPENT <= 1440))" '10 1'
is "and the page says so" "$(about 'false|Answered 500.|0|1')" 'false|Answered 500.|0|1'
hasnt "what it answered is kept nowhere" "$(sql "select w::text from ticket_webhooks w; select r::text from net._http_response r")" 'secret answer'

# In trouble, it gets one a minute and the rest wait; back again, they all arrive.
round() { sql "update webhook_deliveries set due_at = now() where webhook_id = '$HOOK' and done_at is null and gave_up_at is null and request_id is null; select k0_webhook_round()" >/dev/null; }
WAS=$(grep -c . "$TMP/heard"); for X in 1 2 3; do ask "$KEY" k0_ticket_comment "{\"ticket\":\"T1\",\"text\":\"late $X\"}" >/dev/null; done; sleep 1
is "while it fails nothing more is thrown at it" "$(heard "$WAS")" "$WAS"
echo 200 > "$TMP/answer"; round
is "only one, to see" "$(heard $((WAS + 1))) $(about 'true|Answered 200.|2|1')" "$((WAS + 1)) true|Answered 200.|2|1"
round
is "it is back: the others arrive too" "$(heard $((WAS + 3))) $(tail -3 "$TMP/heard" | cut -d'|' -f5 | sort | tr '\n' ' ')" "$((WAS + 3)) late 1 late 2 late 3 "
about 'true|Answered 200.|0|1' >/dev/null

echo 307 > "$TMP/answer"; ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"moved"}' >/dev/null
is "a redirect is not followed" "$(about 'false|Answered 307: redirects are not followed.|1|1') $(($(heard $((WAS + 4))) - WAS))" 'false|Answered 307: redirects are not followed.|1|1 4'
call "$OWNER" k0_set_webhook "{\"webhook\":\"$HOOK\",\"is_on\":false}" >/dev/null; call "$OWNER" k0_set_webhook "{\"webhook\":\"$HOOK\",\"is_on\":true}" >/dev/null
echo 0 > "$TMP/answer"; ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"hangs"}' >/dev/null; sleep 5
is "five seconds is all it gets" "$(about 'false|No answer in 5 seconds.|1|1')" 'false|No answer in 5 seconds.|1|1'
call "$OWNER" k0_set_webhook "{\"webhook\":\"$HOOK\",\"is_on\":false}" >/dev/null; call "$OWNER" k0_set_webhook "{\"webhook\":\"$HOOK\",\"is_on\":true}" >/dev/null

# Whatever goes wrong with who listens, the stream has the event.
feed() { sql "select count(*) from ticket_feed where space_uid = '$SPACE'"; }
door 'not an address'; WAS=$(feed); ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"no way out"}' >/dev/null
is "no way out: the stream has it, and it will be tried again" "$(($(feed) - WAS)) $(about 'false|Could not be sent.|1|1')" '1 false|Could not be sent.|1|1'
door "http://host.docker.internal:$(cat "$TMP/carrier")/"
GONE=$(call "$OWNER" k0_new_webhook "{\"space\":\"$SPACE\",\"url\":\"https://example.com/gone\"}" | field id)
WAS=$(feed); psql "$DB_URL" -qAt -c "begin" -c "delete from ticket_webhooks where id = '$GONE'" -c "select pg_sleep(2)" -c "commit" >/dev/null & L_=$!; sleep 0.5
is "one removed just then" "$(ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"meanwhile"}' >/dev/null; cat "$TMP/code") $(($(feed) - WAS))" '200 1'; wait $L_
sql "delete from webhook_deliveries where webhook_id = '$HOOK'"; call "$OWNER" k0_set_webhook "{\"webhook\":\"$HOOK\",\"is_on\":true}" >/dev/null

kill "$EAR"; wait "$EAR" 2>/dev/null || true; EAR=
ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"nobody there"}' >/dev/null
is "nobody there" "$(about 'false|Could not be reached.|1|0')" 'false|Could not be reached.|1|0'
sql "update webhook_deliveries set made_at = now() - interval '25 hours' where webhook_id = '$HOOK' and done_at is null; select k0_webhook_round()" >/dev/null
is "after a day it is let go" "$(about 'false|Could not be reached.|0|1')" 'false|Could not be reached.|0|1'
call "$OWNER" k0_set_webhook "{\"webhook\":\"$HOOK\",\"is_on\":false}" >/dev/null
ask "$KEY" k0_ticket_comment '{"ticket":"T1","text":"off"}' >/dev/null
is "turned off, nothing waits for it" "$(call "$OWNER" k0_webhooks "{\"ws\":\"$WS\"}" | js 'v[0].on + "|" + v[0].waiting')" 'false|0'
call "$OWNER" k0_set_webhook "{\"webhook\":\"$HOOK\",\"is_on\":true,\"events\":[\"ticket.created\"]}" >/dev/null
is "on again, for something else" "$(call "$OWNER" k0_webhooks "{\"ws\":\"$WS\"}" | js 'v[0].on + "|" + v[0].events')" 'true|ticket.created'
i=1; while [ $i -lt 10 ]; do i=$((i + 1)); call "$OWNER" k0_new_webhook "{\"space\":\"$SPACE\",\"url\":\"https://example.com/$i\"}" >/dev/null; done
noone "ten for a project" 400 'at most 10' "$OWNER" k0_new_webhook "{\"space\":\"$SPACE\",\"url\":\"https://example.com/11\"}"
call "$OWNER" k0_remove_webhook "{\"webhook\":\"$HOOK\"}" >/dev/null
is "removed, its secret goes too" "$(sql "select count(*) from vault.secrets where name = 'k0_webhook_$HOOK'")" 0
sql "insert into cron.job_run_details (jobid, runid, start_time) select jobid, 900000001, now() - interval '25 hours' from cron.job where jobname = 'k0-webhooks' union all select jobid, 900000002, now() from cron.job where jobname = 'k0-webhooks'; select k0_webhook_round()" >/dev/null
is "what the round leaves behind goes after a day" "$(sql "with g as (delete from cron.job_run_details where runid > 900000000 returning runid) select string_agg(runid::text, ' ') from g")" 900000002
is "the round is in the calendar" "$(sql "select schedule from cron.job where jobname = 'k0-webhooks'")" '* * * * *'

echo '-- limits'
rest; sql "update api_keys set minute_at = now(), minute_count = 60 where name = 'Robot'"
no "sixty changes a minute" 429 'at most 60' "$KEY" k0_ticket_comment '{"ticket":"T1","text":"x"}'
is "reading goes on" "$(ask "$KEY" k0_ticket_list '{}' >/dev/null; cat "$TMP/code")" 200
sql "update api_keys set reads_at = now(), reads_count = 300 where name = 'Robot'"
no "three hundred reads" 429 'at most 300' "$KEY" k0_ticket_list '{}'
sql "update api_keys set reads_at = now() - interval '61 seconds' where name = 'Robot'"
is "a minute later it goes on" "$(ask "$KEY" k0_ticket_list '{}' >/dev/null; cat "$TMP/code")" 200
rest

echo '-- the doors'
is "nobody reads the tables" "$(for X in api_tickets api_files ticket_feed ticket_looks ticket_webhooks webhook_deliveries; do for A_ in "$OWNER" "$ANON_KEY"; do curl -sS -o /dev/null -w '%{http_code} ' "$API_URL/rest/v1/$X" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $A_"; done; done)" '403 401 403 401 403 401 403 401 403 401 403 401 '
is "nor calls what is inside" "$(sql "select string_agg(p.proname, ' ') from pg_proc p where p.pronamespace = 'public'::regnamespace and (p.proname like 'k0\_ticket%' or p.proname like 'k0\_webhook%' or p.proname like 'k0\_feed%') and has_function_privilege('anon', p.oid, 'execute') and p.proname not in ('k0_ticket_list', 'k0_ticket_get', 'k0_ticket_create', 'k0_ticket_comment', 'k0_ticket_update', 'k0_ticket_validate', 'k0_ticket_close', 'k0_ticket_upload_path', 'k0_ticket_attach', 'k0_ticket_events')")" ''
call "$OWNER" k0_revoke_api_key "{\"key_id\":\"$(sql "select id from api_keys where name = 'Robot'")\"}" >/dev/null
no "revoked, it opens nothing" 401 'revoked' "$KEY" k0_ticket_list '{}'
is "not a file either" "$(get "$KEY" "$AT")" 400
sql "update records set deleted = true, changed_at = changed_at + 1 where uid = '$OTHER'"
no "nor does the key of a project that is gone" 410 'is gone' "$KEY2" k0_ticket_list '{}'
sql "delete from workspaces where id = '$WS'"
is "a board that goes takes its secrets along" "$(sql "select count(*) from vault.secrets where name like 'k0_webhook_%'")" 0

[ $BAD = 0 ] && echo "all good"
exit $BAD
