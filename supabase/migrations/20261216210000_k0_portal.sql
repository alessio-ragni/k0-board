-- The page where a client follows their requests, site/app/requests.html: what it needs on top of the
-- doors of 20261216150000_k0_people.sql.
--
-- Whoever runs the project comes in through the same doors as its people, and sees everything. The
-- name of who did something goes with it into the history. A request can be closed while nobody is
-- working on it, and its type and module corrected; both are rows that the computer with the board
-- reads, like everything else a client does (k0_ticket_now). docs/client-api.md is the manual.

-- ── What each person has read ────────────────────────────────────────────────
-- What a request looked like the last time its page was opened (k0_ticket_mark): everything the list
-- shows of it, and how many comments and files it had. Never a time: the computers that answer have clocks of their own.
create table public.client_seen (
  account_id   uuid not null references public.accounts (id) on delete cascade,
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  ticket       uuid not null,
  mark         text not null,
  at           timestamptz not null default now(),
  primary key (account_id, ticket)
);
create index client_seen_workspace on public.client_seen (workspace_id);
alter table public.client_seen enable row level security;
revoke all on public.client_seen from anon, authenticated;

-- ── Who comes in ─────────────────────────────────────────────────────────────

-- What the caller is in a project that is still there. Whoever has the board is in every project of
-- it, from the beginning and seeing everything, without being one of its people.
create or replace function public.k0_client_member(space uuid) returns public.space_members
language sql stable security definer set search_path = public as $$
  select x from (
    select row(r.workspace_id, r.uid, auth.uid(), 'all', to_timestamp(0), null)::space_members as x, 1 as n
      from records r where r.kind = 'space' and r.uid = space and not r.deleted and k0_is_member(r.workspace_id)
    union all
    select m, 2 from space_members m
      join records r on r.workspace_id = m.workspace_id and r.kind = 'space' and r.uid = m.space_uid and not r.deleted
     where m.space_uid = space and m.account_id = auth.uid() and m.removed_at is null) c
   order by n limit 1
$$;

-- Which side the caller is on, as the history says it.
create or replace function public.k0_client_side(ws uuid) returns text
language sql stable security definer set search_path = public as $$
  select case when k0_is_member(ws) then 'owner' else 'client' end
$$;

-- ── What a project allows ────────────────────────────────────────────────────

