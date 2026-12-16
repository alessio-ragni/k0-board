#!/bin/sh
# What a ticket is now (k0_ticket_now), against a real Supabase on this computer, never the one
# online: the rules have to be those of settle_tickets in core/src/tickets.rs.
#
#   supabase start -x studio,imgproxy,edge-runtime,logflare,vector,realtime,mailpit,postgres-meta
#   sh supabase/tests/ticket_now.sh
#   supabase stop --no-backup
set -eu
(set +B) 2>/dev/null && set +B
cd "$(dirname "$0")/../.."

[ -n "${DB_URL:-}" ] || eval "$(supabase status -o env 2>/dev/null | grep -E '^DB_URL=')"
case "$DB_URL" in *@127.0.0.1:*|*@localhost:*) ;; *) echo "not a local Supabase" >&2; exit 1 ;; esac
BAD=0
sql() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "$1"; }
is() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected <$3>, got <$2>"; BAD=1; fi; }
clean() { sql "delete from auth.users where email = 'now@now.test'"; }
trap clean EXIT; clean

sql "insert into auth.users (id, aud, role, email, raw_user_meta_data, raw_app_meta_data) values (gen_random_uuid(), 'authenticated', 'authenticated', 'now@now.test', '{}', '{\"provider\":\"google\"}')"
WS=$(sql "select w.id from workspaces w join accounts a on a.id = w.owner_id where a.email = 'now@now.test'")
T=00000000-0000-4000-8000-000000000001
start() { sql "delete from records where workspace_id = '$WS'; insert into records (workspace_id, kind, uid, data) values ('$WS', 'ticket', '$T', '{\"status\":\"$1\",\"title\":\"Old\",\"original\":\"Non va\",\"blocking\":1,\"blocking_scope\":\"everyone\",\"requested_at\":1}')"; }
event() { sql "insert into records (workspace_id, kind, uid, data) values ('$WS', 'ticket_event', gen_random_uuid(), '{\"ticket_id_uid\":\"$T\",\"status\":\"\",$1}')"; }
head() { sql "select k0_client_head(r)->>'$1' from records r where r.uid = '$T' and r.workspace_id = '$WS'"; }

for C in New:client:Closed Accepted:owner:Closed Blocked:client:Closed 'In progress:client:In progress' Online:owner:Online \
  Online:api:Closed 'In progress:api:Closed' Validated:api:Validated Validated:client:Validated; do
  FROM=${C%%:*}; REST=${C#*:}; BY=${REST%%:*}
  start "$FROM"; event "\"kind\":\"closed\",\"by\":\"$BY\",\"at\":2"
  is "$FROM closed by $BY" "$(head status)" "${REST#*:}"
done

for C in Accepted:client:Closed 'In progress:client:Blocked' 'In progress:owner:Blocked' 'In progress:api:Closed'; do
  HELD=${C%%:*}; REST=${C#*:}; BY=${REST%%:*}
  start Blocked; sql "update records set data = data || '{\"held_status\":\"$HELD\"}', changed_at = changed_at + 1 where uid = '$T'"; event "\"kind\":\"closed\",\"by\":\"$BY\",\"at\":2"
  is "blocked after $HELD, closed by $BY" "$(head status)" "${REST#*:}"
done

start Online
event '"kind":"reopened","by":"client","at":6'
event '"kind":"validated","by":"client","at":5'
is "read by when they happened" "$(head status)" New
event '"kind":"closed","by":"api","at":7,"settled_at":8'
is "one already read counts no more" "$(head status)" New

AT=@   # apart, or the address reads as somebody's e-mail to scripts/private-check.sh
event '"kind":"edited","by":"api","at":8,"data":"{\"title\":\"  \",\"type\":\"Bug\",\"blocking\":false,\"status\":\"Closed\",\"original\":\"no\",\"links\":[\"https://u'"$AT"'JAM.dev/c\",\"https://jam.dev.evil.com\"]}"'
is "a correction counts" "$(head type)/$(head blocking)/$(head blocking_scope)" Bug/false/
is "an empty title does not" "$(head title)" Old
is "nor a status" "$(head status)" New
is "the links are the new ones" "$(head links)" '[{"url": "https://u'"$AT"'JAM.dev/c", "label": "Jam"}, {"url": "https://jam.dev.evil.com", "label": "Page"}]'
is "the words of the client stay" "$(sql "select k0_client_view(r)->>'original' from records r where r.uid = '$T' and r.workspace_id = '$WS'")" 'Non va'
event '"kind":"edited","by":"client","at":9,"data":""'
is "an empty one changes nothing" "$(head type)" Bug

is "a uid is the one a computer makes" "$(sql "select string_agg(k0_derived_uid('ticket-event:' || n || ':New:asked')::text, ' ' order by n) from generate_series(1, 9) n")" \
  "$(node -e 'const c=require("crypto");console.log([1,2,3,4,5,6,7,8,9].map(n=>{const h=c.createHash("sha256").update("ticket-event:"+n+":New:asked").digest("hex");return [h.slice(0,8),h.slice(8,12),"5"+h.slice(13,16),"89ab"[parseInt(h[16],16)%4]+h.slice(17,20),h.slice(20,32)].join("-")}).join(" "))')"
is "nobody outside can ask for it" "$(sql "select has_function_privilege('anon', 'k0_ticket_now(records)', 'execute') or has_function_privilege('authenticated', 'k0_ticket_now(records)', 'execute')")" f
exit $BAD
