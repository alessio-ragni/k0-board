-- What a ticket is now.
--
-- The computer that has the board is the only one that changes a ticket. Everybody else adds a row
-- saying what they want, and until a computer has read it the ticket's own row is behind. So what is
-- handed out is the ticket with those rows counted in, here and nowhere else: the portal and the API
-- (docs/client-api.md, docs/tickets-api.md) both read through k0_ticket_now.
--
-- The rules are those of settle_tickets in core/src/tickets.rs; the two change together.
--
-- A ticket_event from outside:
--   { "ticket_id_uid", "kind": "validated|reopened|closed|edited", "status": "", "at",
--     "by": "client|owner|api",
--     "who": the name of the person or of the key, never an address,
--     "data": only on `edited`, a TEXT holding JSON (a computer keeps it in one column and sends it
--             back as text): the fields that changed, among title, type, module, blocking (true or
--             false), blocking_scope and links (the whole new list of addresses) }
-- and one a computer writes when a close came too late: kind "close_refused", by "k0".

-- The uid every computer arrives at by itself for the same text: derived_uid in core/src/tickets.rs.
create or replace function public.k0_derived_uid(said text) returns uuid
language sql immutable set search_path = public as $$
  select (substr(h, 1, 8) || '-' || substr(h, 9, 4) || '-5' || substr(h, 14, 3) || '-' ||
          substr('89ab', ('x' || substr(h, 17, 1))::bit(4)::int % 4 + 1, 1) || substr(h, 18, 3) || '-' || substr(h, 21, 12))::uuid
    from encode(sha256(convert_to(said, 'UTF8')), 'hex') h
$$;

-- What a link is called in the list: link_label in core/src/tickets.rs.
create or replace function public.k0_link_label(url text) returns text
language sql immutable set search_path = public as $$
  select case
      when host ~ '(^|\.)jam\.dev$' then 'Jam'
      when host ~ '(^|\.)loom\.com$' then 'Loom'
      when host ~ '(^|\.)figma\.com$' then 'Figma'
      when host ~ '(^|\.)docs\.google\.com$' then 'Google Docs'
      when host ~ '(^|\.)drive\.google\.com$' then 'Google Drive'
      when host ~ '(^|\.)github\.com$' then 'GitHub'
      when host ~ '(^|\.)(youtube\.com|youtu\.be)$' then 'YouTube'
      else 'Page' end
    from (select lower(split_part(regexp_replace(
            substring(url from '^[^:]+://([^/?#]*)'), '^.*@', ''), ':', 1)) as host) x
$$;

-- A name that says what the file is. The type is checked when it goes up, the name is whatever somebody
-- wrote: a page called invoice.html must not be saved as one because it was sent as a PDF. Cut first and
-- looked at after, or the cut could take the right ending off and leave another.
create or replace function public.k0_file_name(name text, mime text) returns text
language sql immutable set search_path = public as $$
  select case when lower(substring(plain from '\.([^.]*)$')) = any (ends) then plain
              else left(plain, 190) || '.' || ends[1] end
    from (select left(coalesce(nullif(btrim(regexp_replace(coalesce(k0_file_name.name, ''),
                   '[[:cntrl:]/\\\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff]', '', 'g')), ''), 'file'), 200) as plain,
                 case mime when 'image/png' then '{png}' when 'image/jpeg' then '{jpg,jpeg}' when 'image/webp' then '{webp}'
                   when 'image/gif' then '{gif}' when 'image/heic' then '{heic}' when 'application/pdf' then '{pdf}' else '{bin}' end::text[] as ends) f
$$;

-- Whether "close it" counts where the ticket stands: may_close in core/src/tickets.rs. `held` is where
-- a Blocked one was before: one that stopped halfway through the work has been started.
create or replace function public.k0_may_close(status text, by_whom text, held text default null) returns boolean
language sql immutable as $$
  select case when by_whom = 'api' then status not in ('Validated', 'Closed')
              else (case status when 'Blocked' then coalesce(nullif(held, ''), 'New') else status end)
                   in ('New', 'Needs info', 'In evaluation', 'Accepted') end
$$;

-- The same row, its data brought up to date. `links` appears in it, as [{url, label}], only when a
-- correction that nobody has read yet replaces them; otherwise they are rows of their own.
create or replace function public.k0_ticket_now(t public.records) returns public.records
language plpgsql stable security definer set search_path = public as $$
declare
  now_at text := coalesce(t.data->>'status', 'New');
  e record;
  said jsonb;
begin
  for e in
    select r.data as d from records r
     where r.workspace_id = t.workspace_id and r.kind = 'ticket_event' and r.data->>'ticket_id_uid' = t.uid::text
       and not r.deleted and r.data->>'settled_at' is null
       and r.data->>'kind' in ('validated', 'reopened', 'closed', 'edited')
     order by (r.data->>'at')::bigint, r.seq
  loop
    case e.d->>'kind'
      when 'validated' then
        if now_at in ('Online', 'Answered') then now_at := 'Validated'; end if;
      when 'reopened' then
        if now_at in ('Online', 'Answered', 'Validated', 'Closed') then now_at := 'New'; end if;
      when 'closed' then
        if k0_may_close(now_at, coalesce(e.d->>'by', 'client'), t.data->>'held_status') then now_at := 'Closed'; end if;
      else
        said := coalesce(nullif(e.d->>'data', ''), '{}')::jsonb;
        if btrim(said->>'title') = '' then said := said - 'title'; end if;
        if said->'blocking' = 'false'::jsonb then said := said || '{"blocking_scope": ""}'; end if;
        t.data := t.data || (select coalesce(jsonb_object_agg(x.key, x.value), '{}') from jsonb_each(said) x
                              where x.key in ('title', 'type', 'module', 'blocking', 'blocking_scope'));
        if jsonb_typeof(said->'links') = 'array' then
          t.data := t.data || jsonb_build_object('links', (
            select coalesce(jsonb_agg(jsonb_build_object('url', l.value, 'label', k0_link_label(l.value)) order by l.ordinality), '[]')
              from jsonb_array_elements_text(said->'links') with ordinality l));
        end if;
    end case;
  end loop;
  t.data := t.data || jsonb_build_object('status', now_at);
  return t;
end $$;

create or replace function public.k0_client_status(t public.records) returns text
language sql stable security definer set search_path = public as $$
  select (k0_ticket_now(t)).data->>'status'
$$;

-- A request as the list shows it.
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
                      order by (c.data->>'at')::bigint desc, c.seq desc limit 1))
    from (select (k0_ticket_now(t)).data as d offset 0) n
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
                                 'by', e.data->>'by', 'who', k0_shown_name(e.data->>'who'), 'at', (e.data->>'at')::bigint))
                          from k0_ticket_parts(t, 'ticket_event') e), '[]'::jsonb))
$$;

revoke execute on function
  public.k0_derived_uid(text), public.k0_file_name(text, text), public.k0_link_label(text), public.k0_may_close(text, text, text), public.k0_ticket_now(public.records)
  from public, anon, authenticated;