-- Everybody's types, then those the project adds, each word once: types_with in core/src/db.rs.
create or replace function public.k0_space_types(project jsonb) returns text[]
language sql immutable set search_path = public as $$
  select array_agg(t order by n) from (
    select distinct on (lower(t)) t, n from (
      select btrim(a.t) as t, a.n from unnest(array['Bug', 'Feature', 'Change', 'Question', 'Chore']) with ordinality a (t, n)
      union all
      select btrim(b.value #>> '{}'), 100 + b.ordinality
        from jsonb_array_elements(case when jsonb_typeof(project->'types') = 'array' then project->'types' else '[]' end)
             with ordinality b where jsonb_typeof(b.value) = 'string') every
     where t <> '' order by lower(t), n) once
$$;

create or replace function public.k0_space_modules(project jsonb) returns text[]
language sql immutable set search_path = public as $$
  select coalesce(array_agg(x.value->>'name' order by x.ordinality), '{}')
    from jsonb_array_elements(case when jsonb_typeof(project->'modules') = 'array' then project->'modules' else '[]' end)
         with ordinality x
$$;

create or replace function public.k0_space_data(ws uuid, space uuid) returns jsonb
language sql stable security definer set search_path = public as $$
  select r.data from records r where r.workspace_id = ws and r.kind = 'space' and r.uid = space and not r.deleted
$$;

-- `validate_days` is what the computer goes by: put_space in core/src/db.rs.
create or replace function public.k0_client_spaces() returns jsonb
language sql stable security definer set search_path = public as $$
  select coalesce(jsonb_agg(jsonb_build_object(
      'space', c.space, 'name', c.data->>'name', 'sees', c.sees, 'own', c.own,
      'modules', to_jsonb(k0_space_modules(c.data)), 'types', to_jsonb(k0_space_types(c.data)),
      'validate_days', case when jsonb_typeof(c.data->'validate_days') = 'number'
                             and c.data->>'validate_days' ~ '^\d{1,3}$' and (c.data->>'validate_days')::int between 1 and 365
                            then (c.data->>'validate_days')::int else 7 end)
    order by lower(c.data->>'name'), c.space), '[]'::jsonb)
    from (
      select r.uid as space, r.data, 'all' as sees, true as own from records r
       where r.kind = 'space' and not r.deleted
         and r.workspace_id in (select m.workspace_id from memberships m where m.account_id = auth.uid())
         and k0_is_member(r.workspace_id)
      union all
      select m.space_uid, r.data, m.sees, false from space_members m
        join records r on r.workspace_id = m.workspace_id and r.kind = 'space' and r.uid = m.space_uid and not r.deleted
       where m.account_id = auth.uid() and m.removed_at is null and not k0_is_member(m.workspace_id)) c
$$;

-- ── What a request shows ─────────────────────────────────────────────────────

-- When the client first heard back (what they did themselves is no answer), when the work was taken on and when it was over, each with how
-- long it took: times in core/src/tickets.rs, counting too what no computer has read yet.
create or replace function public.k0_ticket_times(t public.records, status_now text) returns jsonb
language sql stable security definer set search_path = public as $$
  with e as (
    select r.data->>'kind' as kind, r.data->>'status' as status, r.data->>'by' as side, (r.data->>'at')::bigint as at, r.data->>'settled_at' as settled
      from k0_ticket_parts(t, 'ticket_event') r
  ), said as (
    select (c.data->>'at')::bigint as at from k0_ticket_parts(t, 'ticket_comment') c where c.data->>'voice' <> 'client'
  ), x as (
    select (select min(at) from (select at from said
                                 union all select at from e where kind = 'status' and status <> 'New' and side <> 'client') f) as first_reply,
           (select min(at) from e where kind = 'status' and status = 'In progress') as taken_on,
           case when status_now in ('Validated', 'Closed') then
             (select max(at) from e where (kind = 'status' and status in ('Validated', 'Closed'))
                                       or (kind in ('validated', 'closed') and settled is null)) end as closed
  )
  select jsonb_build_object(
    'first_reply', case when first_reply is not null then jsonb_build_object('at', first_reply, 'after', greatest(first_reply - asked, 0)) end,
    'taken_on', case when taken_on is not null then jsonb_build_object('at', taken_on, 'after', greatest(taken_on - asked, 0)) end,
    'closed', case when closed is not null then jsonb_build_object('at', closed, 'after', greatest(closed - asked, 0)) end)
    from x, (select coalesce((t.data->>'requested_at')::bigint, 0) as asked) r
$$;

-- The addresses in a text, once each: links_in in core/src/tickets.rs, which a computer runs on what a
-- client wrote. supabase/tests/links.json is what both have to answer. A client writes the text and the
-- list reads it again every time, so it costs no more than its length whatever is in it: one address is
-- at most 2,000 characters, one text gives at most 50, and the end is looked at once, never letter by letter.
create function public.k0_links_in(said text) returns setof text
language plpgsql immutable set search_path = public as $$
declare
  u text;
  body text; -- without any of the signs at the end
  tail text; -- those signs
  pair text;
  room integer;
  keep integer;
  host text;
  found_so_far text[] := '{}';
begin
  -- Spaces and letters are spelled out: what \s and \m mean depends on the language of the database.
  for u in select m[1] from regexp_matches(coalesce(said, ''),
      '(?:^|[^A-Za-z0-9_])([Hh][Tt][Tt][Pp][Ss]?://[^\t-\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000<>"''`«»“”]+)', 'g') m
  loop
    continue when length(u) > 2000;
    body := rtrim(u, '.,;:!?*…)]}');
    tail := substr(u, length(body) + 1);
    keep := 0;
    -- A bracket at the end stays while the address opened one for it, and so does all that is before it.
    foreach pair in array array['()', '[]', '{}'] loop
      room := least(length(replace(body, right(pair, 1), '')) - length(replace(body, left(pair, 1), '')),
                    length(tail) - length(replace(tail, right(pair, 1), '')));
      if room > 0 then
        keep := greatest(keep, length(array_to_string((string_to_array(tail, right(pair, 1)))[1:room], ' ')) + 1);
      end if;
    end loop;
    u := body || left(tail, keep);
    host := split_part(split_part(substring(u from '^[^:]+://([^/?#]*)'), '@', -1), ':', 1);
    if host <> '' and u <> all (found_so_far) then
      found_so_far := found_so_far || u;
      return next u;
      exit when cardinality(found_so_far) = 50;
    end if;
  end loop;
end $$;

-- What a request looks like to a client, in a word that changes when it does. `d` is its data as it is
-- now (k0_ticket_now). What a computer fills in by itself when it first reads a request is not a
-- change: the title made from the first line, the links already there in the text.
create function public.k0_ticket_mark(t public.records, d jsonb) returns text
language sql stable security definer set search_path = public as $$
  select md5(jsonb_build_array(
    d->>'status',
    case when btrim(coalesce(d->>'title', '')) = first.line
           or (right(btrim(d->>'title'), 1) = '…' and starts_with(first.line, left(btrim(d->>'title'), -1))) then ''
         else btrim(coalesce(d->>'title', '')) end,
    coalesce(d->>'type', ''), coalesce(d->>'module', ''),
    coalesce(d->>'blocking', '0') in ('1', 'true'), coalesce(d->>'blocking_scope', ''),
    (select count(*) from k0_ticket_parts(t, 'ticket_comment')),
    (select count(*) from k0_ticket_parts(t, 'ticket_attachment')),
    (select coalesce(jsonb_agg(distinct u order by u), '[]') from (
      select l->>'url' as u from jsonb_array_elements(d->'links') l where d ? 'links'
      union all
      select l.data->>'url' from k0_ticket_parts(t, 'ticket_link') l where not d ? 'links'
      union all
      select x from k0_links_in(t.data->>'original') x where t.data->>'settled_at' is null and not d ? 'links'
      union all
      select x from k0_ticket_parts(t, 'ticket_comment') c, k0_links_in(c.data->>'text') x
       where c.data->>'settled_at' is null and c.data->>'voice' = 'client') links))::text)
    from (select coalesce(nullif(btrim((regexp_match(t.data->>'original', '[^\s][^\n\r]*'))[1]), ''), 'Untitled') as line) first
$$;

-- Whether something changed since the caller last opened it. One never opened counts as changed
-- when something happened on it after they came in: what was there before is not news.
-- Not looked at inside a trigger: what a webhook sends has no `unread` (k0_ticket_seen_by_api), and a
-- computer writing two hundred rows would read every comment again for each.
create function public.k0_ticket_unread(t public.records, d jsonb) returns boolean
language sql stable security definer set search_path = public as $$
  select pg_trigger_depth() = 0 and coalesce(
    (select s.mark <> k0_ticket_mark(t, d) from client_seen s where s.account_id = auth.uid() and s.ticket = t.uid),
    (select greatest((t.data->>'requested_at')::bigint,
                     (select max((r.data->>'at')::bigint) from records r
                       where r.workspace_id = t.workspace_id and not r.deleted and r.data->>'ticket_id_uid' = t.uid::text
                         and (r.kind in ('ticket_comment', 'ticket_attachment')
                              or (r.kind = 'ticket_event' and r.data->>'kind' in ('status', 'edited')))))
            > extract(epoch from m.joined_at) * 1000
       from k0_client_member((t.data->>'space_uid')::uuid) m),
    false)
$$;

-- As in 20261216190000_k0_ticket_now.sql, with `times` and `unread`.
create or replace function public.k0_client_head(t public.records) returns jsonb
language sql stable security definer set search_path = public as $$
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
                      order by (c.data->>'at')::bigint desc, c.seq desc limit 1),
    'times', k0_ticket_times(t, d->>'status'),
    'unread', k0_ticket_unread(t, d))
    from (select (k0_ticket_now(t)).data as d offset 0) n
