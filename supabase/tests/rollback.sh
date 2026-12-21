#!/bin/sh
# Takes the reports of problems back, then the page of the requests, and then the tickets API, on a Supabase on this
# computer (never the one online), and compares what is left each time with a database that never had
# it. It resets that database, more than once.
#
#   supabase start -x studio,imgproxy,edge-runtime,logflare,vector,realtime,mailpit,postgres-meta
#   sh supabase/tests/rollback.sh
#   supabase stop --no-backup
set -eu
cd "$(dirname "$0")/../.."
eval "$(supabase status -o env 2>/dev/null | grep -E '^DB_URL=')"
case "$DB_URL" in *@127.0.0.1:*|*@localhost:*) ;; *) echo "not a local Supabase" >&2; exit 1 ;; esac
TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
look() { # what is there, in words that do not depend on when it was made; pg_cron's own stays on purpose
  psql "$DB_URL" -qAt <<'S' | LC_ALL=C sort
select 'function', p.oid::regprocedure, md5(p.prosrc), p.provolatile, p.prosecdef, (select string_agg(a::text, ' ' order by a::text) from unnest(p.proacl) a) from pg_proc p where p.pronamespace = 'public'::regnamespace;
select 'column', table_name, column_name, data_type, column_default, is_nullable from information_schema.columns where table_schema = 'public';
select 'constraint', conrelid::regclass, conname, pg_get_constraintdef(oid) from pg_constraint where connamespace = 'public'::regnamespace;
select 'index', indexdef from pg_indexes where schemaname in ('public');
select 'trigger', tgrelid::regclass, pg_get_triggerdef(oid) from pg_trigger where not tgisinternal and tgrelid::regclass::text not like 'cron.%';
select 'policy', schemaname, tablename, policyname, roles, cmd, qual, with_check from pg_policies where schemaname <> 'cron';
select 'grant', table_name, column_name, grantee, privilege_type from information_schema.column_privileges where table_schema = 'public';
S
}
BAD=0
# Applied last, so taken back first: on a database of its own, that has everything.
supabase db reset --version 20261217090000 >/dev/null 2>&1; look > "$TMP/before"
supabase db reset --version 20261221140000 >/dev/null 2>&1; look > "$TMP/after"
psql "$DB_URL" -v ON_ERROR_STOP=1 -1 -qAt -f supabase/rollback/20261221140000_k0_problem_reports.sql >/dev/null
look > "$TMP/without"
if cmp -s "$TMP/before" "$TMP/after"; then echo "FAIL the reports changed nothing?"; BAD=1; fi
if diff "$TMP/before" "$TMP/without"; then echo "ok   the reports go, and the rest is as it was"; else echo "FAIL without the reports it is not as it was"; BAD=1; fi
supabase db reset --version 20261216180000 >/dev/null 2>&1
look > "$TMP/never"
supabase db reset --version 20261216200000 >/dev/null 2>&1
look > "$TMP/with"
supabase db reset --version 20261216210000 >/dev/null 2>&1
look > "$TMP/portal"
# Something in each of the places that go.
psql "$DB_URL" -v ON_ERROR_STOP=1 -qAt <<'S' >/dev/null
insert into auth.users (id, aud, role, email, raw_user_meta_data, raw_app_meta_data) values (gen_random_uuid(), 'authenticated', 'authenticated', 'back@back.test', '{}', '{"provider":"google"}');
insert into records (workspace_id, kind, uid, data) select w.id, 'ticket', gen_random_uuid(), jsonb_build_object('space_uid', gen_random_uuid(), 'original', 'x', 'status', 'New', 'requested_at', 1) from workspaces w;
insert into api_keys (workspace_id, created_by, name, scope, space_uid, hint, key_hash) select w.id, w.owner_id, 'x', 'tickets', gen_random_uuid(), 'k0_', 'x' from workspaces w;
insert into client_acts (account_id, kind) select id, 'change' from accounts;
insert into client_seen (account_id, workspace_id, ticket, mark) select a.id, w.id, gen_random_uuid(), 'New 0 0' from accounts a, workspaces w;
insert into ticket_webhooks (workspace_id, space_uid, url, events, secret_id) select w.id, gen_random_uuid(), 'https://example.com', '{ticket.created}', vault.create_secret('x', 'k0_webhook_x') from workspaces w;
S
if psql "$DB_URL" -v ON_ERROR_STOP=1 -1 -qAt -f supabase/rollback/20261216210000_k0_portal.sql >/dev/null; then look > "$TMP/api"; else : > "$TMP/api"; fi
if cmp -s "$TMP/with" "$TMP/portal"; then echo "FAIL the portal changed nothing?"; BAD=1; fi
if diff "$TMP/with" "$TMP/api"; then echo "ok   the portal goes, and the API is as it was"; else echo "FAIL without the portal it is not as it was"; BAD=1; fi
psql "$DB_URL" -v ON_ERROR_STOP=1 -1 -qAt -f supabase/rollback/20261216200000_k0_tickets_api.sql >/dev/null
look > "$TMP/back"
if cmp -s "$TMP/never" "$TMP/with"; then echo "FAIL the two migrations changed nothing?"; BAD=1; fi
if diff "$TMP/never" "$TMP/back"; then echo "ok   nothing of it is left, and nothing else is missing"; else echo "FAIL it is not as it was"; BAD=1; fi
LEFT=$(psql "$DB_URL" -qAt -c "select (select count(*) from records where kind = 'ticket'), (select count(*) from api_keys), (select count(*) from vault.secrets where name like 'k0_webhook%'), (select count(*) from cron.job)")
if [ "$LEFT" = '1|0|0|0' ]; then echo "ok   the request stays, the keys, the secrets and the round go"; else echo "FAIL left: $LEFT"; BAD=1; fi
supabase db reset >/dev/null 2>&1
exit $BAD
