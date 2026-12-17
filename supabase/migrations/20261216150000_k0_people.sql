-- People: who a client's project lets in, the links that let them in, and what they may do there.
--
-- Somebody who comes in with an invite is a person of that project, not a user of k0: `approved`
-- stays as it was and no board is theirs. They never read or write `records`. Everything goes
-- through the functions below, which hand out named fields and only ever ADD rows: the computer
-- that has the board stays the only one that changes a ticket (core/src/tickets.rs).
--
-- Nothing here deletes what a client wrote, not removing a person and not deleting a project.
-- docs/client-api.md is the manual of the doors, docs/client-data.md of deleting on request.

-- ── Order ────────────────────────────────────────────────────────────────────
-- A computer asks for "everything after seq N". Two writes at the same moment could finish in the
-- other order than their numbers, and the row with the lower one would never be asked for. So the
-- number is taken while holding the board's lock, which goes when the write is over.
create or replace function public.k0_lock_board(ws uuid) returns void
language sql as $$
  select pg_advisory_xact_lock(hashtextextended('k0-records:' || ws, 0))
$$;

create or replace function public.k0_records_order() returns trigger
language plpgsql as $$
begin
  perform public.k0_lock_board(new.workspace_id);
  new.seq := nextval('public.records_seq');
  return new;
end $$;

create trigger records_order before insert on public.records
  for each row execute function public.k0_records_order();

create or replace function public.k0_records_touch() returns trigger
language plpgsql as $$
begin
  if new.changed_at < old.changed_at then
    return null;
  end if;
  perform public.k0_lock_board(new.workspace_id);
  new.seq := nextval('public.records_seq');
  new.updated_at := now();
  return new;
end $$;

-- What belongs to a ticket, found by the ticket.
create index records_of_ticket on public.records (workspace_id, (data->>'ticket_id_uid'))
  where kind in ('ticket_comment', 'ticket_link', 'ticket_attachment', 'ticket_event');

-- A project is named to its people by its uid alone, so no two boards may have the same one.
create unique index records_space_uid on public.records (uid) where kind = 'space';

-- ── Tables ───────────────────────────────────────────────────────────────────
create table public.space_members (
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  space_uid    uuid not null,
  account_id   uuid not null references public.accounts (id) on delete cascade,
  -- Every request of the project, or only the ones they made.
  sees         text not null default 'all' check (sees in ('all', 'own')),
  joined_at    timestamptz not null default now(),
  -- Kept, so that the same link does not let them back in.
  removed_at   timestamptz,
  primary key (space_uid, account_id)
);
create index space_members_account on public.space_members (account_id);

create table public.space_invites (
  id           uuid primary key default gen_random_uuid(),
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  space_uid    uuid not null,
  code         text not null unique,
  sees         text not null default 'all' check (sees in ('all', 'own')),
  created_at   timestamptz not null default now(),
  expires_at   timestamptz not null default now() + interval '30 days',
  revoked_at   timestamptz,
  joined       integer not null default 0
);
create index space_invites_space on public.space_invites (space_uid);

-- What each person sent lately, only to count it: older than a day, it goes.
create table public.client_acts (
  account_id uuid not null references public.accounts (id) on delete cascade,
  kind       text not null check (kind in ('ticket', 'comment')),
  at         timestamptz not null default clock_timestamp()
);
create index client_acts_recent on public.client_acts (account_id, kind, at);

-- No policy and no grant: they are reached only through the functions.
alter table public.space_members enable row level security;
alter table public.space_invites enable row level security;
alter table public.client_acts enable row level security;
revoke all on public.space_members, public.space_invites, public.client_acts from anon, authenticated;

-- ── For the one who has the project ──────────────────────────────────────────

-- The board of a project, if it is the caller's; an error otherwise.
create or replace function public.k0_own_space(space uuid) returns uuid
language plpgsql stable security definer set search_path = public as $$
declare
  ws uuid;
