-- A problem with k0, reported from k0 itself: it becomes a request in the project k0 has of its own,
-- with the technical log beside it, and whoever runs k0 gets one email about it.
--
-- Whoever has signed in may report one, let in or not yet: that is when it is needed most. Reporting
-- puts them in that project as one who sees only their own, so what follows is the page of the
-- requests as it is (k0-board.com/app/requests.html).
--
-- The log goes after seven days and the request stays. Which project it is, is one row put there by
-- hand, so it is not in this repository:
--
--   insert into problem_inbox (space_uid) values ('<the uid of the project>');

create table public.problem_inbox (
  one       boolean primary key default true check (one),
  space_uid uuid not null
);

-- The logs, and only they, are taken away by themselves: a client's own files never are.
create table public.problem_files (
  file         uuid primary key,
  workspace_id uuid not null references public.workspaces (id) on delete cascade,
  ticket       uuid not null,
  at           timestamptz not null default now()
);
create index problem_files_at on public.problem_files (at);

alter table public.problem_inbox enable row level security;
alter table public.problem_files enable row level security;
revoke all on public.problem_inbox, public.problem_files from anon, authenticated;

-- A log is plain text. It is saved as one whatever it is called: k0_file_name below.
update storage.buckets set allowed_mime_types = array_append(allowed_mime_types, 'text/plain')
 where id = 'ticket-attachments' and not 'text/plain' = any (allowed_mime_types);

create or replace function public.k0_file_name(name text, mime text) returns text
language sql immutable set search_path = public as $$
  select case when lower(substring(plain from '\.([^.]*)$')) = any (ends) then plain
              else left(plain, 190) || '.' || ends[1] end
    from (select left(coalesce(nullif(btrim(regexp_replace(coalesce(k0_file_name.name, ''),
                   '[[:cntrl:]/\\​-‏‪-‮⁠-⁩﻿]', '', 'g')), ''), 'file'), 200) as plain,
                 case mime when 'image/png' then '{png}' when 'image/jpeg' then '{jpg,jpeg}' when 'image/webp' then '{webp}'
                   when 'image/gif' then '{gif}' when 'image/heic' then '{heic}' when 'application/pdf' then '{pdf}'
                   when 'text/plain' then '{txt}' else '{bin}' end::text[] as ends) f
$$;

-- ── Reporting ────────────────────────────────────────────────────────────────
-- `request` and `file` are ids the computer makes up: sent twice, it is one request and one email.
-- The log then goes up to `path` and is put on the request by k0_client_attach, as any file.
create function public.k0_report_problem(request uuid, file uuid, note text default null, version text default null, os text default null)
returns jsonb
language plpgsql security definer set search_path = public as $$
declare
  me accounts;
  space records;
  m space_members;
  seen jsonb;
  known boolean;
  said text := btrim(coalesce(note, ''), E' \t\n\r');
  from_k0 text := 'k0 ' || coalesce(nullif(left(btrim(version), 40), ''), '?') || coalesce(' on ' || nullif(left(btrim(os), 80), ''), '');
begin
  select * into me from accounts where id = auth.uid();
  if me.id is null then
    raise sqlstate 'PT401' using message = 'Sign in first.';
  elsif request is null or file is null then
    raise sqlstate 'PT400' using message = 'A report needs an id, and one for its file.';
  end if;
  select r.* into space from records r join problem_inbox i on i.space_uid = r.uid where r.kind = 'space' and not r.deleted;
  if space.uid is null then
    raise sqlstate 'PT503' using message = 'k0 Cloud is not taking reports yet. k0 tries again by itself.';
  end if;

  if not k0_is_member(space.workspace_id) then
    select * into m from space_members x where x.space_uid = space.uid and x.account_id = me.id;
    if m.removed_at is not null then
      raise sqlstate 'PT403' using message = 'This account can no longer report problems. Write to hello@k0-board.com.';
    elsif m.account_id is null then
      insert into space_members (workspace_id, space_uid, account_id, sees)
      values (space.workspace_id, space.uid, me.id, 'own') on conflict do nothing;
    end if;
  end if;

  -- Before looking whether it is there: the same report sent twice at once is one, and one email.
  perform k0_lock_board(space.workspace_id);
  known := exists (select 1 from records r where r.workspace_id = space.workspace_id and r.kind = 'ticket' and r.uid = request);
  seen := k0_client_ask(space.uid, request, case when said = '' then 'No note. Sent from ' || from_k0 || '.' else said end);
  insert into problem_files (file, workspace_id, ticket) values (k0_report_problem.file, space.workspace_id, request)
    on conflict do nothing;
  if not known then
    perform k0_client_edit(space.uid, request, 'Bug');
    perform k0_notify(jsonb_build_object('kind', 'problem', 'key', seen->>'key', 'email', me.email, 'name', me.name,
      'note', said, 'from', from_k0, 'address', space.uid || '/' || request));
  end if;
  return jsonb_build_object('space', space.uid, 'ticket', request, 'key', seen->>'key',
    'path', k0_client_upload_path(space.uid, request, k0_report_problem.file));
end $$;

-- ── After seven days ─────────────────────────────────────────────────────────
-- Only Storage's own API takes away a file and not just its row, so the function
-- supabase/functions/sweep does it, and says here which are gone. Until it has said so they are asked
-- for again, every hour.
create function public.k0_reports_due() returns text[]
language sql stable security definer set search_path = public as $$
  select coalesce(array_agg(x.path), '{}') from (
    select f.workspace_id || '/' || f.ticket || '/' || f.file as path from problem_files f
     where f.at < now() - interval '7 days' order by f.at limit 100) x
$$;

-- Emptied and marked deleted, so that every computer hears of it and drops its own (docs/client-data.md).
create function public.k0_reports_swept(paths text[]) returns void
language plpgsql security definer set search_path = public as $$
declare
  f problem_files;
begin
  for f in select x.* from problem_files x
            where x.at < now() - interval '7 days' and x.workspace_id || '/' || x.ticket || '/' || x.file = any (paths) loop
    perform k0_lock_board(f.workspace_id);
    update records r set deleted = true, data = '{}', machine = 'portal', changed_at = greatest(r.changed_at, k0_ms())
     where r.workspace_id = f.workspace_id and r.kind = 'ticket_attachment' and r.uid = f.file;
    delete from problem_files x where x.file = f.file;
  end loop;
end $$;

create function public.k0_sweep_reports() returns void
language plpgsql security definer set search_path = public, extensions, vault as $$
declare
  secret text := (select decrypted_secret from vault.decrypted_secrets where name = 'k0_hook_secret' limit 1);
  due text[] := k0_reports_due();
begin
  if secret is null or cardinality(due) = 0 then
    return;
  end if;
  perform net.http_post(
    url := 'https://pegjzrbsogextluajmjm.supabase.co/functions/v1/sweep', timeout_milliseconds := 30000,
    body := jsonb_build_object('paths', due),
    headers := jsonb_build_object('content-type', 'application/json', 'x-k0-hook', secret));
end $$;

select cron.schedule('k0-problem-logs', '17 * * * *', 'select public.k0_sweep_reports()');

revoke execute on function public.k0_report_problem(uuid, uuid, text, text, text), public.k0_reports_due(),
  public.k0_reports_swept(text[]), public.k0_sweep_reports() from public, anon, authenticated;
grant execute on function public.k0_report_problem(uuid, uuid, text, text, text) to authenticated;
grant execute on function public.k0_reports_swept(text[]) to service_role;
