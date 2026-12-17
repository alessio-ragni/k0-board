-- Stories from outside: a program somewhere else puts a story on the board, k0 running or not.
--
-- The story waits here until a computer that has its repository takes it and writes it on the
-- board. It is not written straight into `records`: a computer without that repository would lose
-- it, and nobody could say when it is really on the board.
--
-- A caller holds an API key, sent in the `x-k0-key` header, and can do three things with it: leave
-- a story, ask what became of one, and ask which repositories there are. Keys carry a scope, so
-- that other doors can be opened later with other keys. See docs/cloud-api.md.

-- ── Keys ─────────────────────────────────────────────────────────────────────
-- Only the SHA-256 of a key is kept: the key itself is shown once, when it is made.
create table public.api_keys (
  id           uuid primary key default gen_random_uuid(),
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  created_by   uuid not null references public.accounts (id) on delete cascade,
  name         text not null check (length(name) between 1 and 80),
  scope        text not null default 'stories:deposit' check (scope in ('stories:deposit')),
  -- The first characters, to tell one key from another on the page.
  hint         text not null,
  key_hash     text not null unique,
  created_at   timestamptz not null default now(),
  last_used_at timestamptz,
  revoked_at   timestamptz,
  -- How many deposits were asked for in the current minute and day.
  minute_at    timestamptz not null default now(),
  minute_count integer not null default 0,
  day_at       timestamptz not null default now(),
  day_count    integer not null default 0
);

create index api_keys_workspace on public.api_keys (workspace_id, created_at);

-- ── Deposits ─────────────────────────────────────────────────────────────────
create table public.story_deposits (
  -- Becomes the story's uid, which is how a computer recognises one it has already written.
  id           uuid primary key default gen_random_uuid(),
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  api_key_id   uuid not null references public.api_keys (id) on delete cascade,
  external_id  text not null,
  project_uid  uuid not null,
  project_name text not null,
  key_num      integer not null,
  title        text not null default '',
  body         text not null default '',
  prompt       text not null default '',
  lang         text not null default '',
  status       text not null default 'waiting' check (status in ('waiting', 'created')),
  deposited_at timestamptz not null default now(),
  taken_by     text,
  taken_at     timestamptz,
  created_at   timestamptz,
  unique (workspace_id, external_id)
);

create index story_deposits_waiting on public.story_deposits (workspace_id, deposited_at) where status = 'waiting';

-- ── Who may touch them ───────────────────────────────────────────────────────
-- Members see their keys, never the hash. Deposits are reached only through the functions below.
alter table public.api_keys enable row level security;
alter table public.story_deposits enable row level security;

create policy "members see keys" on public.api_keys for select using (public.k0_is_member(workspace_id));

revoke all on public.api_keys, public.story_deposits from anon, authenticated;
grant select (id, workspace_id, name, scope, hint, created_at, last_used_at, revoked_at)
  on public.api_keys to authenticated;

-- ── Making and revoking a key ────────────────────────────────────────────────
create or replace function public.k0_new_api_key(ws uuid, key_name text) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  secret text := 'k0_' || replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '');
  made uuid;
begin
  if not k0_is_member(ws) then
    raise exception 'not a member of this workspace' using errcode = '42501';
  end if;
  if length(btrim(coalesce(key_name, ''))) not between 1 and 80 then
    raise exception 'A key needs a name of at most 80 characters.' using errcode = '22023';
  end if;
  insert into api_keys (workspace_id, created_by, name, hint, key_hash)
  values (ws, auth.uid(), btrim(key_name), left(secret, 9), encode(sha256(convert_to(secret, 'UTF8')), 'hex'))
  returning id into made;
  return jsonb_build_object('id', made, 'key', secret);
end $$;

create or replace function public.k0_revoke_api_key(key_id uuid) returns void
language plpgsql security definer set search_path = public as $$
begin
  update api_keys set revoked_at = coalesce(revoked_at, now())
   where id = key_id and k0_is_member(workspace_id);
  if not found then
    raise exception 'no such key' using errcode = '42501';
  end if;
end $$;

-- ── What a caller with a key may ask ─────────────────────────────────────────

-- The key this request came with, its row locked so that two requests count one after the other.
-- PostgREST turns a `PTnnn` error into that HTTP status.
create or replace function public.k0_calling_key(wanted text) returns public.api_keys
language plpgsql security definer set search_path = public as $$
declare
  secret text := coalesce(nullif(current_setting('request.headers', true), '')::jsonb ->> 'x-k0-key', '');
  k api_keys;