$$;

-- ── What a person does ───────────────────────────────────────────────────────

-- Opens a request: the whole of it, and from now on it is read. The mark is of what is handed out
-- here, so something that arrives a moment later is still news. `closable` is for the page's button.
create or replace function public.k0_client_seen(space uuid, ticket uuid) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  t records := k0_client_ticket_row(space, ticket);
  whole jsonb;
begin
  perform k0_lock_board(t.workspace_id);
  t := k0_client_ticket_row(space, ticket);
  whole := k0_client_view(t) || '{"unread": false}';
  whole := whole || jsonb_build_object('closable',
    k0_may_close(whole->>'status', k0_client_side(t.workspace_id), t.data->>'held_status'));
  insert into client_seen (account_id, workspace_id, ticket, mark)
  values (auth.uid(), t.workspace_id, t.uid, k0_ticket_mark(t, (k0_ticket_now(t)).data))
  on conflict on constraint client_seen_pkey do update set mark = excluded.mark, at = now();
  return whole;
end $$;

alter table public.client_acts drop constraint client_acts_kind_check;
alter table public.client_acts add constraint client_acts_kind_check check (kind in ('ticket', 'comment', 'change'));

create or replace function public.k0_client_count(what text, an_hour integer, a_day integer) returns void
language plpgsql security definer set search_path = public as $$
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
      when 'comment' then format('Too many comments: at most %s an hour. Try again later.', an_hour)
      else format('Too many changes: at most %s an hour. Try again later.', an_hour) end;
  end if;
  insert into client_acts (account_id, kind) values (auth.uid(), what);
