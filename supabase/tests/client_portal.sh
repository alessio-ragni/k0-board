#!/bin/sh
# The page of a client's requests, door by door, against a real Supabase on this computer (never the
# one online): whoever runs the project, two of its people and somebody from outside. Needs Docker,
# the supabase CLI, psql, curl and node.
#
#   supabase start -x studio,imgproxy,edge-runtime,logflare,vector,realtime,mailpit,postgres-meta
#   sh supabase/tests/client_portal.sh
#   supabase stop --no-backup
set -eu
# The sh of a Mac would otherwise take the braces of the JSON below for its own.
(set +B) 2>/dev/null && set +B
cd "$(dirname "$0")/../.."

[ -n "${API_URL:-}" ] || eval "$(supabase status -o env 2>/dev/null | grep -E '^(API_URL|DB_URL|ANON_KEY|JWT_SECRET)=')"
case "$API_URL" in http://127.0.0.1:*|http://localhost:*) ;; *) echo "not a local Supabase: $API_URL" >&2; exit 1 ;; esac

TMP=$(mktemp -d)
BAD=0
sql() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "$1"; }
is() { [ $# = 3 ] || { echo "FAIL $1: $# words"; BAD=1; return; }; if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected <$3>, got <$2>"; BAD=1; fi; }
hasnt() { case "$2" in *"$3"*) echo "FAIL $1: <$3> is in <$2>"; BAD=1 ;; *) echo "ok   $1" ;; esac; }
field() { node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>{let v=JSON.parse(t);for(const k of process.argv[1].split("."))v=k==="last"?v?.[v.length-1]:v?.[k];console.log(typeof v==="object"?JSON.stringify(v):String(v))})' "$1"; }
uid() { node -p 'crypto.randomUUID()'; }
call() { curl -sS -o "$TMP/body" -w '%{http_code}' -X POST "$API_URL/rest/v1/rpc/$2" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $1" -H 'content-type: application/json' -d "$3" > "$TMP/code"; cat "$TMP/body"; }
# no <what> <status> <words> <token> <function> <json>
no() {
  GOT=$(call "$4" "$5" "$6"); CODE=$(cat "$TMP/code")
  case "$CODE $GOT" in "$2 "*"$3"*) echo "ok   $1" ;; *) echo "FAIL $1: expected $2 <$3>, got $CODE <$GOT>"; BAD=1 ;; esac
}
person() { # <email> <name>: makes the account, prints its token
  ID=$(uid)
  sql "insert into auth.users (id, aud, role, email, raw_user_meta_data, raw_app_meta_data) values ('$ID', 'authenticated', 'authenticated', '$1', '{\"full_name\":\"$2\"}', '{\"provider\":\"google\"}')"
  node -e 'const c=require("crypto"),b=o=>Buffer.from(JSON.stringify(o)).toString("base64url");const h=b({alg:"HS256",typ:"JWT"})+"."+b({sub:process.argv[1],aud:"authenticated",role:"authenticated",exp:Math.floor(Date.now()/1000)+3600});console.log(h+"."+c.createHmac("sha256",process.argv[2]).update(h).digest("base64url"))' "$ID" "$JWT_SECRET"
}
clean() { sql "delete from auth.users where email like '%@portal.test'"; }
trap 'clean; rm -rf "$TMP"' EXIT; clean
OWNER=$(person owner@portal.test Alessio); ANNA=$(person anna@portal.test 'Anna Verdi'); BEA=$(person bea@portal.test Bea); OUT=$(person out@portal.test Out)
sql "update accounts set approved = true where email in ('owner@portal.test', 'out@portal.test')"
id() { sql "select id from accounts where email = '$1@portal.test'"; }
WS=$(sql "select id from workspaces where owner_id = '$(id owner)'")
SPACE=$(uid); OTHER=$(uid)
sql "insert into records (workspace_id, kind, uid, data) values
  ('$WS', 'space', '$SPACE', '{\"name\":\"Shop\",\"repos\":[\"secret-repo\"],\"modules\":[{\"name\":\"Map\",\"hint\":\"secret-hint\"},{\"name\":\"Billing\"}],\"types\":[\"Content\",\" bug \",\"\",\"content\",7],\"validate_days\":3}'),
  ('$WS', 'space', '$OTHER', '{\"name\":\"Other\",\"validate_days\":0}')"
