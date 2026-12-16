-- Takes back 20261216190000_k0_ticket_now.sql and 20261216200000_k0_tickets_api.sql, and leaves k0
-- Cloud as 20261216180000_k0_file_limits.sql had it. Only for when they have to go at once: a
-- smaller trouble is better mended with a new migration.
--
-- First, anything applied after them that uses them (20261216210000_k0_portal.sql). Then:
--
--   psql "$DB_URL" -v ON_ERROR_STOP=1 -1 -f supabase/rollback/20261216200000_k0_tickets_api.sql
--   supabase migration repair --status reverted 20261216190000 20261216200000
--   supabase functions delete webhook
--
-- What is lost: the keys for requests, the webhooks and their secrets, the stream, and the emails and
-- external ids that programs gave. What stays: every request, comment and file, whoever sent them, and
-- what was corrected or closed and a computer has read already. What no computer has read yet stays as
-- a row, and is read when one wakes up. pg_cron stays installed, with nothing of k0's in it.
--
-- Tried by applying it on a Supabase of one's own and comparing what is left with a database that
-- never had the two: no difference (supabase/tests/rollback.sh).

select cron.unschedule('k0-webhooks');
drop trigger k0_ticket_watch on public.records;
drop policy "k0: a key reads the files of its project" on storage.objects;
drop policy "k0: a key sends the files it named" on storage.objects;

-- The webhooks one by one: each takes its secret out of Vault as it goes.
delete from public.ticket_webhooks;
drop trigger k0_webhook_gone on public.ticket_webhooks;

do $$
declare
  f regprocedure;
begin
  for f in
    select p.oid::regprocedure from pg_proc p where p.pronamespace = 'public'::regnamespace and p.proname = any (array[
      'k0_feed_view', 'k0_key_may_file', 'k0_new_ticket_key', 'k0_new_webhook', 'k0_own_webhook',
      'k0_project_types', 'k0_remove_webhook', 'k0_set_webhook', 'k0_test_webhook', 'k0_ticket_attach',
      'k0_ticket_caller', 'k0_ticket_close', 'k0_ticket_comment', 'k0_ticket_create',
      'k0_ticket_events', 'k0_ticket_get', 'k0_ticket_happened', 'k0_ticket_list', 'k0_ticket_look',
      'k0_ticket_named', 'k0_ticket_say', 'k0_ticket_seen_by_api', 'k0_ticket_update',
      'k0_ticket_upload_path', 'k0_ticket_validate', 'k0_ticket_watch', 'k0_ticket_words_refused',
      'k0_webhook_answers', 'k0_webhook_door', 'k0_webhook_events', 'k0_webhook_gone',
      'k0_webhook_round', 'k0_webhook_send', 'k0_webhook_url_ok', 'k0_webhook_went', 'k0_webhooks',
      'k0_ticket_now', 'k0_may_close', 'k0_link_label', 'k0_derived_uid', 'k0_file_name'])
  loop
    execute format('drop function %s', f);
  end loop;
end $$;

drop table public.webhook_deliveries, public.ticket_webhooks, public.ticket_looks, public.ticket_feed,
  public.api_files, public.api_tickets;

delete from public.api_keys where scope = 'tickets';
alter table public.api_keys
  drop constraint api_keys_space_check, drop constraint api_keys_scope_check,
  drop column space_uid, drop column reads_at, drop column reads_count,
  add constraint api_keys_scope_check check (scope in ('stories:deposit'));

-- As 20261216150000_k0_people.sql has them.
create or replace function public.k0_client_status(t public.records) returns text
language plpgsql stable security definer set search_path = public as $$
declare
  now_at text := coalesce(t.data->>'status', 'New');
  e record;
begin
  for e in
    select r.data->>'kind' as kind from records r
     where r.workspace_id = t.workspace_id and r.kind = 'ticket_event' and r.data->>'ticket_id_uid' = t.uid::text
       and not r.deleted and r.data->>'settled_at' is null and r.data->>'kind' in ('validated', 'reopened')
     order by (r.data->>'at')::bigint, r.seq
  loop
    if e.kind = 'validated' and now_at in ('Online', 'Answered') then
      now_at := 'Validated';
    elsif e.kind = 'reopened' and now_at in ('Online', 'Answered', 'Validated', 'Closed') then
      now_at := 'New';
    end if;
  end loop;
  return now_at;
end $$;

create or replace function public.k0_client_head(t public.records) returns jsonb
language sql stable security definer set search_path = public as $$
  select jsonb_build_object(
    'id', t.uid,
    'key', case when (t.data->>'key_num')::bigint > 0 then 'T' || (t.data->>'key_num') end,
    'title', coalesce(nullif(btrim(t.data->>'title'), ''),
                      left(btrim((regexp_match(t.data->>'original', '[^\s][^\n\r]*'))[1]), 80), 'Untitled'),
    'status', k0_client_status(t),
    'type', coalesce(t.data->>'type', ''),
    'module', coalesce(t.data->>'module', ''),
    'blocking', coalesce(t.data->>'blocking', '0') in ('1', 'true'),
    'blocking_scope', coalesce(t.data->>'blocking_scope', ''),
    'requester', k0_shown_name(t.data->>'requester'),
    'mine', coalesce(t.data->>'requester_id' = auth.uid()::text, false),
    'requested_at', (t.data->>'requested_at')::bigint,
    'links', coalesce((select jsonb_agg(jsonb_build_object('url', l.data->>'url', 'label', l.data->>'label'))
                         from k0_ticket_parts(t, 'ticket_link') l), '[]'::jsonb),
    'comments', (select count(*) from k0_ticket_parts(t, 'ticket_comment')),
    'last_comment', (select k0_client_comment_view(c) from k0_ticket_parts(t, 'ticket_comment') c
                      order by (c.data->>'at')::bigint desc, c.seq desc limit 1))
$$;

create or replace function public.k0_client_view(t public.records) returns jsonb
language sql stable security definer set search_path = public as $$
  select k0_client_head(t) || jsonb_build_object(
    'original', coalesce(t.data->>'original', ''),
    'comments', coalesce((select jsonb_agg(k0_client_comment_view(c)) from k0_ticket_parts(t, 'ticket_comment') c), '[]'::jsonb),
    'attachments', coalesce((select jsonb_agg(jsonb_build_object('id', f.uid, 'name', f.data->>'name', 'mime', f.data->>'mime',
                                      'size', (f.data->>'size')::bigint, 'path', f.data->>'storage_path', 'at', (f.data->>'at')::bigint))
                               from k0_ticket_parts(t, 'ticket_attachment') f), '[]'::jsonb),
    'events', coalesce((select jsonb_agg(jsonb_build_object('kind', e.data->>'kind', 'status', coalesce(e.data->>'status', ''),
                                 'by', e.data->>'by', 'at', (e.data->>'at')::bigint))
                          from k0_ticket_parts(t, 'ticket_event') e), '[]'::jsonb))
$$;
