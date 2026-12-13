-- Projects: a client's bucket of repositories, with its list of modules.
--
-- In the code a project is a `space`, because `project` already means one repository — the
-- `project` rows each machine sends up so the portal can offer them. A space is written by the
-- portal (k0-board.com/app/projects.html) and read by every machine; no machine writes one.
--
-- data of a space:   { "name": "…", "repos": ["<project uid>", …], "modules": [{ "name": "…", "hint": "…" }] }
-- data of a project: { "name": "…", "remote": "…" }

alter table public.records drop constraint if exists records_kind_check;
alter table public.records add constraint records_kind_check check (kind in (
  'project', 'space', 'epic', 'story', 'session', 'decision', 'decision_check',
  'round', 'check_item', 'dependency', 'story_log'));

-- A repository belongs to one project only. The portal greys out the taken ones; this is what
-- holds when two tabs save at the same moment.
create or replace function public.k0_space_repos_free() returns trigger
language plpgsql as $$
declare
  taken text;
begin
  if new.kind <> 'space' or new.deleted then
    return new;
  end if;
  select r.data->>'name' into taken
    from public.records r
   where r.workspace_id = new.workspace_id
     and r.kind = 'space'
     and r.uid <> new.uid
     and not r.deleted
     and coalesce(r.data->'repos', '[]'::jsonb) ?| array(select jsonb_array_elements_text(coalesce(new.data->'repos', '[]'::jsonb)))
   limit 1;
  if taken is not null then
    raise exception 'A repository in this project already belongs to "%"', taken using errcode = '23505';
  end if;
  return new;
end $$;

create trigger records_space_repos_free before insert or update on public.records
  for each row execute function public.k0_space_repos_free();
