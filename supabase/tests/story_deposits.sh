#!/bin/sh
# Stories from outside, against a real Supabase on this computer (never the one online): keys,
# deposits, refusals, limits, and what a key cannot do. Needs Docker, the supabase CLI, psql, curl
# and node.
#
#   supabase start -x studio,imgproxy,edge-runtime,logflare,vector,realtime,storage-api,mailpit,postgres-meta
#   sh supabase/tests/story_deposits.sh
#   supabase stop --no-backup
set -eu
cd "$(dirname "$0")/../.."

# API_URL, DB_URL and ANON_KEY may be given instead, for a database started some other way.
[ -n "${API_URL:-}" ] || eval "$(supabase status -o env | grep -E '^(API_URL|DB_URL|ANON_KEY)=')"
case "$API_URL" in http://127.0.0.1:*|http://localhost:*) ;; *) echo "not a local Supabase: $API_URL" >&2; exit 1 ;; esac

sql() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "$1"; }
U=11111111-1111-4111-8111-111111111111
BAD=0
is() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected <$3>, got <$2>"; BAD=1; fi; }
field() { node -e 'let t="";process.stdin.on("data",d=>t+=d).on("end",()=>{let v=JSON.parse(t);for(const k of process.argv[1].split("."))v=v?.[k];console.log(typeof v==="object"?JSON.stringify(v):String(v))})' "$1"; }
# As somebody with a key: call <function> <json>. As the person signed in: person <sql>.
KEY=
call() { curl -sS -X POST "$API_URL/rest/v1/rpc/$1" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" -H 'content-type: application/json' -d "$2"; }
code() { curl -sS -o /dev/null -w '%{http_code}' -X POST "$API_URL/rest/v1/rpc/$1" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" -H 'content-type: application/json' -d "$2"; }
person() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "set role authenticated; set request.jwt.claims = '{\"sub\":\"$U\"}'; $1"; }

sql "delete from auth.users where id = '$U'"
sql "insert into auth.users (id, email) values ('$U', 'someone@example.com')"
sql "update accounts set approved = true where id = '$U'"
WS=$(sql "select id from workspaces where owner_id = '$U'")
sql "insert into records (workspace_id, kind, uid, data) values
  ('$WS','project','22222222-2222-4222-8222-222222222221','{\"name\":\"shop\",\"remote\":\"github.com/a/shop\"}'),
  ('$WS','project','22222222-2222-4222-8222-222222222222','{\"name\":\"twin\",\"remote\":\"github.com/a/twin\"}'),
  ('$WS','project','22222222-2222-4222-8222-222222222223','{\"name\":\"twin\",\"remote\":\"github.com/b/twin\"}')"

MADE=$(person "select k0_new_api_key('$WS', 'Assistant')")
KEY=$(echo "$MADE" | field key); KID=$(echo "$MADE" | field id)
is "the key itself is not kept" "$(sql "select count(*) from api_keys where key_hash = '$KEY'")" 0

is "the repositories are listed" "$(call k0_deposit_repositories '{}' | field length)" 3
R=$(call k0_deposit_story '{"external_id":"n1","repository":"Shop","title":"Winter tyres","body":"Book them","prompt":"Go"}')
is "a story waits" "$(echo "$R" | field status)" waiting
is "with its number" "$(echo "$R" | field key)" K1
is "sent again it is the same one" "$(call k0_deposit_story '{"external_id":"n1","repository":"shop","body":"Other"}' | field key)" K1
is "one row only" "$(sql "select count(*) from story_deposits where workspace_id = '$WS'")" 1
is "its state can be asked" "$(call k0_deposit_status '{"external_id":"n1"}' | field status)" waiting
is "an id never sent is unknown" "$(call k0_deposit_status '{"external_id":"zz"}' | field status)" unknown

no() { is "$1" "$(call k0_deposit_story "$2" | field status)" refused; }
no "an unknown repository is refused" '{"external_id":"n2","repository":"nope","body":"x"}'
no "a name two repositories share is refused" '{"external_id":"n2","repository":"twin","body":"x"}'
no "a title of seven words is refused" '{"external_id":"n2","repository":"shop","title":"one two three four five six seven","body":"x"}'
no "a story with no text is refused" '{"external_id":"n2","repository":"shop","title":"Empty"}'
no "a story with no id is refused" '{"repository":"shop","body":"x"}'
is "a refusal uses no number and is not kept" "$(call k0_deposit_story '{"external_id":"n2","repository":"github.com/b/twin","title":"È già così, con sei parole","body":"x"}' | field key)" K2

is "a key cannot read the board" "$(curl -sS "$API_URL/rest/v1/records?select=uid" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" | grep -c 2222 || true)" 0
is "nor the stories waiting" "$(curl -sS "$API_URL/rest/v1/story_deposits?select=body" -H "apikey: $ANON_KEY" -H "x-k0-key: $KEY" | grep -c Book || true)" 0
is "nor take them" "$(code k0_take_deposits "{\"ws\":\"$WS\",\"machine\":\"m\",\"projects\":[]}")" 401

P="array['22222222-2222-4222-8222-222222222221']::uuid[]"
T=$(person "select k0_take_deposits('$WS', 'mac-a', $P)")
is "a computer takes only its repositories" "$(echo "$T" | field length)" 1
is "with the text" "$(echo "$T" | field 0.body)" "Book them"
is "another computer does not get it too" "$(person "select k0_take_deposits('$WS', 'mac-b', $P)")" "[]"
is "the same one gets it again" "$(person "select k0_take_deposits('$WS', 'mac-a', $P)" | field length)" 1
sql "update story_deposits set taken_at = now() - interval '6 minutes' where external_id = 'n1'"
is "after five minutes another may" "$(person "select k0_take_deposits('$WS', 'mac-b', $P)" | field length)" 1
person "select k0_deposit_done('$WS', '$(echo "$T" | field 0.id)')" >/dev/null
is "then it is created" "$(call k0_deposit_status '{"external_id":"n1"}' | field status)" created
is "and its text is gone" "$(sql "select title || body || prompt from story_deposits where external_id = 'n1'")" ""
if person "select key_hash from api_keys" >/dev/null 2>&1; then is "the hash cannot be read" yes no; else echo "ok   the hash cannot be read"; fi

sql "update api_keys set minute_at = now(), minute_count = 30 where id = '$KID'"
is "the thirty-first in a minute is too many" "$(code k0_deposit_story '{"external_id":"n3","repository":"shop","body":"x"}')" 429
sql "update api_keys set minute_at = now() - interval '2 minutes', day_count = 500 where id = '$KID'"
is "and the five hundred and first in a day" "$(code k0_deposit_story '{"external_id":"n3","repository":"shop","body":"x"}')" 429

sql "update accounts set approved = false where id = '$U'"
is "an account shut out shuts its keys" "$(code k0_deposit_repositories '{}')" 401
sql "update accounts set approved = true where id = '$U'"
person "select k0_revoke_api_key('$KID')" >/dev/null
is "a revoked key opens nothing" "$(code k0_deposit_repositories '{}')" 401
KEY=
is "nor does no key at all" "$(code k0_deposit_repositories '{}')" 401

sql "delete from auth.users where id = '$U'"
[ "$BAD" = 0 ] && echo "all good"
exit "$BAD"