sql "insert into space_members (workspace_id, space_uid, account_id, sees) values ('$WS', '$SPACE', '$(id anna)', 'all'), ('$WS', '$SPACE', '$(id bea)', 'own')"
S="\"space\":\"$SPACE\""
one() { call "$1" k0_client_ticket "{$S,\"ticket\":\"$2\"}" | field "$3"; }
# dot <token> <ticket>: whether the list marks it
dot() { call "$1" k0_client_tickets "{$S}" | node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>console.log(JSON.parse(t).find(x=>x.id===process.argv[1])?.unread))' "$2"; }
open() { call "$1" k0_client_seen "{$S,\"ticket\":\"$2\"}" >/dev/null; }
# mac <ticket> <status>: what the computer with the board would write
mac() { sql "update records set data = data || '{\"status\":\"$2\"}', changed_at = changed_at + 1 where uid = '$1'; insert into records (workspace_id, kind, uid, data) values ('$WS', 'ticket_event', gen_random_uuid(), jsonb_build_object('ticket_id_uid', '$1', 'kind', 'status', 'status', '$2', 'by', 'k0', 'at', k0_ms(), 'settled_at', k0_ms()))"; }

echo '-- projects'
P=$(call "$ANNA" k0_client_spaces '{}')
is "its types, the project's own last and once" "$(printf %s "$P" | field 0.types)" '["Bug","Feature","Change","Question","Chore","Content"]'
is "its modules and its days" "$(printf %s "$P" | field 0.modules)$(printf %s "$P" | field 0.validate_days)" '["Map","Billing"]3'
is "she does not run it" "$(printf %s "$P" | field 0.own)/$(printf %s "$P" | field length)" false/1
hasnt "nothing of the inside" "$P" secret
O=$(call "$OWNER" k0_client_spaces '{}')
is "whoever runs them has them all" "$(printf %s "$O" | field length)/$(printf %s "$O" | field 1.own)" 2/true
is "seven days when a project does not say" "$(printf %s "$O" | field 0.validate_days)" 7
is "somebody else has none" "$(call "$OUT" k0_client_spaces '{}')" '[]'
no "and comes into none" 403 'not in this project' "$OUT" k0_client_tickets "{$S}"
is "the types are those of the app" "$(sql "select array_to_string(k0_space_types('{}'), ', ')")" "$(sed -n 's/^pub const STORY_TYPES.*= \[\(.*\)\];/\1/p' core/src/db.rs | tr -d '"')"