begin
  select r.workspace_id into ws from records r
   where r.kind = 'space' and r.uid = space and not r.deleted and k0_is_member(r.workspace_id);
  if ws is null then
    raise sqlstate 'PT404' using message = 'There is no such project.';
  end if;
  return ws;
end $$;

-- The people and the links of every project of a board.
create or replace function public.k0_people(ws uuid) returns jsonb
language plpgsql stable security definer set search_path = public as $$
begin
  if not k0_is_member(ws) then
    raise exception 'not a member of this workspace' using errcode = '42501';
  end if;
  return jsonb_build_object(
    'people', coalesce((
      select jsonb_agg(jsonb_build_object('space', m.space_uid, 'account', m.account_id, 'name', a.name, 'email', a.email,
               'sees', m.sees, 'joined_at', m.joined_at, 'removed_at', m.removed_at)
             order by m.removed_at is not null, m.joined_at)
        from space_members m join accounts a on a.id = m.account_id where m.workspace_id = ws), '[]'::jsonb),
    'invites', coalesce((
      select jsonb_agg(jsonb_build_object('space', i.space_uid, 'id', i.id, 'code', i.code, 'sees', i.sees,
               'created_at', i.created_at, 'expires_at', i.expires_at, 'joined', i.joined)
             order by i.created_at desc)
        from space_invites i
       where i.workspace_id = ws and i.revoked_at is null and i.expires_at > now()), '[]'::jsonb));
end $$;

create or replace function public.k0_set_person(space uuid, account uuid, sees text default null, removed boolean default null)
returns void language plpgsql security definer set search_path = public as $$
declare
  ws uuid := k0_own_space(space);
begin
  if k0_set_person.sees not in ('all', 'own') then
    raise sqlstate 'PT400' using message = 'A person sees "all" or "own".';
  end if;
  update space_members m set
    sees = coalesce(k0_set_person.sees, m.sees),
    removed_at = case when removed is null then m.removed_at when removed then coalesce(m.removed_at, now()) end
   where m.workspace_id = ws and m.space_uid = space and m.account_id = account;
  if not found then
    raise sqlstate 'PT404' using message = 'This person is not in the project.';
  end if;
end $$;

create or replace function public.k0_new_invite(space uuid, sees text default 'all') returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  ws uuid := k0_own_space(space);
  i space_invites;
