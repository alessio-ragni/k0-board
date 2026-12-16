#!/bin/sh
# Tickets against a Postgres on this computer (never the one online): their rows are taken, their
# numbers are handed out once and apart from the stories', and only to members.
#
#   DB_URL=postgres://postgres@127.0.0.1:54322/postgres sh supabase/tests/tickets.sh
set -eu
case "$DB_URL" in *@127.0.0.1:*|*@localhost:*) ;; *) echo "not a local database: $DB_URL" >&2; exit 1 ;; esac
sql() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "$1"; }
U=11111111-1111-4111-8111-111111111112
X=11111111-1111-4111-8111-111111111113
BAD=0
is() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected <$3>, got <$2>"; BAD=1; fi; }
as() { psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt -c "set role authenticated; set request.jwt.claims = '{\"sub\":\"$1\"}'; $2" 2>&1 || true; }

sql "delete from auth.users where id in ('$U', '$X')"
sql "insert into auth.users (id, email) values ('$U', 'one@example.com'), ('$X', 'two@example.com')"
sql "update accounts set approved = true where id in ('$U', '$X')"
WS=$(sql "select id from workspaces where owner_id = '$U'")

is "looking takes no number" "$(as $U "select k0_reserve_tickets('$WS', 0)")" 1
is "still none taken" "$(as $U "select k0_reserve_tickets('$WS', 0)")" 1
is "the first ticket" "$(as $U "select k0_next_ticket('$WS')")" 1
is "the second" "$(as $U "select k0_next_ticket('$WS')")" 2
is "the stories' counter has not moved" "$(as $U "select k0_next_key('$WS')")" 1
is "past the numbers held" "$(as $U "select k0_reserve_tickets('$WS', 40)")" 41
is "and never back" "$(as $U "select k0_reserve_tickets('$WS', 3)")" 41
is "somebody else gets none" "$(as $X "select k0_next_ticket('$WS')" | grep -c 'not a member')" 1
is "nor looks" "$(as $X "select k0_reserve_tickets('$WS', 0)" | grep -c 'not a member')" 1
is "nobody signed in gets none" "$(psql "$DB_URL" -qAt -c "set role anon; select k0_next_ticket('$WS')" 2>&1 | grep -c 'permission denied')" 1
for kind in ticket ticket_comment ticket_link ticket_attachment ticket_event story; do
  as $U "insert into records (workspace_id, kind, uid) values ('$WS', '$kind', gen_random_uuid())" > /dev/null
done
is "every kind of row is taken" "$(sql "select count(*) from records where workspace_id = '$WS'")" 6
is "and no other" "$(as $U "insert into records (workspace_id, kind, uid) values ('$WS', 'ticket_secret', gen_random_uuid())" | grep -c records_kind_check)" 1
sql "delete from auth.users where id in ('$U', '$X')"
exit $BAD