echo '-- asking'
T=$(uid)
A=$(call "$ANNA" k0_client_ask "{$S,\"request\":\"$T\",\"original\":\"The map stays white\",\"blocking\":true,\"blocking_scope\":\"everyone\",\"module\":\"Map\"}")
is "a request has its number, and is read" "$(printf %s "$A" | field key | cut -c1)/$(printf %s "$A" | field unread)" T/false
is "the history begins with her" "$(printf %s "$A" | field events.0.kind)/$(printf %s "$A" | field events.0.status)/$(printf %s "$A" | field events.0.by)/$(printf %s "$A" | field events.0.who)" 'status/New/client/Anna Verdi'
is "the owner sees it, marked" "$(dot "$OWNER" "$T")" true
is "nothing measured yet" "$(printf %s "$A" | field times)" '{"closed":null,"taken_on":null,"first_reply":null}'
no "a client asks only for themselves" 403 'Only whoever runs' "$ANNA" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\"x\",\"requester\":\"Marco\"}"
B=$(uid)
R=$(call "$OWNER" k0_client_ask "{$S,\"request\":\"$B\",\"original\":\"Bea asked by phone\",\"requester_id\":\"$(id bea)\"}")
is "the owner asks for one of its people" "$(printf %s "$R" | field requester)/$(printf %s "$R" | field mine)" Bea/false
is "and the history says who opened it" "$(printf %s "$R" | field events.0.by)/$(printf %s "$R" | field events.0.who)" owner/Alessio
is "who sees only their own sees that one" "$(call "$BEA" k0_client_tickets "{$S}" | field length)/$(one "$BEA" "$B" mine)" 1/true
is "marked, since she never opened it" "$(dot "$BEA" "$B")" true
no "and not the others'" 404 'no such request' "$BEA" k0_client_ticket "{$S,\"ticket\":\"$T\"}"
is "sent twice it is one" "$(call "$OWNER" k0_client_ask "{$S,\"request\":\"$B\",\"original\":\"again\"}" | field original)" 'Bea asked by phone'
N=$(uid)
is "or for a name, never an address" "$(call "$OWNER" k0_client_ask "{$S,\"request\":\"$N\",\"original\":\"x\",\"requester\":\" marco@client.test \"}" | field requester)" marco
no "not for somebody who is not in the project" 400 'not in the project' "$OWNER" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\"x\",\"requester_id\":\"$(id out)\"}"

echo '-- the dot'
open "$OWNER" "$T"
is "opening a request reads it" "$(dot "$OWNER" "$T")" false
call "$ANNA" k0_client_comment "{$S,\"ticket\":\"$T\",\"comment\":\"$(uid)\",\"said\":\"On the phone too\"}" >/dev/null
is "a comment marks it for the other" "$(dot "$OWNER" "$T")/$(dot "$ANNA" "$T")" true/false
open "$OWNER" "$T"
sql "update records set data = data || '{\"settled_at\":1}', changed_at = changed_at + 1 where workspace_id = '$WS' and data->>'ticket_id_uid' = '$T'"
is "a computer reading it is no news" "$(dot "$OWNER" "$T")" false
call "$ANNA" k0_client_edit "{$S,\"ticket\":\"$T\",\"type\":\"Bug\"}" >/dev/null
is "a corrected type marks it for the other, not for who did it" "$(dot "$OWNER" "$T")/$(dot "$ANNA" "$T")/$(one "$OWNER" "$T" type)" true/false/Bug
# What the computer with the board changes by itself, or Claude on it: no row of a client's.
told() { sql "update records set data = data || '$2', changed_at = changed_at + 1 where uid = '$1'"; }
sql "update records set data = data || '{\"settled_at\":1}', changed_at = changed_at + 1 where workspace_id = '$WS' and data->>'ticket_id_uid' = '$T'"; told "$T" '{"type":"Bug"}'
open "$OWNER" "$T"; open "$ANNA" "$T"; told "$T" '{"title":"The map stays white","settled_at":1}'
is "the title made from the first line is no change" "$(dot "$OWNER" "$T")/$(dot "$ANNA" "$T")" false/false
for F in title:White-map type:Change module:Billing blocking:0 blocking_scope:requester; do
  open "$OWNER" "$T"; open "$ANNA" "$T"; told "$T" "{\"${F%%:*}\":\"${F#*:}\"}"
  is "a changed ${F%%:*} is news to both" "$(dot "$OWNER" "$T")/$(dot "$ANNA" "$T")" true/true
