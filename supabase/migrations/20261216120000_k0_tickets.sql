-- Tickets: what a client asked for, numbered T1, T2… by a counter of their own.
--
-- They travel as rows of `records` like the rest of the board. A machine writes the ticket itself;
-- a client only ever adds rows, and the machine that has the board reads them and decides.
--
-- data of a ticket:            { "story_id_uid", "space_uid", "project_path", "key_num", "status", "source",
--                                "requester", "requester_id", "title", "original", "type", "module",
--                                "blocking", "blocking_scope", "requested_at", … }
-- data of a ticket_comment:    { "ticket_id_uid", "voice": "client|ai|owner", "author", "text", "at" }
-- data of a ticket_link:       { "ticket_id_uid", "url", "label", "at" }
-- data of a ticket_attachment: { "ticket_id_uid", "name", "mime", "size", "storage_path", "at" }
-- data of a ticket_event:      { "ticket_id_uid", "kind": "status|validated|reopened", "status", "by", "at" }

alter table public.records drop constraint if exists records_kind_check;
alter table public.records add constraint records_kind_check check (kind in (
  'project', 'space', 'epic', 'story', 'session', 'decision', 'decision_check',
  'round', 'check_item', 'dependency', 'story_log',
  'ticket', 'ticket_comment', 'ticket_link', 'ticket_attachment', 'ticket_event'));

-- The next T number, beside the next K number and never mixed with it.
alter table public.workspaces add column next_ticket integer not null default 1;

-- One number, handed out once, whichever machine asks.
create or replace function public.k0_next_ticket(ws uuid) returns integer
language plpgsql security definer set search_path = public as $$
declare
  n integer;
begin
  if not k0_is_member(ws) then
    raise exception 'not a member of this workspace' using errcode = '42501';
  end if;
  update workspaces set next_ticket = next_ticket + 1 where id = ws returning next_ticket - 1 into n;
  return n;
end $$;

-- Moves the counter past the numbers a machine already holds and answers the next one, taking
-- none. Asked with 0 it only looks, which is also how k0 finds out that this cloud has tickets.
create or replace function public.k0_reserve_tickets(ws uuid, upto integer) returns integer
language plpgsql security definer set search_path = public as $$
declare
  n integer;
begin
  if not k0_is_member(ws) then
    raise exception 'not a member of this workspace' using errcode = '42501';
  end if;
  update workspaces set next_ticket = greatest(next_ticket, upto + 1) where id = ws returning next_ticket into n;
  return n;
end $$;

revoke execute on function public.k0_next_ticket(uuid), public.k0_reserve_tickets(uuid, integer) from anon, public;
grant execute on function public.k0_next_ticket(uuid), public.k0_reserve_tickets(uuid, integer) to authenticated;
