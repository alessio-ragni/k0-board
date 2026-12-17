-- A client's requests for programs: a key reads them, opens them, comments, corrects and closes
-- them, and webhooks tell an address when something changes. docs/tickets-api.md is the manual.
--
-- A key is made by whoever has the project and belongs to that project alone. Like everybody else
-- outside, a program only ever ADDS rows: the computer that has the board is the one that changes a
-- ticket (core/src/tickets.rs), and k0_ticket_now counts in what it has not read yet.
--
-- There is no door that deletes a request, none that reopens one, and none that picks a status.

-- ── Keys ─────────────────────────────────────────────────────────────────────
alter table public.api_keys drop constraint api_keys_scope_check;
alter table public.api_keys
  add column space_uid uuid,
  -- Reads are counted beside the writes, which keep minute_at and minute_count.
  add column reads_at timestamptz not null default now(),
  add column reads_count integer not null default 0,
  add constraint api_keys_scope_check check (scope in ('stories:deposit', 'tickets')),
  add constraint api_keys_space_check check ((scope = 'tickets') = (space_uid is not null));
grant select (space_uid) on public.api_keys to authenticated;

create or replace function public.k0_new_ticket_key(space uuid, key_name text) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  ws uuid := k0_own_space(space);
  secret text := 'k0_' || replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '');
  made uuid;
begin
  if length(btrim(coalesce(key_name, ''))) not between 1 and 80 then
    raise sqlstate 'PT400' using message = 'A key needs a name of at most 80 characters.';
  end if;
  insert into api_keys (workspace_id, created_by, name, scope, space_uid, hint, key_hash)
  values (ws, auth.uid(), btrim(key_name), 'tickets', space, left(secret, 9), encode(sha256(convert_to(secret, 'UTF8')), 'hex'))
  returning id into made;
  return jsonb_build_object('id', made, 'key', secret);
end $$;

-- What a program opened: the id it gave, so that asking twice is asking once, and the address of who
-- it was for, which has no place on the ticket itself. Both leave when the request is deleted by
-- hand (docs/client-data.md).
create table public.api_tickets (
  ticket          uuid primary key,
  workspace_id    uuid not null references public.workspaces (id) on delete cascade,
  space_uid       uuid not null,
  external_id     text,
  requester_email text not null default '',
  created_at      timestamptz not null default now(),
  unique (space_uid, external_id)
);

-- A file a program said it is about to send: what lets it in, and what is counted.
create table public.api_files (
  file       uuid primary key,
  ticket     uuid not null,
  api_key_id uuid not null references public.api_keys (id) on delete cascade,
  at         timestamptz not null default now()
);
create index api_files_key on public.api_files (api_key_id, at);

-- ── The one check ────────────────────────────────────────────────────────────

-- The key of this request and its project, counted: 60 writes and 300 reads a minute.
create or replace function public.k0_ticket_caller(writes boolean) returns public.api_keys
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_calling_key('tickets');
begin
  if not exists (select 1 from records r where r.workspace_id = k.workspace_id and r.kind = 'space'
                    and r.uid = k.space_uid and not r.deleted) then
    raise sqlstate 'PT410' using message = 'The project of this key is gone.';
  end if;
  if writes then
    k.minute_count := case when k.minute_at > now() - interval '1 minute' then k.minute_count + 1 else 1 end;
    if k.minute_count > 60 then
      raise sqlstate 'PT429' using message = 'Too many changes: at most 60 a minute for one key.';
    end if;
    update api_keys a set minute_count = k.minute_count,
      minute_at = case when k.minute_count = 1 then now() else a.minute_at end where a.id = k.id;
  else
    k.reads_count := case when k.reads_at > now() - interval '1 minute' then k.reads_count + 1 else 1 end;
    if k.reads_count > 300 then
      raise sqlstate 'PT429' using message = 'Too many reads: at most 300 a minute for one key.';
    end if;
    update api_keys a set reads_count = k.reads_count,
      reads_at = case when k.reads_count = 1 then now() else a.reads_at end where a.id = k.id;
  end if;
  return k;
end $$;

-- A request of the key's project, by its id or its number: "T12".
create or replace function public.k0_ticket_named(k public.api_keys, ticket text) returns public.records
language plpgsql stable security definer set search_path = public as $$
declare
  t records;
  named text := btrim(coalesce(ticket, ''));
begin
  if named ~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' then
    select r.* into t from records r where r.workspace_id = k.workspace_id and r.kind = 'ticket' and r.uid = named::uuid
       and not r.deleted and r.data->>'space_uid' = k.space_uid::text;
  elsif named ~* '^t[0-9]{1,9}$' then
    select r.* into t from records r where r.workspace_id = k.workspace_id and r.kind = 'ticket' and not r.deleted
       and r.data->>'space_uid' = k.space_uid::text and r.data->>'key_num' = ltrim(substr(named, 2), '0') limit 1;
  end if;
  if t.uid is null then
    raise sqlstate 'PT404' using message = 'There is no such request in this project.';
  end if;
  return t;
end $$;

-- ── What a program reads ─────────────────────────────────────────────────────
-- What the client's page reads (k0_client_head, field by field), without what is about the person
-- looking, and with who asked: never the story, the repository or anything of the board.
create or replace function public.k0_ticket_seen_by_api(t public.records, seen jsonb) returns jsonb
language sql stable security definer set search_path = public as $$
  select (seen - 'mine' - 'unread') || jsonb_build_object(
    'source', coalesce(t.data->>'source', ''),
    'external_id', (select a.external_id from api_tickets a where a.ticket = t.uid),
    'requester_email', coalesce(
      (select nullif(a.requester_email, '') from api_tickets a where a.ticket = t.uid),
      (select a.email from accounts a where a.id::text = t.data->>'requester_id'), ''))
$$;

create or replace function public.k0_ticket_list(
  status text default null, since bigint default null, after uuid default null, page_size integer default 50
) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_ticket_caller(false);
  many integer := least(greatest(coalesce(page_size, 50), 1), 100);
  from_at bigint;
  list jsonb;