begin
  if k0_new_invite.sees is null or k0_new_invite.sees not in ('all', 'own') then
    raise sqlstate 'PT400' using message = 'A person sees "all" or "own".';
  end if;
  insert into space_invites (workspace_id, space_uid, code, sees)
  values (ws, space, left(replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', ''), 40), k0_new_invite.sees)
  returning * into i;
  return jsonb_build_object('id', i.id, 'code', i.code, 'sees', i.sees, 'expires_at', i.expires_at);
end $$;

create or replace function public.k0_revoke_invite(invite uuid) returns void
language plpgsql security definer set search_path = public as $$
begin
  update space_invites i set revoked_at = coalesce(i.revoked_at, now())
   where i.id = invite and k0_is_member(i.workspace_id);
  if not found then
    raise sqlstate 'PT404' using message = 'There is no such link.';
  end if;
end $$;

-- Which accounts are somebody's clients, for the admin page: they are not waiting to be let in.
create or replace function public.k0_clients() returns jsonb
language plpgsql stable security definer set search_path = public as $$
begin
  if not k0_is_admin() then
    raise exception 'admins only' using errcode = '42501';
  end if;
  return coalesce((
    select jsonb_object_agg(x.account_id, x.names) from (
      select m.account_id, jsonb_agg(r.data->>'name' order by m.joined_at) as names
        from space_members m
        join records r on r.workspace_id = m.workspace_id and r.kind = 'space' and r.uid = m.space_uid
       where m.removed_at is null and not r.deleted
       group by m.account_id) x), '{}'::jsonb);
end $$;

-- ── Coming in ────────────────────────────────────────────────────────────────

-- What a link opens, before anybody signs in: the name of the project and nothing else.
create or replace function public.k0_invite(code text) returns jsonb
language plpgsql stable security definer set search_path = public as $$
declare
  i space_invites;
  project text;
begin
  select v.* into i from space_invites v where v.code = btrim(coalesce(k0_invite.code, ''));
  if i.id is null then
    raise sqlstate 'PT404' using message = 'This invitation does not exist. Check that you have the whole link.';
  end if;
  select r.data->>'name' into project from records r
   where r.workspace_id = i.workspace_id and r.kind = 'space' and r.uid = i.space_uid and not r.deleted;
  if project is null then
    raise sqlstate 'PT410' using message = 'This project is closed.';
  end if;
  return jsonb_build_object('name', project, 'trouble', case
    when i.revoked_at is not null then 'This invitation was turned off. Ask whoever sent it for a new one.'
    when i.expires_at <= now() then 'This invitation has expired. Ask whoever sent it for a new one.' end);
end $$;

create or replace function public.k0_join(code text) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  me accounts;
  i space_invites;
  m space_members;
  about jsonb;
  project text;
begin
  select * into me from accounts where id = auth.uid();
  if me.id is null then
    raise sqlstate 'PT401' using message = 'Sign in first.';
  end if;
  about := k0_invite(k0_join.code);
  project := about->>'name';
  select v.* into i from space_invites v where v.code = btrim(k0_join.code);
  if k0_is_member(i.workspace_id) then
    return jsonb_build_object('space', i.space_uid, 'name', project, 'own', true);
  end if;
  select * into m from space_members x where x.space_uid = i.space_uid and x.account_id = me.id;
  if m.removed_at is not null then
    raise sqlstate 'PT403' using message = 'You no longer have access to this project. Ask whoever sent you the link.';
  end if;
  if m.account_id is null then
    if about->>'trouble' is not null then
      raise sqlstate 'PT410' using message = about->>'trouble';
    end if;
    insert into space_members (workspace_id, space_uid, account_id, sees)
    values (i.workspace_id, i.space_uid, me.id, i.sees) on conflict do nothing;
    if found then
      update space_invites v set joined = v.joined + 1 where v.id = i.id;
      perform k0_notify(jsonb_build_object('kind', 'joined', 'email', me.email, 'name', me.name, 'project', project,
        'owner', (select a.email from workspaces w join accounts a on a.id = w.owner_id where w.id = i.workspace_id)));
    end if;
  end if;
  return jsonb_build_object('space', i.space_uid, 'name', project, 'own', false);
end $$;

-- ── Waiting to be let in ─────────────────────────────────────────────────────
-- Said the first time somebody who is in no project opens k0, and no longer when the account is
-- made: at that moment nobody knows yet whether they came with an invite.
alter table public.accounts add column opened_at timestamptz;
update public.accounts set opened_at = created_at;

drop trigger k0_on_account on public.accounts;
drop function public.k0_on_account();

create or replace function public.k0_me() returns jsonb
language plpgsql volatile security definer set search_path = public as $$
declare
  a accounts;
begin
  update accounts x set opened_at = now() where x.id = auth.uid() and x.opened_at is null returning * into a;
  if a.id is not null and not a.approved and not exists (select 1 from space_members m where m.account_id = a.id) then
    perform k0_notify(jsonb_build_object('kind', 'account', 'email', a.email, 'name', a.name, 'provider', a.provider));
  end if;
  return (
    select jsonb_build_object(
      'id', x.id, 'email', x.email, 'name', x.name, 'avatar_url', x.avatar_url,
      'approved', x.approved, 'is_admin', x.is_admin,
      'workspace', (select w.id from workspaces w where w.owner_id = x.id and w.kind = 'personal' limit 1),
      'projects', k0_client_spaces())
    from accounts x where x.id = auth.uid());
end $$;

-- ── The one check ────────────────────────────────────────────────────────────

-- What the caller is in a project that is still there: nothing, for anybody else.
create or replace function public.k0_client_member(space uuid) returns public.space_members
language sql stable security definer set search_path = public as $$
  select m from space_members m
    join records r on r.workspace_id = m.workspace_id and r.kind = 'space' and r.uid = m.space_uid and not r.deleted
   where m.space_uid = space and m.account_id = auth.uid() and m.removed_at is null
$$;

-- The ticket, when the caller may see it. Every door and every file goes through here.
create or replace function public.k0_client_sees(ws uuid, ticket uuid) returns public.records
language sql stable security definer set search_path = public as $$
  select t from records t
    cross join lateral k0_client_member((t.data->>'space_uid')::uuid) m
   where t.workspace_id = ws and t.kind = 'ticket' and t.uid = ticket and not t.deleted
     and m.workspace_id = ws
     and (m.sees = 'all' or t.data->>'requester_id' = auth.uid()::text)
$$;

create or replace function public.k0_client_in(space uuid) returns public.space_members
language plpgsql stable security definer set search_path = public as $$
declare
  m space_members := k0_client_member(space);
begin
  if m.account_id is null then
    raise sqlstate 'PT403' using message = 'You are not in this project.';
  end if;
  return m;
end $$;

create or replace function public.k0_client_ticket_row(space uuid, ticket uuid) returns public.records
language plpgsql stable security definer set search_path = public as $$
declare
  m space_members := k0_client_in(space);
  t records := k0_client_sees(m.workspace_id, ticket);
begin
  if t.uid is null or t.data->>'space_uid' is distinct from space::text then
    raise sqlstate 'PT404' using message = 'There is no such request.';
  end if;
  return t;
end $$;

-- ── What a client reads ──────────────────────────────────────────────────────
-- Field by field, on purpose: a field added to a ticket stays hidden until it is named here.

-- A name as the others read it: never an email address.
create or replace function public.k0_shown_name(raw text) returns text
language sql immutable as $$
  select btrim(split_part(coalesce(raw, ''), '@', 1))
$$;

create or replace function public.k0_client_spaces() returns jsonb
language sql stable security definer set search_path = public as $$
  select coalesce(jsonb_agg(jsonb_build_object(
      'space', m.space_uid, 'name', r.data->>'name', 'sees', m.sees,
      'modules', (select coalesce(jsonb_agg(x.value->>'name' order by x.ordinality), '[]'::jsonb)
                    from jsonb_array_elements(coalesce(r.data->'modules', '[]'::jsonb)) with ordinality x))
    order by lower(r.data->>'name')), '[]'::jsonb)
    from space_members m
    join records r on r.workspace_id = m.workspace_id and r.kind = 'space' and r.uid = m.space_uid and not r.deleted
   where m.account_id = auth.uid() and m.removed_at is null
$$;

-- Where a ticket stands, counting what its client did that no computer has read yet. The rules are
-- those of settle_tickets in core/src/tickets.rs.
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

-- The rows of one kind that belong to a ticket, oldest first.
create or replace function public.k0_ticket_parts(t public.records, part text) returns setof public.records
language sql stable security definer set search_path = public as $$
  select r.* from records r
   where r.workspace_id = t.workspace_id and r.kind = part and not r.deleted
     and r.kind in ('ticket_comment', 'ticket_link', 'ticket_attachment', 'ticket_event')
     and r.data->>'ticket_id_uid' = t.uid::text
   order by (r.data->>'at')::bigint, r.seq
$$;

create or replace function public.k0_client_comment_view(c public.records) returns jsonb
language sql immutable set search_path = public as $$
  select jsonb_build_object('voice', c.data->>'voice', 'author', k0_shown_name(c.data->>'author'),
    'text', c.data->>'text', 'at', (c.data->>'at')::bigint)
$$;

-- A request as the list shows it.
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

-- The same with everything on it.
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

create or replace function public.k0_client_tickets(space uuid) returns jsonb
language plpgsql stable security definer set search_path = public as $$
declare
  m space_members := k0_client_in(space);
begin
  return coalesce((
    select jsonb_agg(k0_client_head(t) order by (t.data->>'requested_at')::bigint desc, t.seq desc)
      from records t
     where t.workspace_id = m.workspace_id and t.kind = 'ticket' and not t.deleted
       and t.data->>'space_uid' = space::text
       and (m.sees = 'all' or t.data->>'requester_id' = auth.uid()::text)), '[]'::jsonb);
end $$;

create or replace function public.k0_client_ticket(space uuid, ticket uuid) returns jsonb
language sql stable security definer set search_path = public as $$
  select k0_client_view(k0_client_ticket_row(space, ticket))
$$;

-- ── What a client does ───────────────────────────────────────────────────────

-- Counts one more thing sent, or says that it is one too many. Called with the board locked.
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
      else format('Too many comments: at most %s an hour. Try again later.', an_hour) end;
  end if;
  insert into client_acts (account_id, kind) values (auth.uid(), what);
end $$;

-- One row from a client. `changed_at` is 0, so that whatever a computer answers is later than it,
-- even one whose clock is slow.
create or replace function public.k0_client_row(ws uuid, row_kind text, row_uid uuid, row_data jsonb) returns void
language sql security definer set search_path = public as $$
  insert into records (workspace_id, kind, uid, data, changed_at, machine) values (ws, row_kind, row_uid, row_data, 0, 'portal')
$$;

create or replace function public.k0_client_name() returns text
language sql stable security definer set search_path = public as $$
  select coalesce(nullif(left(k0_shown_name(coalesce(nullif(btrim(a.name), ''), a.email)), 200), ''), 'Client')
    from accounts a where a.id = auth.uid()
$$;

create or replace function public.k0_ms() returns bigint
language sql volatile as $$ select floor(extract(epoch from clock_timestamp()) * 1000)::bigint $$;

-- Asks for something. `request` is an id the page makes up: sent twice, it is one request.
create or replace function public.k0_client_ask(
  space uuid, request uuid, original text, blocking boolean default false, blocking_scope text default null, module text default null
) returns jsonb
language plpgsql security definer set search_path = public as $$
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
end $$;

create or replace function public.k0_client_say(t public.records, comment uuid, said text) returns void
language plpgsql security definer set search_path = public as $$
begin
  if length(said) > 10000 then
    raise sqlstate 'PT400' using message = 'This is too long: at most 10,000 characters.';
  end if;
  perform k0_client_count('comment', 60, 1440);
  perform k0_client_row(t.workspace_id, 'ticket_comment', comment, jsonb_build_object(
    'ticket_id_uid', t.uid, 'voice', 'client', 'author', k0_client_name(), 'text', said, 'at', k0_ms()));
end $$;

-- `comment` is an id the page makes up, like `request` above.
create or replace function public.k0_client_comment(space uuid, ticket uuid, comment uuid, said text) returns jsonb
language plpgsql security definer set search_path = public as $$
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
    perform k0_client_row(t.workspace_id, 'ticket_event', gen_random_uuid(), jsonb_build_object(
      'ticket_id_uid', t.uid, 'kind', 'validated', 'status', '', 'by', 'client', 'at', k0_ms()));
  elsif at_now <> 'Validated' then
    raise sqlstate 'PT409' using message = 'Only a request that is Online or Answered can be validated.';
  end if;
  return k0_client_ticket(space, ticket);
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
  perform k0_client_row(t.workspace_id, 'ticket_event', gen_random_uuid(), jsonb_build_object(
    'ticket_id_uid', t.uid, 'kind', 'reopened', 'status', '', 'by', 'client', 'at', k0_ms()));
  return k0_client_ticket(space, ticket);
end $$;

-- ── Files ────────────────────────────────────────────────────────────────────
-- A private bucket. A file is at <board>/<ticket>/<an id the page makes up>; it goes up first, and
-- k0_client_attach then puts it on the ticket, reading its size and type from the bucket. So a
-- computer never hears of a file that is not there. No SVG and no HTML: they can carry a script.
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('ticket-attachments', 'ticket-attachments', false, 10485760,
  array['image/png', 'image/jpeg', 'image/webp', 'image/gif', 'image/heic', 'application/pdf']);

-- The board and the ticket a path names, or nothing when it is not such a path.
create or replace function public.k0_file_ticket(path text) returns public.records
language plpgsql stable security definer set search_path = public as $$
begin
  if path !~ '^[0-9a-f-]{36}/[0-9a-f-]{36}/[0-9a-f-]{36}$' then
    return null;
  end if;
  return k0_client_sees(split_part(path, '/', 1)::uuid, split_part(path, '/', 2)::uuid);
exception when invalid_text_representation then
  return null;
end $$;

create or replace function public.k0_may_read_file(path text) returns boolean
language plpgsql stable security definer set search_path = public as $$
begin
  return (k0_file_ticket(path)).uid is not null
    or (path ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/' and k0_is_member(split_part(path, '/', 1)::uuid));
end $$;

-- At most 20 files on a ticket and 100 a day from one person.
create or replace function public.k0_may_send_file(path text) returns boolean
language sql stable security definer set search_path = public as $$
  select (k0_file_ticket(path)).uid is not null
    and (select count(*) from storage.objects o where o.bucket_id = 'ticket-attachments'
           and o.name like split_part(path, '/', 1) || '/' || split_part(path, '/', 2) || '/%') < 20
    and (select count(*) from storage.objects o where o.bucket_id = 'ticket-attachments'
           and o.owner_id = auth.uid()::text and o.created_at > now() - interval '1 day') < 100
$$;

create policy "k0: who sees a ticket reads its files" on storage.objects for select to authenticated
  using (bucket_id = 'ticket-attachments' and public.k0_may_read_file(name));
create policy "k0: who sees a ticket sends files" on storage.objects for insert to authenticated
  with check (bucket_id = 'ticket-attachments' and public.k0_may_send_file(name));

-- Where a file of a request goes.
create or replace function public.k0_client_upload_path(space uuid, ticket uuid, file uuid) returns text
language plpgsql stable security definer set search_path = public as $$
declare
  t records := k0_client_ticket_row(space, ticket);
begin
  return t.workspace_id || '/' || ticket || '/' || file;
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
      'ticket_id_uid', ticket, 'name', left(coalesce(nullif(btrim(k0_client_attach.name), ''), 'file'), 200),
      'mime', kept->>'mimetype', 'size', (kept->>'size')::bigint, 'storage_path', path, 'at', k0_ms()));
  end if;
  return k0_client_ticket(space, ticket);
end $$;

-- ── Who may call what ────────────────────────────────────────────────────────
do $$
declare
  f regprocedure;
  open_to_people text[] := array[
    'k0_people', 'k0_set_person', 'k0_new_invite', 'k0_revoke_invite', 'k0_clients', 'k0_invite', 'k0_join', 'k0_me',
    'k0_client_spaces', 'k0_client_tickets', 'k0_client_ticket', 'k0_client_ask', 'k0_client_comment',
    'k0_client_validate', 'k0_client_reopen', 'k0_client_upload_path', 'k0_client_attach', 'k0_may_read_file', 'k0_may_send_file',
    -- Used by the triggers of `records`, which run as whoever writes.
    'k0_lock_board'];
begin
  for f in
    select p.oid::regprocedure from pg_proc p
     where p.pronamespace = 'public'::regnamespace
       and (p.proname = any (open_to_people) or p.proname like 'k0\_client\_%'
            or p.proname in ('k0_own_space', 'k0_shown_name', 'k0_ticket_parts', 'k0_ms', 'k0_file_ticket'))
  loop
    execute format('revoke execute on function %s from public, anon, authenticated', f);
    if (select proname from pg_proc where oid = f) = any (open_to_people) then
      execute format('grant execute on function %s to authenticated', f);
    end if;
  end loop;
end $$;
-- Read by somebody who has not signed in yet.
grant execute on function public.k0_invite(text) to anon;