done
L=$(uid); call "$ANNA" k0_client_ask "{$S,\"request\":\"$L\",\"original\":\"See (https://jam.dev/c/a_(b)), thanks.\"}" >/dev/null
call "$ANNA" k0_client_comment "{$S,\"ticket\":\"$L\",\"comment\":\"$(uid)\",\"said\":\"And HTTPS://x.test/y?z=1!\"}" >/dev/null; open "$OWNER" "$L"
link() { sql "insert into records (workspace_id, kind, uid, data) values ('$WS', 'ticket_link', gen_random_uuid(), jsonb_build_object('ticket_id_uid', '$L', 'url', '$1', 'label', 'Page', 'at', 1))"; }
link 'https://jam.dev/c/a_(b)'; link 'HTTPS://x.test/y?z=1'
sql "update records set data = data || '{\"settled_at\":1}', changed_at = changed_at + 1 where workspace_id = '$WS' and (uid = '$L' or data->>'ticket_id_uid' = '$L')"
is "the links found in what was written are not" "$(dot "$OWNER" "$L")/$(dot "$ANNA" "$L")" false/false
link 'https://new.test'; is "one added is" "$(dot "$OWNER" "$L")/$(dot "$ANNA" "$L")" true/true
told "$T" '{"title":"","type":"","module":"Map","blocking":1,"blocking_scope":"everyone"}'
mac "$T" 'In evaluation'
is "a new status is" "$(dot "$ANNA" "$T")/$(dot "$OWNER" "$T")" true/true
sql "insert into space_members (workspace_id, space_uid, account_id, joined_at) values ('$WS', '$SPACE', '$(id out)', now() + interval '1 minute')"
is "what was there before somebody came in is not news" "$(dot "$OUT" "$T")" false
sql "delete from space_members where account_id = '$(id out)'"

echo '-- correcting'
E=$(call "$ANNA" k0_client_edit "{$S,\"ticket\":\"$T\",\"type\":\"Content\",\"module\":\"Billing\"}")
is "a type of the project's own, and a module" "$(printf %s "$E" | field type)/$(printf %s "$E" | field module)" Content/Billing
is "with who did it" "$(printf %s "$E" | field events.last.kind)/$(printf %s "$E" | field events.last.who)" 'edited/Anna Verdi'
W=$(printf %s "$E" | field events.length)
is "the same again writes nothing" "$(call "$ANNA" k0_client_edit "{$S,\"ticket\":\"$T\",\"type\":\"Content\"}" | field events.length)" "$W"
is "none is allowed" "$(call "$OWNER" k0_client_edit "{$S,\"ticket\":\"$T\",\"module\":\"\"}" | field module)" ''
no "a type it has not got" 400 'no such type' "$ANNA" k0_client_edit "{$S,\"ticket\":\"$T\",\"type\":\"Epic\"}"
no "a module it has not got" 400 'no such module' "$ANNA" k0_client_edit "{$S,\"ticket\":\"$T\",\"module\":\"Ops\"}"
no "nobody corrects what they do not see" 404 'no such request' "$BEA" k0_client_edit "{$S,\"ticket\":\"$T\",\"type\":\"Bug\"}"
is "what the computer is told is text" "$(sql "select jsonb_typeof(data->'data') from records where data->>'kind' = 'edited' and data->>'ticket_id_uid' = '$T' limit 1")" string

