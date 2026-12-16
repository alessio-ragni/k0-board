-- Takes back 20261216210000_k0_portal.sql, and leaves k0 Cloud as 20261216200000_k0_tickets_api.sql had it.
-- Only for when it has to go at once: a smaller trouble is better mended with a new migration.
--
-- It comes off before 20261216200000_k0_tickets_api.sql does, if that one has to go too. The page of
-- the requests (site/app/requests.html) stops working: put back the site of before, or take it off.
--
--   psql "$DB_URL" -v ON_ERROR_STOP=1 -1 -f supabase/rollback/20261216210000_k0_portal.sql
--   supabase migration repair --status reverted 20261216210000
--
-- What is lost: what each person had opened. What stays: every request, comment and file, the names in
-- the history, what was closed or corrected, and the types and days of the projects, which k0 goes on using.
--
-- Two things come back with it: whoever runs a project no longer gets in as a person of it, and somebody
-- signed in can again make a link that opens a file after they were removed.
--
-- Tried by applying it on a Supabase of one's own and comparing what is left with a database that never
-- had it: no difference (supabase/tests/rollback.sh).

alter policy "k0: who sees a ticket reads its files" on storage.objects
  using (bucket_id = 'ticket-attachments' and public.k0_may_read_file(name));
alter policy "k0: who sees a ticket sends files" on storage.objects
  with check (bucket_id = 'ticket-attachments' and public.k0_may_send_file(name));

drop function public.k0_client_ask(uuid, uuid, text, boolean, text, text, uuid, text);
drop table public.client_seen;
delete from public.client_acts where kind = 'change';
alter table public.client_acts drop constraint client_acts_kind_check;
alter table public.client_acts add constraint client_acts_kind_check check (kind in ('ticket', 'comment'));

-- As they were before it.
CREATE OR REPLACE FUNCTION public.k0_client_ask(space uuid, request uuid, original text, blocking boolean DEFAULT false, blocking_scope text DEFAULT NULL::text, module text DEFAULT NULL::text)
 RETURNS jsonb
 language plpgsql
 SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
declare
  m space_members := k0_client_in(space);
  wanted text := btrim(coalesce(k0_client_ask.module, ''));
  said text := btrim(coalesce(k0_client_ask.original, ''), E' \t\n\r');
  blocks boolean := coalesce(k0_client_ask.blocking, false);
  n integer;
begin
  perform k0_lock_board(m.workspace_id);
  if request is null then
    raise sqlstate 'PT400' using message = 'A request needs an id.';
  end if;
  if exists (select 1 from records r where r.workspace_id = m.workspace_id and r.kind = 'ticket' and r.uid = request) then
    if (k0_client_sees(m.workspace_id, request)).data->>'requester_id' is distinct from auth.uid()::text then
      raise sqlstate 'PT409' using message = 'This id belongs to another request.';
    end if;
    return k0_client_ticket(space, request);
  end if;
  if said = '' then
    raise sqlstate 'PT400' using message = 'Write what you need.';
  elsif length(said) > 20000 then
    raise sqlstate 'PT400' using message = 'This is too long: at most 20,000 characters.';
  elsif blocks and coalesce(k0_client_ask.blocking_scope, '') not in ('everyone', 'requester') then
    raise sqlstate 'PT400' using message = 'Say who it blocks: "everyone" or "requester".';
  elsif wanted <> '' and not exists (
      select 1 from records r, jsonb_array_elements(coalesce(r.data->'modules', '[]'::jsonb)) x
       where r.workspace_id = m.workspace_id and r.kind = 'space' and r.uid = space and x->>'name' = wanted) then
    raise sqlstate 'PT400' using message = 'This project has no such module.';
  end if;
  perform k0_client_count('ticket', 10, 50);
  update workspaces w set next_ticket = w.next_ticket + 1 where w.id = m.workspace_id returning w.next_ticket - 1 into n;
  perform k0_client_row(m.workspace_id, 'ticket', request, jsonb_build_object(
    'key_num', n, 'space_uid', space, 'status', 'New', 'source', 'portal',
    'requester', k0_client_name(), 'requester_id', auth.uid(), 'title', '', 'original', said, 'type', '', 'module', wanted,
    'blocking', blocks::int, 'blocking_scope', case when blocks then k0_client_ask.blocking_scope else '' end,
    'requested_at', k0_ms(), 'created_at', k0_ms(), 'updated_at', k0_ms()));
  return k0_client_ticket(space, request);
end $function$
;

CREATE OR REPLACE FUNCTION public.k0_client_attach(space uuid, ticket uuid, file uuid, name text)
 RETURNS jsonb
 language plpgsql
 SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
