-- How many files clients may send, counted where it holds.
--
-- The policy on storage.objects cannot count them. Storage asks it with a row it then rolls back,
-- sends the file away, and writes the real row as an administrator whom no policy stops: files sent
-- together are all asked about before any of them is there. A trigger sees that last write too, and
-- one that refuses it makes Storage throw the file away.

-- The one place to change a limit. A request's 20 are in k0_client_attach as well.
create or replace function public.k0_file_limits(out on_a_request integer, out a_day integer, out project_bytes bigint)
language sql immutable as $$
  select 20, 100, 1073741824::bigint -- 1 GB
$$;

create or replace function public.k0_files_count() returns trigger
-- Volatile, so that each count below reads what was written while it waited for the lock.
language plpgsql volatile security definer set search_path = public as $$
declare
  most record;
  board text := split_part(new.name, '/', 1);
  request text := split_part(new.name, '/', 2);
  project text;
begin
  -- Not a path of k0's: only an administrator can have written it.
  if new.name !~ '^[0-9a-f-]{36}/[0-9a-f-]{36}/[0-9a-f-]{36}$' then
    return null;
  end if;
  select * into most from k0_file_limits();
  -- One at a time for a person, whose day counts every board, and then for a board. Always in this
  -- order, and never the lock of the board's rows: a file does not hold back a computer.
  if new.owner_id is not null then
    perform pg_advisory_xact_lock(hashtextextended('k0-files-of:' || new.owner_id, 0));
  end if;
  perform pg_advisory_xact_lock(hashtextextended('k0-files:' || board, 0));

  -- The new row is already there, so each of these counts it. 42501 is how Storage takes it
  -- for a refusal, and passes its words on, rather than for something broken.
  if (select count(*) from storage.objects o where o.bucket_id = new.bucket_id
        and o.name like board || '/' || request || '/%') > most.on_a_request then
    raise exception 'A request holds at most % files.', most.on_a_request using errcode = '42501';
  end if;
  if (select count(*) from storage.objects o where o.bucket_id = new.bucket_id
        and o.owner_id = new.owner_id and o.created_at > now() - interval '1 day') > most.a_day then
    raise exception 'Too many files: at most % a day. Try again tomorrow.', most.a_day using errcode = '42501';
  end if;

  select r.data->>'space_uid' into project from records r
   where r.workspace_id = board::uuid and r.kind = 'ticket' and r.uid = request::uuid;
  if (select sum(coalesce((o.metadata->>'size')::bigint, (o.metadata->>'contentLength')::bigint, 0))
        from storage.objects o
       where o.bucket_id = new.bucket_id and o.name like board || '/%'
         and split_part(o.name, '/', 2) in (
           select r.uid::text from records r
            where r.workspace_id = board::uuid and r.kind = 'ticket' and r.data->>'space_uid' = project)
     ) > most.project_bytes then
    raise exception 'This project has no room for more files. Tell whoever invited you.' using errcode = '42501';
  end if;
  return null;
end $$;

revoke execute on function public.k0_file_limits(), public.k0_files_count() from public, anon, authenticated;

-- After, so that the policy has already turned away whoever has no business there, and they never
-- hear how full a project is. On a change too: two files sent at once to the same path are one row.
create trigger k0_files_count after insert or update of metadata on storage.objects
  for each row when (new.bucket_id = 'ticket-attachments') execute function public.k0_files_count();

-- The policy says who, the trigger how many.
create or replace function public.k0_may_send_file(path text) returns boolean
language sql stable security definer set search_path = public as $$
  select (k0_file_ticket(path)).uid is not null
$$;