echo '-- closing'
C=$(call "$BEA" k0_client_close "{$S,\"ticket\":\"$B\"}")
is "one nobody works on is closed" "$(printf %s "$C" | field status)/$(printf %s "$C" | field events.last.who)" Closed/Bea
is "and measured at once" "$(printf %s "$C" | field times.closed | cut -c1-5)" '{"at"'
is "closing it oneself is not a first reply" "$(printf %s "$C" | field times.first_reply)" null
sql "update records set data = data || '{\"settled_at\":1}', changed_at = changed_at + 1 where workspace_id = '$WS' and data->>'ticket_id_uid' = '$B'; insert into records (workspace_id, kind, uid, data) values ('$WS', 'ticket_event', '00000000-0000-4000-8000-0000000000c1', jsonb_build_object('ticket_id_uid', '$B', 'kind', 'status', 'status', 'Closed', 'by', 'client', 'at', k0_ms(), 'settled_at', 1)); update records set data = data || '{\"status\":\"Closed\"}', changed_at = changed_at + 1 where uid = '$B'"
is "nor once the computer has read it" "$(one "$BEA" "$B" times.first_reply)" null
C=$(call "$BEA" k0_client_ticket "{$S,\"ticket\":\"$B\"}")
is "twice is once" "$(call "$BEA" k0_client_close "{$S,\"ticket\":\"$B\"}" | field events.length)" "$(printf %s "$C" | field events.length)"
mac "$T" 'In progress'
no "not once the work has started" 409 'until the work on it starts' "$ANNA" k0_client_close "{$S,\"ticket\":\"$T\"}"
mac "$T" Blocked; sql "update records set data = data || '{\"held_status\":\"In progress\"}', changed_at = changed_at + 1 where uid = '$T'"
is "the page is told so" "$(call "$ANNA" k0_client_seen "{$S,\"ticket\":\"$T\"}" | field closable)" false
no "nor when it stopped halfway" 409 'until the work on it starts' "$ANNA" k0_client_close "{$S,\"ticket\":\"$T\"}"
no "nor for the owner" 409 'until the work on it starts' "$OWNER" k0_client_close "{$S,\"ticket\":\"$T\"}"

echo '-- confirming and reopening'
mac "$T" Online
no "a reason is needed" 400 'Say why' "$OWNER" k0_client_reopen "{$S,\"ticket\":\"$T\",\"why\":\" \"}"
R=$(call "$OWNER" k0_client_reopen "{$S,\"ticket\":\"$T\",\"why\":\"Still white on Safari\"}")
is "the owner reopens, in their own voice" "$(printf %s "$R" | field status)/$(printf %s "$R" | field last_comment.voice)/$(printf %s "$R" | field last_comment.author)/$(printf %s "$R" | field events.last.by)" New/owner/Alessio/owner
no "but does not comment" 403 'written from k0' "$OWNER" k0_client_comment "{$S,\"ticket\":\"$T\",\"comment\":\"$(uid)\",\"said\":\"hi\"}"
sql "update records set data = data || '{\"settled_at\":1}', changed_at = changed_at + 1 where workspace_id = '$WS' and data->>'ticket_id_uid' = '$T'"
mac "$T" Online
V=$(call "$ANNA" k0_client_validate "{$S,\"ticket\":\"$T\"}")
is "anybody who sees it confirms it, by name" "$(printf %s "$V" | field status)/$(printf %s "$V" | field events.last.kind)/$(printf %s "$V" | field events.last.who)" 'Validated/validated/Anna Verdi'
is "the three times" "$(printf %s "$V" | node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>{const x=JSON.parse(t).times;console.log(["first_reply","taken_on","closed"].every(k=>x[k].after>=0)&&x.closed.at>=x.taken_on.at&&x.taken_on.at>=x.first_reply.at)})')" true
hasnt "no address anywhere" "$(call "$ANNA" k0_client_tickets "{$S}")$V" '@'
hasnt "nothing of the inside" "$V" secret