declare
  t records := k0_client_ticket_row(space, ticket);
  path text := k0_client_upload_path(space, ticket, file);
  kept jsonb;
begin
  perform k0_lock_board(t.workspace_id);
  if not exists (select 1 from records r where r.workspace_id = t.workspace_id and r.kind = 'ticket_attachment' and r.uid = file) then
    select o.metadata into kept from storage.objects o
     where o.bucket_id = 'ticket-attachments' and o.name = path and o.owner_id = auth.uid()::text;
    if kept is null then
      raise sqlstate 'PT404' using message = 'This file has not arrived. Send it again.';
    end if;
    if (select count(*) from k0_ticket_parts(t, 'ticket_attachment')) >= 20 then
      raise sqlstate 'PT400' using message = 'A request holds at most 20 files.';
    end if;
    perform k0_client_row(t.workspace_id, 'ticket_attachment', file, jsonb_build_object(
      'ticket_id_uid', ticket, 'name', left(coalesce(nullif(btrim(k0_client_attach.name), ''), 'file'), 200),
      'mime', kept->>'mimetype', 'size', (kept->>'size')::bigint, 'storage_path', path, 'at', k0_ms()));
  end if;
  return k0_client_ticket(space, ticket);
end $function$
;

CREATE OR REPLACE FUNCTION public.k0_client_comment(space uuid, ticket uuid, comment uuid, said text)
 RETURNS jsonb
 language plpgsql
 SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
declare
  t records := k0_client_ticket_row(space, ticket);
  words text := btrim(coalesce(k0_client_comment.said, ''), E' \t\n\r');
  there records;
begin
  perform k0_lock_board(t.workspace_id);
  select r.* into there from records r where r.workspace_id = t.workspace_id and r.kind = 'ticket_comment' and r.uid = comment;
  if there.uid is null then
    if comment is null or words = '' then
      raise sqlstate 'PT400' using message = 'Write something first.';
    end if;
    perform k0_client_say(t, comment, words);
  elsif there.data->>'ticket_id_uid' is distinct from ticket::text then
    raise sqlstate 'PT409' using message = 'This id belongs to another comment.';
  end if;
  return k0_client_ticket(space, ticket);
end $function$
;

CREATE OR REPLACE FUNCTION public.k0_client_count(what text, an_hour integer, a_day integer)
 RETURNS void
 language plpgsql
 SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
declare
  lately integer;
  today integer;
begin
  delete from client_acts c where c.account_id = auth.uid() and c.at < now() - interval '1 day';
  select count(*) filter (where c.at > now() - interval '1 hour'), count(*) into lately, today
    from client_acts c where c.account_id = auth.uid() and c.kind = what;
  if lately >= an_hour or today >= a_day then
    raise sqlstate 'PT429' using message = case what
      when 'ticket' then format('Too many requests: at most %s an hour and %s a day. Try again later.', an_hour, a_day)
      else format('Too many comments: at most %s an hour. Try again later.', an_hour) end;
  end if;
  insert into client_acts (account_id, kind) values (auth.uid(), what);
end $function$
;

CREATE OR REPLACE FUNCTION public.k0_client_head(t records)
 RETURNS jsonb
 language sql
 STABLE SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
  select jsonb_build_object(
    'id', t.uid,
    'key', case when (d->>'key_num')::bigint > 0 then 'T' || (d->>'key_num') end,
    'title', coalesce(nullif(btrim(d->>'title'), ''),
                      left(btrim((regexp_match(d->>'original', '[^\s][^\n\r]*'))[1]), 80), 'Untitled'),
    'status', d->>'status',
    'type', coalesce(d->>'type', ''),
    'module', coalesce(d->>'module', ''),
    'blocking', coalesce(d->>'blocking', '0') in ('1', 'true'),
    'blocking_scope', coalesce(d->>'blocking_scope', ''),
    'requester', k0_shown_name(d->>'requester'),
    'mine', coalesce(d->>'requester_id' = auth.uid()::text, false),
    'requested_at', (d->>'requested_at')::bigint,
    'links', coalesce(d->'links', (select jsonb_agg(jsonb_build_object('url', l.data->>'url', 'label', l.data->>'label'))
                         from k0_ticket_parts(t, 'ticket_link') l), '[]'::jsonb),
    'comments', (select count(*) from k0_ticket_parts(t, 'ticket_comment')),
    'last_comment', (select k0_client_comment_view(c) from k0_ticket_parts(t, 'ticket_comment') c
                      order by (c.data->>'at')::bigint desc, c.seq desc limit 1))
    from (select (k0_ticket_now(t)).data as d offset 0) n
$function$
;