end $$;

-- A line of what somebody did to a request, with their name.
create or replace function public.k0_client_did(t public.records, what text, more jsonb default '{}') returns void
language plpgsql security definer set search_path = public as $$
begin
  perform k0_client_row(t.workspace_id, 'ticket_event', gen_random_uuid(), jsonb_build_object(
    'ticket_id_uid', t.uid, 'kind', what, 'status', '', 'by', k0_client_side(t.workspace_id), 'who', k0_client_name(),
    'at', k0_ms()) || more);
end $$;

-- Asks for something. `request` is an id the page makes up: sent twice, it is one request.
-- Whoever runs the project can say who asked for it: `requester_id`, one of its people, or
-- `requester`, a name. The history says that it was they who opened it.
drop function public.k0_client_ask(uuid, uuid, text, boolean, text, text);
create function public.k0_client_ask(
  space uuid, request uuid, original text, blocking boolean default false, blocking_scope text default null, module text default null,
  requester_id uuid default null, requester text default null
) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  m space_members := k0_client_in(space);
  side text := k0_client_side(m.workspace_id);
  wanted text := btrim(coalesce(k0_client_ask.module, ''));
  said text := btrim(coalesce(k0_client_ask.original, ''), E' \t\n\r');
  blocks boolean := coalesce(k0_client_ask.blocking, false);
  who text := k0_client_name();
  who_id uuid := auth.uid();
  n integer;
begin
  perform k0_lock_board(m.workspace_id);
  if request is null then
    raise sqlstate 'PT400' using message = 'A request needs an id.';
  end if;
  if exists (select 1 from records r where r.workspace_id = m.workspace_id and r.kind = 'ticket' and r.uid = request) then
    if (k0_client_sees(m.workspace_id, request)).uid is null
       or (side = 'client' and (k0_client_sees(m.workspace_id, request)).data->>'requester_id' is distinct from auth.uid()::text) then
      raise sqlstate 'PT409' using message = 'This id belongs to another request.';
    end if;
    return k0_client_seen(space, request);
  end if;
  if k0_client_ask.requester_id is not null or btrim(coalesce(k0_client_ask.requester, '')) <> '' then
    if side <> 'owner' then
      raise sqlstate 'PT403' using message = 'Only whoever runs the project opens a request for somebody else.';
    end if;
    who_id := k0_client_ask.requester_id;
    if who_id is null then
      who := left(k0_shown_name(k0_client_ask.requester), 200);
    else
      select left(k0_shown_name(coalesce(nullif(btrim(a.name), ''), a.email)), 200) into who
        from space_members x join accounts a on a.id = x.account_id
       where x.space_uid = k0_client_ask.space and x.account_id = who_id and x.removed_at is null;
      if who is null then
        raise sqlstate 'PT400' using message = 'This person is not in the project.';
      end if;
    end if;
    if who = '' then
      raise sqlstate 'PT400' using message = 'Write the name of whoever asked for it.';
    end if;
  end if;
  if said = '' then
    raise sqlstate 'PT400' using message = 'Write what you need.';
  elsif length(said) > 20000 then
    raise sqlstate 'PT400' using message = 'This is too long: at most 20,000 characters.';
  elsif blocks and coalesce(k0_client_ask.blocking_scope, '') not in ('everyone', 'requester') then
    raise sqlstate 'PT400' using message = 'Say who it blocks: "everyone" or "requester".';
  elsif wanted <> '' and wanted <> all (k0_space_modules(k0_space_data(m.workspace_id, space))) then
    raise sqlstate 'PT400' using message = 'This project has no such module.';
  end if;
  if side = 'client' then
    perform k0_client_count('ticket', 10, 50);
  end if;
  update workspaces w set next_ticket = w.next_ticket + 1 where w.id = m.workspace_id returning w.next_ticket - 1 into n;
  perform k0_client_row(m.workspace_id, 'ticket', request, jsonb_build_object(
    'key_num', n, 'space_uid', space, 'status', 'New', 'source', 'portal',
    'requester', who, 'requester_id', who_id, 'title', '', 'original', said, 'type', '', 'module', wanted,
    'blocking', blocks::int, 'blocking_scope', case when blocks then k0_client_ask.blocking_scope else '' end,
    'requested_at', k0_ms(), 'created_at', k0_ms(), 'updated_at', k0_ms()));
  -- The first line of the history, under the uid a computer would give it, so there is only one.
  perform k0_client_row(m.workspace_id, 'ticket_event', k0_derived_uid('ticket-event:' || request || ':New:asked'), jsonb_build_object(
    'ticket_id_uid', request, 'kind', 'status', 'status', 'New', 'by', side, 'who', k0_client_name(), 'at', k0_ms()));
  return k0_client_seen(space, request);
