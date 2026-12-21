-- Takes back 20261221140000_k0_problem_reports.sql: k0 can no longer report a problem, and the reports
-- waiting on people's computers go on waiting.
--
--   psql "$DB_URL" -v ON_ERROR_STOP=1 -1 -f supabase/rollback/20261221140000_k0_problem_reports.sql
--   supabase migration repair --status reverted 20261221140000
--   supabase functions delete sweep
--
-- What is lost: which project the reports went to, and which files were logs. SWEEP FIRST: a log that
-- is still there stays, and nothing takes it away any more. What stays: the requests, and whoever
-- reported one, in that project.

select cron.unschedule('k0-problem-logs');
drop function public.k0_report_problem(uuid, uuid, text, text, text), public.k0_reports_due(),
  public.k0_reports_swept(text[]), public.k0_sweep_reports();
drop table public.problem_files, public.problem_inbox;

update storage.buckets set allowed_mime_types = array_remove(allowed_mime_types, 'text/plain') where id = 'ticket-attachments';

create or replace function public.k0_file_name(name text, mime text) returns text
language sql immutable set search_path = public as $$
  select case when lower(substring(plain from '\.([^.]*)$')) = any (ends) then plain
              else left(plain, 190) || '.' || ends[1] end
    from (select left(coalesce(nullif(btrim(regexp_replace(coalesce(k0_file_name.name, ''),
                   '[[:cntrl:]/\\\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff]', '', 'g')), ''), 'file'), 200) as plain,
                 case mime when 'image/png' then '{png}' when 'image/jpeg' then '{jpg,jpeg}' when 'image/webp' then '{webp}'
                   when 'image/gif' then '{gif}' when 'image/heic' then '{heic}' when 'application/pdf' then '{pdf}' else '{bin}' end::text[] as ends) f
$$;