echo '-- hostile texts'
# What a client writes is read again for every list, and under the lock of the board: however it is made,
# it may not hold anybody up. A second is far more than any of these takes, and less than one of them took.
ms() { node -p 'Date.now()'; }
in_time() { if [ "$2" -lt 1000 ]; then echo "ok   $1 ($2 ms)"; else echo "FAIL $1: $2 ms"; BAD=1; fi; }
# soon <what> <token> <function> <json>: it is done, and within a second
soon() { FROM=$(ms); call "$2" "$3" "$4" >/dev/null; TOOK=$(($(ms) - FROM)); is "$1" "$(cat "$TMP/code")" 200; in_time "  in time" "$TOOK"; }
again() { sql "delete from client_acts where account_id = '$(id anna)'"; }
# The examples that links_in in core/src/tickets.rs is tried on.
node -e 'const all=p=>typeof p==="string"?p:p[0].repeat(p[1]);const join=a=>a.map(all).join("")
console.log(JSON.stringify(require("./supabase/tests/links.json").map(e=>({what:e.what,said:join(e.said),links:e.links.map(l=>typeof l==="string"?l:join(l))}))))' > "$TMP/links"
is "the links are those the computer finds" "$(printf '%s\n' "\\set all \`cat '$TMP/links'\`" "select count(*) > 20, string_agg(e->>'what', ', ') filter (where e->'links' <> (select coalesce(jsonb_agg(x), '[]') from k0_links_in(e->>'said') x)) from jsonb_array_elements(:'all'::jsonb) e" | psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt)" 't|'
is "fifty from one text" "$(sql "select count(*) from k0_links_in((select string_agg('https://a.test/' || n, ' ') from generate_series(1, 900) n))")" 50
# Twenty thousand characters of each, and their first ten thousand for a comment.
node -e 'const [dir,space]=process.argv.slice(1),fs=require("fs"),a="https://a.test/",r=(s,n=20000)=>s.repeat(Math.ceil(n/s.length));
Object.entries({closed:a+r(")"),dotted:a+r(".)"),opened:a+r("(",4500)+r(")"),nearly:r(a+r(")]}",1980)+" "),many:Array.from({length:999},(_,n)=>a+n).join(" "),same:r("https://a "),glued:r("https://"),names:"https://"+r("@:"),halves:r("http:/ "),blank:"x"+r("\f \v"),word:r("h"),wide:a+r("…😀")})
.forEach(([k,t])=>{t=[...t].slice(0,19990).join("");
fs.writeFileSync(`${dir}/ask-${k}`,JSON.stringify({space,request:crypto.randomUUID(),original:t}));
fs.writeFileSync(`${dir}/said-${k}`,[...t].slice(0,9990).join(""))})' "$TMP" "$SPACE"
HOSTILE=
for F in "$TMP"/ask-*; do
  K=${F##*-}; again; soon "a request: $K" "$ANNA" k0_client_ask "@$F"
  H=$(field request < "$F"); HOSTILE="$HOSTILE $H"; open "$OWNER" "$H"; mac "$H" Online
done
H=${HOSTILE##* }; again
said() { node -e 'const [space,ticket,f]=process.argv.slice(1);console.log(JSON.stringify({space,ticket,comment:crypto.randomUUID(),said:require("fs").readFileSync(f,"utf8")}))' "$SPACE" "$H" "$1" > "$TMP/say"; }
for F in "$TMP"/said-*; do said "$F"; soon "a comment: ${F##*-}" "$ANNA" k0_client_comment "@$TMP/say"; done
# As many as an hour allows, the rest of them written in one go.
sql "insert into records (workspace_id, kind, uid, data) select c.workspace_id, c.kind, gen_random_uuid(), c.data from records c, generate_series(1, 4) where c.workspace_id = '$WS' and c.kind = 'ticket_comment' and c.data->>'ticket_id_uid' = '$H'"
soon "the owner's list with all of them" "$OWNER" k0_client_tickets "{$S}"
soon "and the client's" "$ANNA" k0_client_tickets "{$S}"
soon "opening the one with sixty comments" "$OWNER" k0_client_seen "{$S,\"ticket\":\"$H\"}"
push() { sql "insert into records (workspace_id, kind, uid, data) values ('$WS', '$1', gen_random_uuid(), '$2')"; }
FROM=$(ms); push ticket_event "{\"ticket_id_uid\":\"$H\",\"kind\":\"status\",\"status\":\"Online\",\"by\":\"k0\",\"at\":1,\"settled_at\":1}"; in_time "a computer writes on it" $(($(ms) - FROM))
# Five hours of it while the computer with the board is off: then it sends back what it has read, two
# hundred rows at a time (send_up in server/src/services/sync.rs), and again for ever if one batch fails.
FULL=$(node -p 'JSON.stringify(JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")).original.slice(0,9990))' "$TMP/ask-many")
sql "insert into records (workspace_id, kind, uid, data) select '$WS', 'ticket_comment', gen_random_uuid(), jsonb_build_object('ticket_id_uid', '$H', 'voice', 'client', 'author', 'Anna', 'text', replace($(printf "'%s'" "$FULL")::jsonb #>> '{}', 'a.test', 'a' || n || '.test'), 'at', k0_ms()) from generate_series(1, 300) n"
is "the owner has news of it" "$(dot "$OWNER" "$H")" true
sql "select jsonb_agg(jsonb_build_object('workspace_id', workspace_id, 'kind', kind, 'uid', uid, 'data', data || '{\"settled_at\":1}', 'changed_at', changed_at + 1)) from (select * from records where workspace_id = '$WS' and kind = 'ticket_comment' and data->>'ticket_id_uid' = '$H' and data->>'settled_at' is null order by seq desc limit 200) r" > "$TMP/batch"
FROM=$(ms); CODE=$(curl -sS -o /dev/null -w '%{http_code}' -X POST "$API_URL/rest/v1/records?on_conflict=workspace_id,kind,uid" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $OWNER" -H 'content-type: application/json' -H 'prefer: resolution=merge-duplicates,return=minimal' -d "@$TMP/batch"); TOOK=$(($(ms) - FROM))
is "two hundred rows about it go up" "$(printf %s "$CODE" | cut -c1)/$(sql "select count(*) from records where workspace_id = '$WS' and data->>'ticket_id_uid' = '$H' and data->>'settled_at' = '1' and kind = 'ticket_comment'")" 2/200
in_time "  in time" "$TOOK"
is "and it is news still" "$(dot "$OWNER" "$H")" true
N=0; again
for X in $HOSTILE; do
  N=$((N + 1)); [ "$N" -le 6 ] || break
  node -e 'const [space,ticket,f]=process.argv.slice(1);console.log(JSON.stringify({space,ticket,why:require("fs").readFileSync(f,"utf8")}))' "$SPACE" "$X" "$TMP/said-closed" > "$TMP/why-$N"
done
for N in 1 2 3 4 5 6; do
  curl -sS -o /dev/null -w '%{http_code}\n' -X POST "$API_URL/rest/v1/rpc/k0_client_reopen" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $ANNA" -H 'content-type: application/json' -d "@$TMP/why-$N" > "$TMP/reopened-$N" &
done
FROM=$(ms); push story '{}'; in_time "and on the board while six are being reopened" $(($(ms) - FROM))
wait
is "all six are" "$(cat "$TMP"/reopened-* | sort | uniq -c | tr -s ' ')" ' 6 200'
again

echo '-- files and limits'
is "a file is named for what it is" "$(sql "select string_agg(k0_file_name(n, t), ' ' order by o) from (values (1, 'a.PDF', 'application/pdf'), (2, 'photo.jpeg', 'image/jpeg'), (3, 'invoice.html', 'application/pdf'), (4, 'pdf', 'application/pdf'), (5, null, 'image/png'), (6, '../x' || chr(8238) || 'gnp.exe', 'image/png'), (7, 'a.html', 'text/html')) v (o, n, t)")" \
  'a.PDF photo.jpeg invoice.html.pdf pdf.pdf file.png ..xgnp.exe.png a.html.bin'
is "the owner sends files too" "$(call "$OWNER" k0_client_upload_path "{$S,\"ticket\":\"$T\",\"file\":\"$(uid)\"}" | cut -c2-37)" "$WS"
FILE=$(uid); AT="$WS/$T/$FILE"
store() { curl -sS -H "apikey: $ANON_KEY" -H "Authorization: Bearer $ANNA" "$@"; }
made() { store -o /dev/null -w '%{http_code}' -X POST "$API_URL/storage/v1/object/$1" -H 'content-type: application/json' -d "$2"; }
is "a file goes up" "$(printf x | store -o /dev/null -w '%{http_code}' -X POST "$API_URL/storage/v1/object/ticket-attachments/$AT" -H 'content-type: image/png' --data-binary @-)" 200
is "and is read" "$(store -o /dev/null -w '%{http_code}' "$API_URL/storage/v1/object/authenticated/ticket-attachments/$AT")" 200
is "but no link that would outlive Remove" "$(made "sign/ticket-attachments/$AT" '{"expiresIn":315360000}')" 400
hasnt "nor many at once" "$(store -X POST "$API_URL/storage/v1/object/sign/ticket-attachments" -H 'content-type: application/json' -d "{\"expiresIn\":999,\"paths\":[\"$AT\"]}")" 'token='
is "nor one to send with" "$(made "upload/sign/ticket-attachments/$WS/$T/$(uid)" '{}')" 400
is "nor a copy" "$(made copy "{\"bucketId\":\"ticket-attachments\",\"sourceKey\":\"$AT\",\"destinationKey\":\"$WS/$T/$(uid)\"}")" 400
hasnt "nor a list of what there is" "$(made list/ticket-attachments "{\"prefix\":\"$WS\"}"; store -X POST "$API_URL/storage/v1/object/list/ticket-attachments" -H 'content-type: application/json' -d "{\"prefix\":\"$WS\"}")" "$T"
sql "insert into client_acts (account_id, kind) select '$(id anna)', 'change' from generate_series(1, 120)"
no "changes are counted" 429 'Too many changes' "$ANNA" k0_client_edit "{$S,\"ticket\":\"$T\",\"type\":\"Bug\"}"
sql "insert into client_acts (account_id, kind) select '$(id owner)', 'ticket' from generate_series(1, 50)"
is "the owner's requests are not" "$(call "$OWNER" k0_client_ask "{$S,\"request\":\"$(uid)\",\"original\":\"one more\"}" | field status)" New
is "what was read is nobody's to read" "$(curl -sS -o /dev/null -w '%{http_code}' "$API_URL/rest/v1/client_seen?select=*" -H "apikey: $ANON_KEY" -H "Authorization: Bearer $OWNER")" 403
is "and cut before its ending is looked at" "$(sql "select right(k0_file_name(repeat('a', 195) || '.html.pdf', 'application/pdf'), 9) || ' ' || max(length(k0_file_name(repeat('a', n) || '.html.pdf', 'application/pdf'))) || ' ' || bool_and(k0_file_name(repeat('a', n) || '.html.pdf', 'application/pdf') like '%.pdf') from generate_series(180, 210) n")" 'aaaaa.pdf 200 true'
is "only the doors are open" "$(sql "select string_agg(p.proname, ' ' order by p.proname) from pg_proc p where p.pronamespace = 'public'::regnamespace and (p.proname like 'k0\_client%' or p.proname in ('k0_ticket_now', 'k0_ticket_times', 'k0_ticket_mark', 'k0_ticket_unread', 'k0_links_in', 'k0_file_name', 'k0_space_types', 'k0_space_modules', 'k0_space_data')) and has_function_privilege('authenticated', p.oid, 'execute')")" \
  "k0_client_ask k0_client_attach k0_client_close k0_client_comment k0_client_edit k0_client_reopen k0_client_seen k0_client_spaces k0_client_ticket k0_client_tickets k0_client_upload_path k0_client_validate k0_clients"
is "and none to somebody who has not signed in" "$(sql "select count(*) from pg_proc p where p.pronamespace = 'public'::regnamespace and p.proname like 'k0\_client%' and has_function_privilege('anon', p.oid, 'execute')")" 0
sql "update space_members set removed_at = now() where account_id = '$(id anna)'"
no "one who was removed is out" 403 'not in this project' "$ANNA" k0_client_seen "{$S,\"ticket\":\"$T\"}"
[ "$BAD" = 0 ] && echo "all good"
exit "$BAD"