end $$;

create or replace function public.k0_client_say(t public.records, comment uuid, said text) returns void
language plpgsql security definer set search_path = public as $$
begin
  if length(said) > 10000 then
    raise sqlstate 'PT400' using message = 'This is too long: at most 10,000 characters.';
  end if;
  perform k0_client_count('comment', 60, 1440);
  perform k0_client_row(t.workspace_id, 'ticket_comment', comment, jsonb_build_object(
    'ticket_id_uid', t.uid, 'voice', k0_client_side(t.workspace_id), 'author', k0_client_name(), 'text', said, 'at', k0_ms()));
end $$;

create or replace function public.k0_client_comment(space uuid, ticket uuid, comment uuid, said text) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  t records := k0_client_ticket_row(space, ticket);
  words text := btrim(coalesce(k0_client_comment.said, ''), E' \t\n\r');
  there records;
begin
  if k0_client_side(t.workspace_id) = 'owner' then
    raise sqlstate 'PT403' using message = 'You run this project: your comments are written from k0, not from this page.';
  end if;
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
  return k0_client_seen(space, ticket);
end $$;

-- "It works." Asked again, nothing more happens.
create or replace function public.k0_client_validate(space uuid, ticket uuid) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  t records := k0_client_ticket_row(space, ticket);
  at_now text;
begin
  perform k0_lock_board(t.workspace_id);
  t := k0_client_ticket_row(space, ticket);
  at_now := k0_client_status(t);
  if at_now in ('Online', 'Answered') then
    perform k0_client_did(t, 'validated');
  elsif at_now <> 'Validated' then
    raise sqlstate 'PT409' using message = 'Only a request that is Online or Answered can be validated.';
  end if;
  return k0_client_seen(space, ticket);
end $$;

-- "It does not." The reason is required, and stays as a comment.
create or replace function public.k0_client_reopen(space uuid, ticket uuid, why text) returns jsonb
language plpgsql security definer set search_path = public as $$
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
  perform k0_client_did(t, 'reopened');
  return k0_client_seen(space, ticket);
end $$;

-- "We no longer need it." Until somebody starts working on it. Asked again, nothing more happens.
create function public.k0_client_close(space uuid, ticket uuid) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  t records := k0_client_ticket_row(space, ticket);
  at_now text;
begin
  perform k0_lock_board(t.workspace_id);
  t := k0_client_ticket_row(space, ticket);
  at_now := k0_client_status(t);
  if k0_may_close(at_now, k0_client_side(t.workspace_id), t.data->>'held_status') then
    perform k0_client_count('change', 120, 1000);
    perform k0_client_did(t, 'closed');
  elsif at_now <> 'Closed' then
    raise sqlstate 'PT409' using message = 'A request can be closed only until the work on it starts. Write a comment instead.';
  end if;
  return k0_client_seen(space, ticket);