begin
  if k0_ticket_list.status is not null and k0_ticket_list.status not in ('New', 'Needs info', 'In evaluation', 'Accepted',
      'Blocked', 'In progress', 'In release', 'Online', 'Answered', 'Validated', 'Closed') then
    raise sqlstate 'PT400' using message = 'There is no such status.';
  end if;
  if after is not null then
    select (r.data->>'requested_at')::bigint into from_at from records r
     where r.workspace_id = k.workspace_id and r.kind = 'ticket' and r.uid = after and r.data->>'space_uid' = k.space_uid::text;
    if from_at is null then
      raise sqlstate 'PT404' using message = 'There is no such request in this project.';
    end if;
  end if;
  select coalesce(jsonb_agg(x.seen order by x.at desc, x.uid desc), '[]'::jsonb) into list from (
    select k0_ticket_seen_by_api(r, k0_client_head(r)) as seen, (r.data->>'requested_at')::bigint as at, r.uid
      from records r
     where r.workspace_id = k.workspace_id and r.kind = 'ticket' and not r.deleted and r.data->>'space_uid' = k.space_uid::text
       and (since is null or (r.data->>'requested_at')::bigint >= since)
       and (from_at is null or ((r.data->>'requested_at')::bigint, r.uid) < (from_at, after))
       and (k0_ticket_list.status is null or k0_client_status(r) = k0_ticket_list.status)
     order by (r.data->>'requested_at')::bigint desc, r.uid desc
     limit many) x;
  return jsonb_build_object('tickets', list,
    'next', case when jsonb_array_length(list) = many then list->-1->'id' else 'null'::jsonb end);
end $$;

create or replace function public.k0_ticket_get(ticket text) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  t records := k0_ticket_named(k0_ticket_caller(false), ticket);
begin
  return k0_ticket_seen_by_api(t, k0_client_view(t));
end $$;

-- ── What a program does ──────────────────────────────────────────────────────