CREATE OR REPLACE FUNCTION public.k0_client_member(space uuid)
 RETURNS space_members
 language sql
 STABLE SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
  select m from space_members m
    join records r on r.workspace_id = m.workspace_id and r.kind = 'space' and r.uid = m.space_uid and not r.deleted
   where m.space_uid = space and m.account_id = auth.uid() and m.removed_at is null
$function$
;

CREATE OR REPLACE FUNCTION public.k0_client_reopen(space uuid, ticket uuid, why text)
 RETURNS jsonb
 language plpgsql
 SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
declare
  t records := k0_client_ticket_row(space, ticket);
  words text := btrim(coalesce(k0_client_reopen.why, ''), E' \t\n\r');
begin
  perform k0_lock_board(t.workspace_id);
  t := k0_client_ticket_row(space, ticket);
  if words = '' then
    raise sqlstate 'PT400' using message = 'Say why you are reopening it.';
  elsif k0_client_status(t) not in ('Online', 'Answered', 'Validated', 'Closed') then
    raise sqlstate 'PT409' using message = 'This request is still open: write a comment instead.';
  end if;
  perform k0_client_say(t, gen_random_uuid(), words);
  perform k0_client_row(t.workspace_id, 'ticket_event', gen_random_uuid(), jsonb_build_object(
    'ticket_id_uid', t.uid, 'kind', 'reopened', 'status', '', 'by', 'client', 'at', k0_ms()));
  return k0_client_ticket(space, ticket);
end $function$
;

CREATE OR REPLACE FUNCTION public.k0_client_say(t records, comment uuid, said text)
 RETURNS void
 language plpgsql
 SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
begin
  if length(said) > 10000 then
    raise sqlstate 'PT400' using message = 'This is too long: at most 10,000 characters.';
  end if;
  perform k0_client_count('comment', 60, 1440);
  perform k0_client_row(t.workspace_id, 'ticket_comment', comment, jsonb_build_object(
    'ticket_id_uid', t.uid, 'voice', 'client', 'author', k0_client_name(), 'text', said, 'at', k0_ms()));
end $function$
;

CREATE OR REPLACE FUNCTION public.k0_client_spaces()
 RETURNS jsonb
 language sql
 STABLE SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
  select coalesce(jsonb_agg(jsonb_build_object(
      'space', m.space_uid, 'name', r.data->>'name', 'sees', m.sees,
      'modules', (select coalesce(jsonb_agg(x.value->>'name' order by x.ordinality), '[]'::jsonb)
                    from jsonb_array_elements(coalesce(r.data->'modules', '[]'::jsonb)) with ordinality x))
    order by lower(r.data->>'name')), '[]'::jsonb)
    from space_members m
    join records r on r.workspace_id = m.workspace_id and r.kind = 'space' and r.uid = m.space_uid and not r.deleted
   where m.account_id = auth.uid() and m.removed_at is null
$function$
;

CREATE OR REPLACE FUNCTION public.k0_client_validate(space uuid, ticket uuid)
 RETURNS jsonb
 language plpgsql
 SECURITY DEFINER
 SET search_path TO 'public'
AS $function$
declare
  t records := k0_client_ticket_row(space, ticket);
  at_now text;
begin
  perform k0_lock_board(t.workspace_id);
  t := k0_client_ticket_row(space, ticket);
  at_now := k0_client_status(t);
  if at_now in ('Online', 'Answered') then
    perform k0_client_row(t.workspace_id, 'ticket_event', gen_random_uuid(), jsonb_build_object(
      'ticket_id_uid', t.uid, 'kind', 'validated', 'status', '', 'by', 'client', 'at', k0_ms()));
  elsif at_now <> 'Validated' then
    raise sqlstate 'PT409' using message = 'Only a request that is Online or Answered can be validated.';
  end if;
  return k0_client_ticket(space, ticket);
end $function$
;

revoke execute on function public.k0_client_ask(uuid, uuid, text, boolean, text, text) from public, anon;
grant execute on function public.k0_client_ask(uuid, uuid, text, boolean, text, text) to authenticated;

-- Nothing uses these any more.
drop function public.k0_storage_does(boolean), public.k0_client_seen(uuid, uuid), public.k0_client_close(uuid, uuid),
  public.k0_client_edit(uuid, uuid, text, text), public.k0_client_did(public.records, text, jsonb), public.k0_file_name(text, text),
  public.k0_ticket_unread(public.records, text), public.k0_ticket_mark(public.records, text), public.k0_ticket_times(public.records, text),
  public.k0_client_side(uuid), public.k0_space_types(jsonb), public.k0_space_modules(jsonb), public.k0_space_data(uuid, uuid);