end $$;

-- Corrects the type or the module, to one the project has or to none. What is not sent stays.
create function public.k0_client_edit(space uuid, ticket uuid, type text default null, module text default null) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  t records := k0_client_ticket_row(space, ticket);
  project jsonb;
  d jsonb;
  change jsonb := '{}';
begin
  perform k0_lock_board(t.workspace_id);
  t := k0_client_ticket_row(space, ticket);
  d := (k0_ticket_now(t)).data;
  project := k0_space_data(t.workspace_id, space);
  if btrim(k0_client_edit.type) <> coalesce(d->>'type', '') then
    if btrim(k0_client_edit.type) <> '' and btrim(k0_client_edit.type) <> all (k0_space_types(project)) then
      raise sqlstate 'PT400' using message = 'This project has no such type.';
    end if;
    change := change || jsonb_build_object('type', btrim(k0_client_edit.type));
  end if;
  if btrim(k0_client_edit.module) <> coalesce(d->>'module', '') then
    if btrim(k0_client_edit.module) <> '' and btrim(k0_client_edit.module) <> all (k0_space_modules(project)) then
      raise sqlstate 'PT400' using message = 'This project has no such module.';
    end if;
    change := change || jsonb_build_object('module', btrim(k0_client_edit.module));
  end if;
  if change <> '{}' then
    perform k0_client_count('change', 120, 1000);
    perform k0_client_did(t, 'edited', jsonb_build_object('data', change::text));
  end if;
  return k0_client_seen(space, ticket);
end $$;

create or replace function public.k0_client_attach(space uuid, ticket uuid, file uuid, name text) returns jsonb
language plpgsql security definer set search_path = public as $$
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
      'ticket_id_uid', ticket, 'name', k0_file_name(k0_client_attach.name, kept->>'mimetype'),
      'mime', kept->>'mimetype', 'size', (kept->>'size')::bigint, 'storage_path', path, 'at', k0_ms()));
  end if;
  return k0_client_seen(space, ticket);
end $$;

-- A person reads a file and sends one, and nothing else: Storage would also make them a link that opens
-- it for years to whoever has it, and Remove could not reach that. k0_key_may_file says the same of a
-- program's key.
create function public.k0_storage_does(send boolean) returns boolean
language sql stable set search_path = public as $$
  select coalesce(regexp_replace(current_setting('storage.operation', true), '^storage\.', '') = any (case when send
    then array['object.upload']
    else array['object.get_authenticated', 'object.get_authenticated_info', 'object.head_authenticated_info'] end), false)
$$;
alter policy "k0: who sees a ticket reads its files" on storage.objects
  using (bucket_id = 'ticket-attachments' and public.k0_storage_does(false) and public.k0_may_read_file(name));
alter policy "k0: who sees a ticket sends files" on storage.objects
  with check (bucket_id = 'ticket-attachments' and public.k0_storage_does(true) and public.k0_may_send_file(name));

-- ── Who may call what ────────────────────────────────────────────────────────
revoke execute on function
  public.k0_links_in(text), public.k0_client_side(uuid), public.k0_space_types(jsonb), public.k0_space_modules(jsonb), public.k0_space_data(uuid, uuid),
  public.k0_ticket_times(public.records, text), public.k0_ticket_mark(public.records, jsonb),
  public.k0_ticket_unread(public.records, jsonb), public.k0_client_did(public.records, text, jsonb),
  public.k0_client_ask(uuid, uuid, text, boolean, text, text, uuid, text), public.k0_client_seen(uuid, uuid),
  public.k0_client_close(uuid, uuid), public.k0_client_edit(uuid, uuid, text, text)
  from public, anon, authenticated;
revoke execute on function public.k0_storage_does(boolean) from public, anon;
grant execute on function
  public.k0_storage_does(boolean), public.k0_client_ask(uuid, uuid, text, boolean, text, text, uuid, text), public.k0_client_seen(uuid, uuid),
  public.k0_client_close(uuid, uuid), public.k0_client_edit(uuid, uuid, text, text)
  to authenticated;