begin
  update api_keys a set last_used_at = now()
   where a.key_hash = encode(sha256(convert_to(secret, 'UTF8')), 'hex')
     and a.revoked_at is null
     and a.scope = wanted
     and exists (
       select 1 from memberships m join accounts c on c.id = m.account_id
        where m.workspace_id = a.workspace_id and m.account_id = a.created_by and c.approved)
  returning a.* into k;
  if k.id is null then
    raise sqlstate 'PT401' using message = 'This key is not valid, or it was revoked.';
  end if;
  return k;
end $$;

-- A title the way k0 keeps it: words joined by dashes, accents folded (core/src/names.rs).
create or replace function public.k0_dashed(raw text) returns text
language sql immutable set search_path = public as $$
  select btrim(regexp_replace(
    regexp_replace(
      translate(normalize(coalesce(raw, ''), NFC),
        'ÀÁÂÃÄÅÇÈÉÊËÌÍÎÏÑÒÓÔÕÖÙÚÛÜÝàáâãäåçèéêëìíîïñòóôõöùúûüýÿ',
        'AAAAAACEEEEIIIINOOOOOUUUUYaaaaaaceeeeiiiinooooouuuuyy'),
      '[̀-ͯ]', '', 'g'),
    '[^a-zA-Z0-9]+', '-', 'g'), '-')
$$;

create or replace function public.k0_deposit_view(d public.story_deposits) returns jsonb
language sql immutable set search_path = public as $$
  select jsonb_build_object('status', d.status, 'key', 'K' || d.key_num,
    'external_id', d.external_id, 'repository', d.project_name)
$$;

-- Leaves a story. The answer is `waiting` with its K number, or `refused` with the reason; a
-- refusal is not kept, so the same external id can be sent again once it is put right.
create or replace function public.k0_deposit_story(
  external_id text default null, repository text default null, title text default null,
  body text default null, prompt text default null, lang text default null
) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_calling_key('stories:deposit');
  ext text := btrim(coalesce(k0_deposit_story.external_id, ''));
  repo text := lower(btrim(coalesce(k0_deposit_story.repository, '')));
  dashed text := k0_dashed(k0_deposit_story.title);
  d story_deposits;
  found_uid uuid;
  found_name text;
  how_many integer;
  why text;
  n integer;
begin
  k.minute_count := case when k.minute_at > now() - interval '1 minute' then k.minute_count + 1 else 1 end;
  k.day_count := case when k.day_at > now() - interval '1 day' then k.day_count + 1 else 1 end;
  if k.minute_count > 30 or k.day_count > 500 then
    raise sqlstate 'PT429' using message = 'Too many stories: at most 30 a minute and 500 a day for one key.';
  end if;
  update api_keys a set
    minute_at = case when k.minute_count = 1 then now() else a.minute_at end, minute_count = k.minute_count,
    day_at = case when k.day_count = 1 then now() else a.day_at end, day_count = k.day_count
   where a.id = k.id;

  select s.* into d from story_deposits s where s.workspace_id = k.workspace_id and s.external_id = ext;
  if d.id is not null then
    return k0_deposit_view(d);
  end if;

  why := case
    when ext = '' or length(ext) > 200 then 'external_id is required, at most 200 characters.'
    when repo = '' then 'repository is required.'
    when btrim(coalesce(k0_deposit_story.body, '')) = '' and btrim(coalesce(k0_deposit_story.prompt, '')) = ''
      then 'A story needs a body or a prompt.'
    when length(k0_deposit_story.body) > 50000 then 'body is too long: at most 50000 characters.'
    when length(k0_deposit_story.prompt) > 50000 then 'prompt is too long: at most 50000 characters.'
    when length(k0_deposit_story.lang) > 10 then 'lang is a language code, such as "en".'
    when array_length(string_to_array(dashed, '-'), 1) > 4 or length(dashed) > 60
      then 'A title has at most 4 words and 60 characters. Leave it out and k0 writes one.'
  end;
  if why is not null then
    return jsonb_build_object('status', 'refused', 'reason', why);
  end if;

  -- By git address first, which is never ambiguous, then by name.
  select r.uid, r.data->>'name', 1 into found_uid, found_name, how_many from records r
   where r.workspace_id = k.workspace_id and r.kind = 'project' and not r.deleted
     and lower(r.data->>'remote') = repo
   limit 1;
  if found_uid is null then
    select (array_agg(r.uid))[1], (array_agg(r.data->>'name'))[1], count(*) into found_uid, found_name, how_many
      from records r
     where r.workspace_id = k.workspace_id and r.kind = 'project' and not r.deleted
       and lower(r.data->>'name') = repo;
  end if;
  if how_many = 0 then
    return jsonb_build_object('status', 'refused', 'reason',
      'No repository is called "' || left(btrim(k0_deposit_story.repository), 200) || '".');
  elsif how_many > 1 then
    return jsonb_build_object('status', 'refused', 'reason',
      'More than one repository is called "' || found_name || '": send its git address instead.');
  end if;

  update workspaces w set next_key = w.next_key + 1 where w.id = k.workspace_id returning w.next_key - 1 into n;
  insert into story_deposits as s
    (workspace_id, api_key_id, external_id, project_uid, project_name, key_num, title, body, prompt, lang)
  values (k.workspace_id, k.id, ext, found_uid, found_name, n, case when dashed = '' then '' else k0_deposit_story.title end,
    coalesce(k0_deposit_story.body, ''), coalesce(k0_deposit_story.prompt, ''), coalesce(k0_deposit_story.lang, ''))
  on conflict on constraint story_deposits_workspace_id_external_id_key do nothing
  returning s.* into d;
  -- The same request through another key at the same instant got there first.
  if d.id is null then
    select s.* into d from story_deposits s where s.workspace_id = k.workspace_id and s.external_id = ext;
  end if;
  return k0_deposit_view(d);