-- The types of a project: the five of k0 (STORY_TYPES in core/src/db.rs) and its own.
create or replace function public.k0_project_types(ws uuid, space uuid) returns text[]
language sql stable security definer set search_path = public as $$
  select array['Bug', 'Feature', 'Change', 'Question', 'Chore'] || coalesce((
    select array_agg(coalesce(x->>'name', x #>> '{}'))
      from records r, jsonb_array_elements(case when jsonb_typeof(r.data->'types') = 'array' then r.data->'types' else '[]' end) x
     where r.workspace_id = ws and r.kind = 'space' and r.uid = space), '{}')
$$;

-- Why these words cannot be on a ticket, when they cannot. NULL is "not said", empty is "none".
create or replace function public.k0_ticket_words_refused(
  k public.api_keys, title text, type text, module text, blocking boolean, blocking_scope text
) returns void
language plpgsql stable security definer set search_path = public as $$
declare
  types text[] := k0_project_types(k.workspace_id, k.space_uid);
begin
  if length(title) > 200 then
    raise sqlstate 'PT400' using message = 'title is too long: at most 200 characters.';
  elsif type <> '' and type <> all (types) then
    raise sqlstate 'PT400' using message = 'type is one of ' || array_to_string(types, ', ') || '.';
  elsif module <> '' and not exists (
      select 1 from records r, jsonb_array_elements(coalesce(r.data->'modules', '[]'::jsonb)) x
       where r.workspace_id = k.workspace_id and r.kind = 'space' and r.uid = k.space_uid and x->>'name' = module) then
    raise sqlstate 'PT400' using message = 'This project has no such module.';
  elsif blocking and coalesce(blocking_scope, '') not in ('everyone', 'requester') then
    raise sqlstate 'PT400' using message = 'Say who it blocks: blocking_scope is "everyone" or "requester".';
  elsif blocking_scope <> '' and not coalesce(blocking, false) then
    raise sqlstate 'PT400' using message = 'blocking_scope goes with blocking: true.';
  end if;
end $$;

create or replace function public.k0_ticket_create(
  original text default null, title text default null, type text default null, module text default null,
  blocking boolean default false, blocking_scope text default null,
  requester text default null, requester_email text default null, external_id text default null
) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_ticket_caller(true);
  said text := btrim(coalesce(k0_ticket_create.original, ''), E' \t\n\r');
  mail text := lower(btrim(coalesce(k0_ticket_create.requester_email, '')));
  ext text := nullif(btrim(coalesce(k0_ticket_create.external_id, '')), '');
  blocks boolean := coalesce(k0_ticket_create.blocking, false);
  person accounts;
  made uuid := gen_random_uuid();
  t records;
  n integer;
begin
  perform k0_lock_board(k.workspace_id);
  if ext is not null then
    select a.ticket into made from api_tickets a where a.space_uid = k.space_uid and a.external_id = ext;
    if found then
      t := k0_ticket_named(k, made::text);
      return k0_ticket_seen_by_api(t, k0_client_view(t));
    end if;
    made := gen_random_uuid();
  end if;
  if said = '' then
    raise sqlstate 'PT400' using message = 'original is required: what was asked, in the words it was asked in.';
  elsif length(said) > 20000 then
    raise sqlstate 'PT400' using message = 'original is too long: at most 20,000 characters.';
  elsif length(ext) > 200 then
    raise sqlstate 'PT400' using message = 'external_id is too long: at most 200 characters.';
  elsif length(k0_ticket_create.requester) > 200 then
    raise sqlstate 'PT400' using message = 'requester is too long: at most 200 characters.';
  elsif mail <> '' and (mail !~ '^[^@[:space:]]+@[^@[:space:]]+$' or length(mail) > 320) then
    raise sqlstate 'PT400' using message = 'requester_email is not an email address.';
  end if;
  perform k0_ticket_words_refused(k, k0_ticket_create.title, k0_ticket_create.type, k0_ticket_create.module, blocks,
    k0_ticket_create.blocking_scope);

  -- Somebody of the project finds it among their own requests.
  if mail <> '' then
    select a.* into person from accounts a join space_members m on m.account_id = a.id
     where m.space_uid = k.space_uid and m.removed_at is null and lower(a.email) = mail limit 1;
  end if;
  update workspaces w set next_ticket = w.next_ticket + 1 where w.id = k.workspace_id returning w.next_ticket - 1 into n;
  insert into api_tickets (ticket, workspace_id, space_uid, external_id, requester_email)
  values (made, k.workspace_id, k.space_uid, ext, mail);
  perform k0_client_row(k.workspace_id, 'ticket', made, jsonb_build_object(
    'key_num', n, 'space_uid', k.space_uid, 'status', 'New', 'source', 'api',
    'requester', coalesce(nullif(btrim(k0_ticket_create.requester), ''), nullif(k0_shown_name(person.name), ''),
                          nullif(k0_shown_name(mail), ''), k.name),
    'requester_id', coalesce(person.id::text, ''),
    'title', btrim(coalesce(k0_ticket_create.title, '')), 'original', said,
    'type', coalesce(k0_ticket_create.type, ''), 'module', coalesce(k0_ticket_create.module, ''),
    'blocking', blocks::int, 'blocking_scope', case when blocks then k0_ticket_create.blocking_scope else '' end,
    'requested_at', k0_ms(), 'created_at', k0_ms(), 'updated_at', k0_ms()));
  -- The line the computer would write by itself, with who it was on it.
  perform k0_client_row(k.workspace_id, 'ticket_event', k0_derived_uid('ticket-event:' || made || ':New:asked'), jsonb_build_object(
    'ticket_id_uid', made, 'kind', 'status', 'status', 'New', 'by', 'api', 'who', k.name, 'at', k0_ms()));
  t := k0_ticket_named(k, made::text);
  return k0_ticket_seen_by_api(t, k0_client_view(t));
end $$;

-- `comment` is an id the program may make up: sent twice, it is one comment.
create or replace function public.k0_ticket_comment(
  ticket text, "text" text, voice text default 'owner', author text default null, comment uuid default null
) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_ticket_caller(true);
  t records := k0_ticket_named(k, k0_ticket_comment.ticket);
  words text := btrim(coalesce(k0_ticket_comment."text", ''), E' \t\n\r');
  id uuid := coalesce(k0_ticket_comment.comment, gen_random_uuid());
  there records;
begin
  perform k0_lock_board(k.workspace_id);
  select r.* into there from records r where r.workspace_id = k.workspace_id and r.kind = 'ticket_comment' and r.uid = id;
  if there.uid is null then
    if words = '' then
      raise sqlstate 'PT400' using message = 'text is required.';
    elsif length(words) > 10000 then
      raise sqlstate 'PT400' using message = 'text is too long: at most 10,000 characters.';
    elsif coalesce(k0_ticket_comment.voice, 'owner') not in ('client', 'ai', 'owner') then
      raise sqlstate 'PT400' using message = 'voice is "client", "ai" or "owner".';
    elsif length(k0_ticket_comment.author) > 200 then
      raise sqlstate 'PT400' using message = 'author is too long: at most 200 characters.';
    end if;
    perform k0_client_row(k.workspace_id, 'ticket_comment', id, jsonb_build_object(
      'ticket_id_uid', t.uid, 'voice', coalesce(k0_ticket_comment.voice, 'owner'), 'text', words, 'at', k0_ms(),
      'author', coalesce(nullif(btrim(k0_ticket_comment.author), ''),
                         case when k0_ticket_comment.voice = 'client' then t.data->>'requester' end, k.name)));
  elsif there.data->>'ticket_id_uid' is distinct from t.uid::text then
    raise sqlstate 'PT409' using message = 'This id belongs to another comment.';
  end if;
  return k0_ticket_seen_by_api(t, k0_client_view(t));
end $$;

-- Changes what is said and leaves the rest. `status` and `original` are here to be refused in words.
create or replace function public.k0_ticket_update(
  ticket text, title text default null, type text default null, module text default null, blocking boolean default null,
  blocking_scope text default null, links jsonb default null, status text default null, original text default null
) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_ticket_caller(true);
  t records := k0_ticket_named(k, k0_ticket_update.ticket);
  was jsonb;
  said jsonb := '{}';
  blocks boolean;
  whom text;
begin
  if k0_ticket_update.status is not null then
    raise sqlstate 'PT400' using message = 'The status of a request is not chosen here: k0_ticket_validate says it is validated, k0_ticket_close that it is closed.';
  elsif k0_ticket_update.original is not null then
    raise sqlstate 'PT400' using message = 'What was asked is never changed: add a comment instead.';
  elsif btrim(k0_ticket_update.title) = '' then
    raise sqlstate 'PT400' using message = 'A request keeps a title: it cannot be empty.';
  end if;
  perform k0_lock_board(k.workspace_id);
  t := k0_ticket_named(k, k0_ticket_update.ticket);
  was := k0_client_head(t);
  blocks := coalesce(k0_ticket_update.blocking, (was->>'blocking')::boolean);
  whom := case when blocks or k0_ticket_update.blocking_scope <> '' then coalesce(k0_ticket_update.blocking_scope, was->>'blocking_scope') else '' end;
  perform k0_ticket_words_refused(k, k0_ticket_update.title, k0_ticket_update.type, k0_ticket_update.module,
    -- One that blocks already, from before anybody was asked whom, may still get a new title.
    case when k0_ticket_update.blocking is null and k0_ticket_update.blocking_scope is null then null else blocks end,
    case when k0_ticket_update.blocking is null and k0_ticket_update.blocking_scope is null then null else whom end);
  if k0_ticket_update.links is not null then
    if jsonb_typeof(k0_ticket_update.links) <> 'array' or jsonb_array_length(k0_ticket_update.links) > 50
       or exists (select 1 from jsonb_array_elements(k0_ticket_update.links) l
                   where jsonb_typeof(l) <> 'string' or length(l #>> '{}') > 2000
                      or (l #>> '{}') !~* '^https?://[^/?#[:space:]<>"]+[^[:space:]<>"]*$') then
      raise sqlstate 'PT400' using message = 'links is the whole list: at most 50 addresses that begin with http:// or https://.';
    end if;
  end if;
  said := jsonb_strip_nulls(jsonb_build_object(
    'title', btrim(k0_ticket_update.title), 'type', k0_ticket_update.type, 'module', k0_ticket_update.module,
    'blocking', k0_ticket_update.blocking,
    'blocking_scope', case when k0_ticket_update.blocking is not null or k0_ticket_update.blocking_scope is not null then whom end));
  -- Only what is different now.
  said := (select coalesce(jsonb_object_agg(x.key, x.value), '{}') from jsonb_each(said) x where x.value is distinct from was->x.key);
  if said ? 'blocking' then
    said := said || jsonb_build_object('blocking_scope', whom);
  end if;
  if k0_ticket_update.links is not null and (select array_agg(l order by l) from jsonb_array_elements_text(k0_ticket_update.links) l)
       is distinct from (select array_agg(l->>'url' order by l->>'url') from jsonb_array_elements(was->'links') l) then
    said := said || jsonb_build_object('links', k0_ticket_update.links);
  end if;
  if said <> '{}' then
    perform k0_client_row(k.workspace_id, 'ticket_event', gen_random_uuid(), jsonb_build_object(
      'ticket_id_uid', t.uid, 'kind', 'edited', 'status', '', 'by', 'api', 'who', k.name, 'data', said::text, 'at', k0_ms()));
  end if;
  return k0_ticket_seen_by_api(t, k0_client_view(t));
end $$;

-- "It is fine" and "it is over". Said again, nothing more happens.
create or replace function public.k0_ticket_say(ticket text, what text, done text) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_ticket_caller(true);
  t records;
  at_now text;
begin
  perform k0_lock_board(k.workspace_id);
  t := k0_ticket_named(k, ticket);
  at_now := k0_client_status(t);
  if at_now <> done then
    if what = 'validated' and at_now not in ('Online', 'Answered') then
      raise sqlstate 'PT409' using message = 'Only a request that is Online or Answered can be validated. This one is ' || at_now || '.';
    elsif what = 'closed' and not k0_may_close(at_now, 'api') then
      raise sqlstate 'PT409' using message = 'This request is ' || at_now || ': it is over already.';
    end if;
    perform k0_client_row(k.workspace_id, 'ticket_event', gen_random_uuid(), jsonb_build_object(
      'ticket_id_uid', t.uid, 'kind', what, 'status', '', 'by', 'api', 'who', k.name, 'at', k0_ms()));
  end if;
  return k0_ticket_seen_by_api(t, k0_client_view(t));
end $$;

create or replace function public.k0_ticket_validate(ticket text) returns jsonb
language sql security definer set search_path = public as $$ select k0_ticket_say(ticket, 'validated', 'Validated') $$;
create or replace function public.k0_ticket_close(ticket text) returns jsonb
language sql security definer set search_path = public as $$ select k0_ticket_say(ticket, 'closed', 'Closed') $$;

-- ── Files ────────────────────────────────────────────────────────────────────
-- As for a client: the path first, then the file to the bucket with the key in the same header, then
-- k0_ticket_attach. A key has no `owner_id` in Storage, so its day is counted here, where the path is
-- asked for; a request's 20 files and the project's room are held by k0_files_count, as for anybody.

create or replace function public.k0_ticket_upload_path(ticket text, file uuid) returns text
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_ticket_caller(true);
  t records := k0_ticket_named(k, k0_ticket_upload_path.ticket);
  there api_files;
begin
  if k0_ticket_upload_path.file is null then
    raise sqlstate 'PT400' using message = 'A file needs an id.';
  end if;
  select f.* into there from api_files f where f.file = k0_ticket_upload_path.file;
  if there.file is null then
    if (select count(*) from api_files f where f.api_key_id = k.id and f.at > now() - interval '1 day')
         >= (select a_day from k0_file_limits()) then
      raise sqlstate 'PT429' using message = 'Too many files: at most ' || (select a_day from k0_file_limits()) || ' a day for one key.';
    end if;
    insert into api_files (file, ticket, api_key_id) values (k0_ticket_upload_path.file, t.uid, k.id);
  elsif there.api_key_id <> k.id or there.ticket <> t.uid then
    raise sqlstate 'PT409' using message = 'This id belongs to another file.';
  end if;
  return t.workspace_id || '/' || t.uid || '/' || k0_ticket_upload_path.file;
end $$;

create or replace function public.k0_ticket_attach(ticket text, file uuid, name text default null) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_ticket_caller(true);
  t records := k0_ticket_named(k, k0_ticket_attach.ticket);
  path text := t.workspace_id || '/' || t.uid || '/' || k0_ticket_attach.file;
  kept jsonb;
begin
  perform k0_lock_board(k.workspace_id);
  if not exists (select 1 from records r where r.workspace_id = k.workspace_id and r.kind = 'ticket_attachment' and r.uid = k0_ticket_attach.file) then
    select o.metadata into kept from storage.objects o join api_files f on f.file = k0_ticket_attach.file
     where o.bucket_id = 'ticket-attachments' and o.name = path and f.api_key_id = k.id and f.ticket = t.uid;
    if kept is null then
      raise sqlstate 'PT404' using message = 'This file has not arrived. Send it again.';
    end if;
    if (select count(*) from k0_ticket_parts(t, 'ticket_attachment')) >= (select on_a_request from k0_file_limits()) then
      raise sqlstate 'PT400' using message = 'A request holds at most ' || (select on_a_request from k0_file_limits()) || ' files.';
    end if;
    perform k0_client_row(k.workspace_id, 'ticket_attachment', k0_ticket_attach.file, jsonb_build_object(
      'ticket_id_uid', t.uid, 'name', k0_file_name(k0_ticket_attach.name, kept->>'mimetype'),
      'mime', kept->>'mimetype', 'size', (kept->>'size')::bigint, 'storage_path', path, 'at', k0_ms()));
  end if;
  return k0_ticket_seen_by_api(t, k0_client_view(t));
end $$;

-- Whether the key in the header of this request may touch the file at a path. It only looks: Storage
-- asks while it reads, where nothing can be written. And only to read a file or to send one: Storage
-- would also make a link that opens it for years to whoever has it, and Revoke could not reach that.
create or replace function public.k0_key_may_file(path text, send boolean) returns boolean
language plpgsql stable security definer set search_path = public as $$
declare
  secret text := coalesce(nullif(current_setting('request.headers', true), '')::jsonb ->> 'x-k0-key', '');
begin
  if not coalesce(regexp_replace(current_setting('storage.operation', true), '^storage\.', '') = any (case when send
        then array['object.upload']
        else array['object.get_authenticated', 'object.get_authenticated_info', 'object.head_authenticated_info'] end), false) then
    return false;
  end if;
  if secret = '' or path !~ '^[0-9a-f-]{36}/[0-9a-f-]{36}/[0-9a-f-]{36}$' then
    return false;
  end if;
  return exists (
    select 1 from api_keys a
      join memberships m on m.workspace_id = a.workspace_id and m.account_id = a.created_by
      join accounts c on c.id = a.created_by and c.approved
      join records s on s.workspace_id = a.workspace_id and s.kind = 'space' and s.uid = a.space_uid and not s.deleted
      join records t on t.workspace_id = a.workspace_id and t.kind = 'ticket' and not t.deleted
                    and t.uid::text = split_part(path, '/', 2) and t.data->>'space_uid' = a.space_uid::text
     where a.key_hash = encode(sha256(convert_to(secret, 'UTF8')), 'hex') and a.revoked_at is null and a.scope = 'tickets'
       and a.workspace_id::text = split_part(path, '/', 1)
       and (not send or exists (select 1 from api_files f
             where f.file::text = split_part(path, '/', 3) and f.ticket = t.uid and f.api_key_id = a.id)));
end $$;

create policy "k0: a key reads the files of its project" on storage.objects for select to anon
  using (bucket_id = 'ticket-attachments' and public.k0_key_may_file(name, false));
create policy "k0: a key sends the files it named" on storage.objects for insert to anon
  with check (bucket_id = 'ticket-attachments' and public.k0_key_may_file(name, true));

-- ── What happened ────────────────────────────────────────────────────────────
-- One line for each thing that changed in what a client can see. Only references: the words are read
-- when somebody asks, so what is deleted by hand is gone from here too. Kept 90 days.
create table public.ticket_feed (
  id           bigint generated always as identity primary key,
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  space_uid    uuid not null,
  ticket       uuid not null,
  type         text not null check (type in ('ticket.created', 'ticket.updated', 'ticket.status', 'ticket.comment', 'ticket.attachment')),
  -- The comment or the attachment.
  part         uuid,
  -- {"from", "to"} of a status, or {"changed": ["title", …]}.
  detail       jsonb not null default '{}',
  at           timestamptz not null default clock_timestamp()
);
create index ticket_feed_space on public.ticket_feed (space_uid, id);
create index ticket_feed_at on public.ticket_feed (at);

-- How each ticket looked the last time, as digests: a computer that sends the same row again, or
-- writes down what the cloud was already showing, changes nothing.
create table public.ticket_looks (
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  ticket       uuid not null,
  space_uid    uuid not null,
  look         jsonb not null,
  primary key (workspace_id, ticket)
);

-- It runs for every row a computer writes, under the lock of the board: so it reads what it needs, as
-- k0_client_head says it, and never the comments, which a client can make as many as they like.
create or replace function public.k0_ticket_look(t public.records) returns jsonb
language sql stable security definer set search_path = public as $$
  select jsonb_build_object(
    'status', d->>'status',
    -- Empty until somebody gives it one: the first words of the request do not count as a change.
    'title', case when btrim(coalesce(d->>'title', '')) = '' then '' else md5(btrim(d->>'title')) end,
    'type', md5(coalesce(d->>'type', '')), 'module', md5(coalesce(d->>'module', '')),
    'blocking', coalesce(d->>'blocking', '0') in ('1', 'true'), 'blocking_scope', md5(coalesce(d->>'blocking_scope', '')),
    'links', md5(coalesce(case when d ? 'links'
      then (select string_agg(l->>'url', ' ' order by l->>'url') from jsonb_array_elements(d->'links') l)
      else (select string_agg(l.data->>'url', ' ' order by l.data->>'url') from k0_ticket_parts(t, 'ticket_link') l) end, '')))
    from (select (k0_ticket_now(t)).data as d offset 0) x
$$;

-- ── Webhooks ─────────────────────────────────────────────────────────────────
create extension if not exists pg_cron with schema pg_catalog;

create table public.ticket_webhooks (
  id           uuid primary key default gen_random_uuid(),
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  space_uid    uuid not null,
  url          text not null,
  events       text[] not null,
  -- Where the signing secret is in Supabase Vault: it is shown once, when the webhook is made.
  secret_id    uuid not null,
  created_at   timestamptz not null default now(),
  off_at       timestamptz,
  -- The last answer, in words for the page. What an address answers never gets here, only its number.
  last_at      timestamptz,
  last_ok      boolean,
  last_said    text
);
create index ticket_webhooks_space on public.ticket_webhooks (space_uid);

create table public.webhook_deliveries (
  id         uuid primary key default gen_random_uuid(),
  webhook_id uuid not null references public.ticket_webhooks (id) on delete cascade,
  -- Nothing for a test.
  feed_id    bigint references public.ticket_feed (id) on delete cascade,
  made_at    timestamptz not null default now(),
  tries      integer not null default 0,
  due_at     timestamptz not null default now(),
  -- The one going on, as pg_net knows it.
  request_id bigint,
  sent_at    timestamptz,
  done_at    timestamptz,
  gave_up_at timestamptz
);
create index webhook_deliveries_due on public.webhook_deliveries (due_at) where done_at is null and gave_up_at is null;
create index webhook_deliveries_of on public.webhook_deliveries (webhook_id, made_at);

create or replace function public.k0_webhook_gone() returns trigger
language plpgsql security definer set search_path = public as $$
begin
  delete from vault.secrets s where s.id = old.secret_id;
  return old;
end $$;
create trigger k0_webhook_gone after delete on public.ticket_webhooks for each row execute function public.k0_webhook_gone();

-- An address out on the internet: a name with a dot, https, and neither a number nor a name that only
-- means something inside a network.
create or replace function public.k0_webhook_url_ok(url text) returns boolean
language sql immutable as $$
  select length(url) <= 500
    and url ~* '^https://([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]*[a-z0-9](:[0-9]{1,5})?([/?][^[:space:]]*)?$'
    and coalesce(substring(url from '^https://[^/?:]+:([0-9]+)')::integer, 443) between 1 and 65535
    and substring(lower(url) from '^https://([^/:?]+)') !~ '(^|\.)(localhost|local|internal|intranet|lan|home|corp|private|arpa)$'
$$;

-- An event as a program reads it, in the stream and in a webhook alike. Its request is as it is now;
-- nothing in its place when it is gone, or is in another project by now.
create or replace function public.k0_feed_view(f public.ticket_feed) returns jsonb
language sql stable security definer set search_path = public as $$
  select jsonb_build_object('id', f.id, 'type', f.type, 'at', floor(extract(epoch from f.at) * 1000)::bigint,
      'project', jsonb_build_object('id', f.space_uid, 'name', (select s.data->>'name' from records s
        where s.workspace_id = f.workspace_id and s.kind = 'space' and s.uid = f.space_uid)),
      'ticket', (select k0_ticket_seen_by_api(t, k0_client_head(t)) || jsonb_build_object('original', coalesce(t.data->>'original', ''))
                   from records t where t.workspace_id = f.workspace_id and t.kind = 'ticket' and t.uid = f.ticket
                    and not t.deleted and t.data->>'space_uid' = f.space_uid::text))
    || f.detail
    || case f.type
      when 'ticket.comment' then jsonb_build_object('comment', (
        select k0_client_comment_view(c) || jsonb_build_object('id', c.uid) from records c
         where c.workspace_id = f.workspace_id and c.kind = 'ticket_comment' and c.uid = f.part and not c.deleted
           and exists (select 1 from records t where t.workspace_id = f.workspace_id and t.kind = 'ticket' and t.uid = f.ticket
                         and not t.deleted and t.data->>'space_uid' = f.space_uid::text)))
      when 'ticket.attachment' then jsonb_build_object('attachment', (
        select jsonb_build_object('id', a.uid, 'name', a.data->>'name', 'mime', a.data->>'mime', 'size', (a.data->>'size')::bigint,
                 'path', a.data->>'storage_path', 'at', (a.data->>'at')::bigint) from records a
         where a.workspace_id = f.workspace_id and a.kind = 'ticket_attachment' and a.uid = f.part and not a.deleted
           and exists (select 1 from records t where t.workspace_id = f.workspace_id and t.kind = 'ticket' and t.uid = f.ticket
                         and not t.deleted and t.data->>'space_uid' = f.space_uid::text)))
      else '{}'::jsonb end
$$;

-- What carries them out: supabase/functions/webhook, which follows no redirect and answers with a
-- number. A function of its own, so that a test can put another address here.
create or replace function public.k0_webhook_door() returns text
language sql immutable as $$ select 'https://pegjzrbsogextluajmjm.supabase.co/functions/v1/webhook'::text $$;

-- How one attempt went. Anything that is not a 2xx is tried again, further and further apart, ten
-- times in a day; then that one is let go.
create or replace function public.k0_webhook_went(delivery uuid, fine boolean, said text) returns void
language plpgsql security definer set search_path = public as $$
declare
  waits integer[] := array[1, 5, 15, 30, 60, 120, 240, 480, 480];
  d webhook_deliveries;
begin
  update webhook_deliveries x set request_id = null,
    done_at = case when fine then now() end,
    -- A test is tried once: somebody is looking.
    gave_up_at = case when not fine and (x.feed_id is null or x.tries > array_length(waits, 1)) then now() end,
    due_at = case when fine or x.tries > array_length(waits, 1) then x.due_at else now() + make_interval(mins => waits[greatest(x.tries, 1)]) end
   where x.id = delivery returning * into d;
  update ticket_webhooks w set last_at = d.sent_at, last_ok = fine, last_said = said
   where w.id = d.webhook_id and (w.last_at is null or w.last_at <= d.sent_at);
end $$;

-- Sends one, signed. `x-k0-signature` is the HMAC-SHA256 of "<x-k0-timestamp>.<body>" with the
-- webhook's secret; `x-k0-delivery` stays the same when it is tried again. It never fails: one that
-- cannot be sent is one more attempt that went wrong, and whoever called goes on.
create or replace function public.k0_webhook_send(d public.webhook_deliveries) returns void
language plpgsql security definer set search_path = public, extensions, vault as $$
declare
  w ticket_webhooks;
  f ticket_feed;
  body jsonb;
  secret text;
  pass text;
  stamp text := floor(extract(epoch from clock_timestamp()))::bigint::text;
begin
  select * into w from ticket_webhooks x where x.id = d.webhook_id;
  select s.decrypted_secret into secret from vault.decrypted_secrets s where s.id = w.secret_id;
  select s.decrypted_secret into pass from vault.decrypted_secrets s where s.name = 'k0_hook_secret' limit 1;
  if d.feed_id is null then
    body := jsonb_build_object('id', null, 'type', 'test', 'at', k0_ms(), 'ticket', null, 'project', jsonb_build_object('id', w.space_uid,
      'name', (select s.data->>'name' from records s where s.workspace_id = w.workspace_id and s.kind = 'space' and s.uid = w.space_uid)));
  else
    select * into f from ticket_feed x where x.id = d.feed_id;
    body := k0_feed_view(f);
    if body->'ticket' = 'null'::jsonb then
      delete from webhook_deliveries x where x.id = d.id;
      return;
    end if;
  end if;
  if secret is null or pass is null then
    raise exception 'a secret is missing';
  end if;
  update webhook_deliveries x set tries = x.tries + 1, sent_at = now(), request_id = net.http_post(
    url := k0_webhook_door(), timeout_milliseconds := 10000,
    headers := jsonb_build_object('content-type', 'application/json', 'x-k0-hook', pass),
    body := jsonb_build_object('url', w.url, 'body', body::text, 'headers', jsonb_build_object(
      'content-type', 'application/json', 'user-agent', 'k0-webhooks', 'x-k0-event', body->>'type',
      'x-k0-delivery', d.id, 'x-k0-timestamp', stamp,
      'x-k0-signature', 'v1=' || encode(hmac(stamp || '.' || body::text, secret, 'sha256'), 'hex'))))
   where x.id = d.id;
exception when others then
  raise warning 'k0_webhook_send: %', sqlerrm;
  update webhook_deliveries x set tries = x.tries + 1, sent_at = now() where x.id = d.id;
  perform k0_webhook_went(d.id, false, 'Could not be sent.');
end $$;

-- Reads what the addresses answered, as the function that called them says it.
create or replace function public.k0_webhook_answers() returns void
language plpgsql security definer set search_path = public as $$
declare
  a record;
  heard jsonb;
  code integer;
begin
  for a in
    select d.id, r.status_code, r.content
      from webhook_deliveries d left join net._http_response r on r.id = d.request_id
     where d.request_id is not null and d.done_at is null and d.gave_up_at is null
       and (r.id is not null or d.sent_at < now() - interval '2 minutes')
     order by d.sent_at
       for update of d skip locked
  loop
    heard := case when a.status_code = 200 and a.content like '{%}' then a.content::jsonb end;
    code := (heard->>'status')::integer;
    perform k0_webhook_went(a.id, coalesce(code between 200 and 299, false), case
      when code between 300 and 399 then 'Answered ' || code || ': redirects are not followed.'
      when code is not null then 'Answered ' || code || '.'
      when heard->>'problem' = 'timeout' then 'No answer in 5 seconds.'
      when heard->>'problem' is not null then 'Could not be reached.'
      else 'Could not be sent.' end);
  end loop;
end $$;

-- Every minute: the answers, whatever is due, and what is too old to keep. An address whose last
-- message failed gets one a minute, to see whether it is back, and the others wait for it: the way out
-- is shared, with k0's own emails too, and one address that hangs must not hold it up.
create or replace function public.k0_webhook_round() returns void
language plpgsql security definer set search_path = public as $$
declare
  w ticket_webhooks;
  d webhook_deliveries;
begin
  if not pg_try_advisory_xact_lock(hashtextextended('k0-webhook-round', 0)) then
    return;
  end if;
  perform k0_webhook_answers();
  update webhook_deliveries x set gave_up_at = now()
   where x.done_at is null and x.gave_up_at is null and x.request_id is null and x.made_at < now() - interval '1 day';
  for w in
    select x.* from ticket_webhooks x where exists (select 1 from webhook_deliveries y where y.webhook_id = x.id
       and y.done_at is null and y.gave_up_at is null and y.request_id is null and y.due_at <= now())
  loop
    for d in
      select y.* from webhook_deliveries y where y.webhook_id = w.id
         and y.done_at is null and y.gave_up_at is null and y.request_id is null and y.due_at <= now()
       order by y.due_at, y.feed_id limit case when w.last_ok is false then 1 else 50 end
    loop
      perform k0_webhook_send(d);
    end loop;
  end loop;
  delete from webhook_deliveries x where x.made_at < now() - interval '7 days';
  delete from ticket_feed f where f.at < now() - interval '90 days';
  delete from api_files f where f.at < now() - interval '7 days';
  -- pg_cron writes a line for every minute and never takes one away.
  delete from cron.job_run_details r using cron.job j
   where j.jobid = r.jobid and j.jobname = 'k0-webhooks' and r.start_time < now() - interval '1 day';
end $$;

-- ── Noticing ─────────────────────────────────────────────────────────────────

-- One more line, and the webhooks that want it. The line stands whatever happens to them: each is on
-- its own, and one that goes wrong, or is being removed right now, touches neither it nor the others.
create or replace function public.k0_ticket_happened(ws uuid, space uuid, ticket uuid, type text, part uuid, detail jsonb) returns void
language plpgsql security definer set search_path = public as $$
declare
  n bigint;
  d webhook_deliveries;
  w ticket_webhooks;
begin
  insert into ticket_feed (workspace_id, space_uid, ticket, type, part, detail)
  values (ws, space, k0_ticket_happened.ticket, k0_ticket_happened.type, k0_ticket_happened.part, k0_ticket_happened.detail)
  returning id into n;
  for w in select x.* from ticket_webhooks x where x.space_uid = space and x.off_at is null and k0_ticket_happened.type = any (x.events) loop
    begin
      insert into webhook_deliveries (webhook_id, feed_id) values (w.id, n) returning * into d;
      -- At once, unless it is in trouble or has a lot on its way already: then the next round.
      if w.last_ok is not false and (select count(*) from webhook_deliveries y where y.webhook_id = w.id and y.request_id is not null) < 20 then
        perform k0_webhook_send(d);
      end if;
    exception when others then
      raise warning 'k0_ticket_happened: %', sqlerrm;
    end;
  end loop;
end $$;

-- After every row about a ticket. The board's lock is held by whoever writes (k0_records_order), so
-- the numbers of the feed are given out in the order the writes end, and none is ever passed over.
create or replace function public.k0_ticket_watch() returns trigger
language plpgsql security definer set search_path = public as $$
declare
  t records;
  was ticket_looks;
  look jsonb;
  space uuid;
  changed jsonb;
begin
  select r.* into t from records r where r.workspace_id = new.workspace_id and r.kind = 'ticket'
     and r.uid::text = case when new.kind = 'ticket' then new.uid::text else new.data->>'ticket_id_uid' end;
  select * into was from ticket_looks l where l.workspace_id = new.workspace_id and l.ticket = t.uid;
  if t.uid is null then
    return null;
  end if;
  if t.deleted or coalesce(t.data->>'space_uid', '') = '' then
    delete from ticket_looks l where l.workspace_id = t.workspace_id and l.ticket = t.uid;
    return null;
  end if;
  space := (t.data->>'space_uid')::uuid;
  look := k0_ticket_look(t);
  insert into ticket_looks as l (workspace_id, ticket, space_uid, look) values (t.workspace_id, t.uid, space, look)
  on conflict (workspace_id, ticket) do update set space_uid = excluded.space_uid, look = excluded.look
   where (l.space_uid, l.look) is distinct from (excluded.space_uid, excluded.look);
  if was.ticket is null or was.space_uid <> space then
    perform k0_ticket_happened(t.workspace_id, space, t.uid, 'ticket.created', null, '{}');
    return null;
  end if;
  if was.look->>'status' is distinct from look->>'status' then
    perform k0_ticket_happened(t.workspace_id, space, t.uid, 'ticket.status', null,
      jsonb_build_object('from', was.look->>'status', 'to', look->>'status'));
  end if;
  select jsonb_agg(x.key order by x.key) into changed from jsonb_each(look) x
   where x.key <> 'status' and x.value is distinct from was.look->x.key and not (x.key = 'title' and was.look->>'title' = '');
  if changed is not null then
    perform k0_ticket_happened(t.workspace_id, space, t.uid, 'ticket.updated', null, jsonb_build_object('changed', changed));
  end if;
  if tg_op = 'INSERT' and not new.deleted and new.kind in ('ticket_comment', 'ticket_attachment') then
    perform k0_ticket_happened(t.workspace_id, space, t.uid, replace(new.kind, '_', '.'), new.uid, '{}');
  end if;
  return null;
exception when others then
  -- A board that cannot be written because of who is listening would be worse than an event lost.
  raise warning 'k0_ticket_watch: %', sqlerrm;
  return null;
end $$;

-- What is there already is not news.
insert into public.ticket_looks (workspace_id, ticket, space_uid, look)
select t.workspace_id, t.uid, (t.data->>'space_uid')::uuid, public.k0_ticket_look(t)
  from public.records t where t.kind = 'ticket' and not t.deleted and coalesce(t.data->>'space_uid', '') <> '';

create trigger k0_ticket_watch after insert or update on public.records
  for each row when (new.kind in ('ticket', 'ticket_comment', 'ticket_link', 'ticket_attachment', 'ticket_event'))
  execute function public.k0_ticket_watch();

-- The stream, for a program nobody can reach from outside: what happened after `after`, oldest first.
create or replace function public.k0_ticket_events(after bigint default 0, page_size integer default 50) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  k api_keys := k0_ticket_caller(false);
  many integer := least(greatest(coalesce(page_size, 50), 1), 100);
  list jsonb;
begin
  select coalesce(jsonb_agg(k0_feed_view(f) order by f.id), '[]'::jsonb) into list from (
    select x.* from ticket_feed x where x.space_uid = k.space_uid and x.workspace_id = k.workspace_id and x.id > coalesce(after, 0)
     order by x.id limit many) f;
  return jsonb_build_object('events', list, 'next', coalesce(list->-1->'id', to_jsonb(coalesce(after, 0))),
    'latest', coalesce((select max(x.id) from ticket_feed x where x.space_uid = k.space_uid and x.workspace_id = k.workspace_id), 0));
end $$;

-- ── Webhooks, for the one who has the project ────────────────────────────────

create or replace function public.k0_webhook_events(wanted text[]) returns text[]
language plpgsql immutable set search_path = public as $$
declare
  every text[] := array['ticket.created', 'ticket.updated', 'ticket.status', 'ticket.comment', 'ticket.attachment'];
begin
  if wanted is null then
    return every;
  elsif cardinality(wanted) = 0 or not wanted <@ every then
    raise sqlstate 'PT400' using message = 'A webhook listens to at least one of ' || array_to_string(every, ', ') || '.';
  end if;
  return (select array_agg(e) from unnest(every) e where e = any (wanted));
end $$;

create or replace function public.k0_new_webhook(space uuid, url text, events text[] default null) returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  ws uuid := k0_own_space(space);
  secret text := 'whsec_' || replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '');
  made uuid := gen_random_uuid();
  wanted text[] := k0_webhook_events(k0_new_webhook.events);
begin
  perform k0_lock_board(ws);
  if not coalesce(k0_webhook_url_ok(btrim(k0_new_webhook.url)), false) then
    raise sqlstate 'PT400' using message = 'A webhook needs an address on the internet that begins with https://, with a name and not a number.';
  elsif (select count(*) from ticket_webhooks w where w.space_uid = space) >= 10 then
    raise sqlstate 'PT400' using message = 'A project has at most 10 webhooks. Remove one first.';
  end if;
  insert into ticket_webhooks (id, workspace_id, space_uid, url, events, secret_id)
  values (made, ws, space, btrim(k0_new_webhook.url), wanted, vault.create_secret(secret, 'k0_webhook_' || made));
  return jsonb_build_object('id', made, 'secret', secret);
end $$;

create or replace function public.k0_own_webhook(webhook uuid) returns public.ticket_webhooks
language plpgsql stable security definer set search_path = public as $$
declare
  w ticket_webhooks;
begin
  select x.* into w from ticket_webhooks x where x.id = webhook and k0_is_member(x.workspace_id);
  if w.id is null then
    raise sqlstate 'PT404' using message = 'There is no such webhook.';
  end if;
  return w;
end $$;

-- Turned off, what was still waiting for it is let go: turned on again, it hears from then on.
create or replace function public.k0_set_webhook(webhook uuid, is_on boolean default null, events text[] default null) returns void
language plpgsql security definer set search_path = public as $$
declare
  w ticket_webhooks := k0_own_webhook(webhook);
begin
  update ticket_webhooks x set
    off_at = case when is_on is null then x.off_at when is_on then null else coalesce(x.off_at, now()) end,
    last_at = case when is_on then null else x.last_at end, last_ok = case when is_on then null else x.last_ok end,
    last_said = case when is_on then null else x.last_said end,
    events = case when k0_set_webhook.events is null then x.events else k0_webhook_events(k0_set_webhook.events) end
   where x.id = w.id;
  if not is_on then
    delete from webhook_deliveries d where d.webhook_id = w.id and d.done_at is null and d.gave_up_at is null;
  end if;
end $$;

create or replace function public.k0_remove_webhook(webhook uuid) returns void
language plpgsql security definer set search_path = public as $$
declare
  w ticket_webhooks := k0_own_webhook(webhook);
begin
  delete from ticket_webhooks x where x.id = w.id;
end $$;

create or replace function public.k0_test_webhook(webhook uuid) returns void
language plpgsql security definer set search_path = public as $$
declare
  w ticket_webhooks := k0_own_webhook(webhook);
  d webhook_deliveries;
begin
  perform 1 from ticket_webhooks x where x.id = w.id for update;
  if exists (select 1 from webhook_deliveries x where x.webhook_id = w.id and x.feed_id is null and x.made_at > now() - interval '5 seconds') then
    raise sqlstate 'PT429' using message = 'A test has just been sent. Wait a few seconds.';
  end if;
  insert into webhook_deliveries (webhook_id) values (w.id) returning * into d;
  perform k0_webhook_send(d);
end $$;

-- The webhooks of every project of a board, with how the last one sent went.
create or replace function public.k0_webhooks(ws uuid) returns jsonb
language plpgsql volatile security definer set search_path = public as $$
begin
  if not k0_is_member(ws) then
    raise exception 'not a member of this workspace' using errcode = '42501';
  end if;
  -- Whoever pressed Send test is looking, and the next round may be a minute away.
  perform k0_webhook_answers();
  return coalesce((
    select jsonb_agg(jsonb_build_object('id', w.id, 'space', w.space_uid, 'url', w.url, 'events', w.events, 'on', w.off_at is null,
             'created_at', w.created_at, 'last_at', w.last_at, 'last_ok', w.last_ok, 'last_said', w.last_said,
             'waiting', (select count(*) from webhook_deliveries d where d.webhook_id = w.id and d.done_at is null and d.gave_up_at is null),
             'gave_up', (select count(*) from webhook_deliveries d where d.webhook_id = w.id and d.gave_up_at is not null and d.feed_id is not null))
           order by w.created_at)
      from ticket_webhooks w where w.workspace_id = ws), '[]'::jsonb);
end $$;

select cron.schedule('k0-webhooks', '* * * * *', 'select public.k0_webhook_round()');

-- ── Who may touch what ───────────────────────────────────────────────────────
-- No policy and no grant on the tables: they are reached only through the functions.
alter table public.api_tickets enable row level security;
alter table public.api_files enable row level security;
alter table public.ticket_feed enable row level security;
alter table public.ticket_looks enable row level security;
alter table public.ticket_webhooks enable row level security;
alter table public.webhook_deliveries enable row level security;
revoke all on public.api_tickets, public.api_files, public.ticket_feed, public.ticket_looks, public.ticket_webhooks,
  public.webhook_deliveries from anon, authenticated;

do $$
declare
  f regprocedure;
  -- The caller is nobody signed in: the key in the header is what opens these.
  with_a_key text[] := array['k0_ticket_list', 'k0_ticket_get', 'k0_ticket_create', 'k0_ticket_comment', 'k0_ticket_update',
    'k0_ticket_validate', 'k0_ticket_close', 'k0_ticket_upload_path', 'k0_ticket_attach', 'k0_ticket_events', 'k0_key_may_file'];
  for_the_owner text[] := array['k0_new_ticket_key', 'k0_new_webhook', 'k0_set_webhook', 'k0_remove_webhook', 'k0_test_webhook', 'k0_webhooks'];
  inside text[] := array['k0_ticket_caller', 'k0_ticket_named', 'k0_ticket_seen_by_api', 'k0_project_types', 'k0_ticket_words_refused',
    'k0_ticket_say', 'k0_ticket_look', 'k0_webhook_gone', 'k0_webhook_url_ok', 'k0_webhook_door', 'k0_webhook_went', 'k0_feed_view', 'k0_webhook_send', 'k0_webhook_answers',
    'k0_webhook_round', 'k0_ticket_happened', 'k0_ticket_watch', 'k0_webhook_events', 'k0_own_webhook'];
  name text;
begin
  for f, name in
    select p.oid::regprocedure, p.proname from pg_proc p
     where p.pronamespace = 'public'::regnamespace and p.proname = any (with_a_key || for_the_owner || inside)
  loop
    execute format('revoke execute on function %s from public, anon, authenticated', f);
    if name = any (with_a_key) then
      execute format('grant execute on function %s to anon, authenticated', f);
    elsif name = any (for_the_owner) then
      execute format('grant execute on function %s to authenticated', f);
    end if;
  end loop;
end $$;
