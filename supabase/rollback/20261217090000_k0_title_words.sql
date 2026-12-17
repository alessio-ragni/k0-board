-- Takes back 20261217090000_k0_title_words.sql: a title of four words and 60 characters again. Nothing
-- is lost; the stories already left with a longer title stay as they are.
--
--   psql "$DB_URL" -v ON_ERROR_STOP=1 -1 -f supabase/rollback/20261217090000_k0_title_words.sql
--   supabase migration repair --status reverted 20261217090000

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