end $$;

create or replace function public.k0_deposit_status(external_id text) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_calling_key('stories:deposit');
  d story_deposits;
begin
  select s.* into d from story_deposits s
   where s.workspace_id = k.workspace_id and s.external_id = btrim(k0_deposit_status.external_id);
  if d.id is null then
    return jsonb_build_object('status', 'unknown', 'external_id', k0_deposit_status.external_id);
  end if;
  return k0_deposit_view(d);
end $$;

create or replace function public.k0_deposit_repositories() returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_calling_key('stories:deposit');
begin
  return coalesce((
    select jsonb_agg(jsonb_build_object('name', r.data->>'name', 'remote', coalesce(r.data->>'remote', ''))
             order by lower(r.data->>'name'), r.data->>'remote')
      from records r
     where r.workspace_id = k.workspace_id and r.kind = 'project' and not r.deleted), '[]'::jsonb);
end $$;

-- ── What a computer asks ─────────────────────────────────────────────────────

-- The waiting stories for the repositories this computer has, oldest first. They are its own for
-- five minutes; after that, if it never said they were written, another computer may take them.
create or replace function public.k0_take_deposits(ws uuid, machine text, projects uuid[]) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  list jsonb;
begin
  if not k0_is_member(ws) then
    raise exception 'not a member of this workspace' using errcode = '42501';
  end if;
  with mine as (
    select s.id from story_deposits s
     where s.workspace_id = ws and s.status = 'waiting' and s.project_uid = any (projects)
       and (s.taken_by is null or s.taken_by = machine or s.taken_at < now() - interval '5 minutes')
     order by s.deposited_at, s.id
     limit 50
     for update skip locked
  ), taken as (
    update story_deposits s set taken_by = machine, taken_at = now()
      from mine where s.id = mine.id
    returning s.*
  )
  select jsonb_agg(jsonb_build_object(
      'id', t.id, 'key_num', t.key_num, 'project_uid', t.project_uid, 'title', t.title, 'body', t.body,
      'prompt', t.prompt, 'lang', t.lang, 'from', a.name,
      'deposited_at', floor(extract(epoch from t.deposited_at) * 1000)::bigint)
    order by t.deposited_at, t.id)
    into list
    from taken t join api_keys a on a.id = t.api_key_id;
  return coalesce(list, '[]'::jsonb);
end $$;

-- It is on the board. The texts are dropped: from here on the story itself holds them.
create or replace function public.k0_deposit_done(ws uuid, deposit uuid) returns void
language plpgsql security definer set search_path = public as $$
begin
  if not k0_is_member(ws) then
    raise exception 'not a member of this workspace' using errcode = '42501';
  end if;
  update story_deposits s set status = 'created', created_at = now(), title = '', body = '', prompt = ''
   where s.id = deposit and s.workspace_id = ws and s.status = 'waiting';
end $$;

revoke execute on function
  public.k0_new_api_key(uuid, text), public.k0_revoke_api_key(uuid), public.k0_calling_key(text),
  public.k0_dashed(text), public.k0_deposit_view(public.story_deposits),
  public.k0_deposit_story(text, text, text, text, text, text), public.k0_deposit_status(text),
  public.k0_deposit_repositories(), public.k0_take_deposits(uuid, text, uuid[]), public.k0_deposit_done(uuid, uuid)
  from public, anon, authenticated;
grant execute on function
  public.k0_new_api_key(uuid, text), public.k0_revoke_api_key(uuid),
  public.k0_take_deposits(uuid, text, uuid[]), public.k0_deposit_done(uuid, uuid)
  to authenticated;
-- The caller is nobody signed in: the key in the header is what opens these three.
grant execute on function
  public.k0_deposit_story(text, text, text, text, text, text), public.k0_deposit_status(text),
  public.k0_deposit_repositories()
  to anon, authenticated;
