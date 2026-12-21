# Deleting a client's data when they ask

Nothing deletes it by itself: removing a person from a project, turning off a link and deleting a
project all leave every request, comment and file where it is. When somebody asks, it is done by
hand, with Claude, by whoever runs k0 Cloud. There is no button, on purpose.

## What there is about a person

| Where | What |
|---|---|
| `auth.users`, `accounts` | name, email, picture |
| `space_members`, `client_acts`, `client_seen` | which projects they are in, how much they sent in the last day, which requests they have opened |
| `records`, kind `ticket` | their requests: `requester_id` is their account, `requester` their name |
| `records`, kinds `ticket_*` | what is on those requests, and **their comments on other people's**, which carry the name alone, as the history does for who confirmed, reopened, closed or corrected one (`who`) |
| `api_tickets` | the email a program gave for a request it opened for them ([tickets-api.md](tickets-api.md)) |
| the bucket `ticket-attachments` | their files; the record sent with a problem of k0 goes by itself after seven days |
| `problem_files` | which of those files are such records: a row with ids and a date, gone with the file |
| the owner's computers | the same rows in k0's database, the files in `~/.k0/cache/attachments/<ticket>/` |
| elsewhere | whatever the owner's own programs kept of what the API and the webhooks gave them; a story somebody wrote quoting them, the email that said they joined |

## The steps

Agree first on what goes: everything, or the person's name with the requests left for the project.
What follows is everything. Take a backup, show the list to the owner, and only then go on.

1. **Look.** With the SQL editor of k0 Cloud or `psql`:

   ```sql
   select id, email, name from accounts where email = 'person@example.com';
   select uid, data->>'key_num' as t, left(data->>'original', 60) from records
    where kind = 'ticket' and data->>'requester_id' = '<account id>';
   -- Opened for them by a program, perhaps before they had an account: these requests go too.
   select ticket from api_tickets where requester_email = lower('person@example.com');
   -- Comments on other requests have only the name: read them before choosing.
   select c.uid, c.data->>'author', left(c.data->>'text', 60) from records c
    where c.kind = 'ticket_comment' and c.data->>'voice' = 'client' and c.data->>'author' = '<name>';
   select name from storage.objects
    where bucket_id = 'ticket-attachments' and (owner_id = '<account id>'
      -- One sent by a program has no owner: it goes with its request.
      or split_part(name, '/', 2) in ('<the requests above>'));
   ```

2. **The files**, from the Storage page of k0 Cloud or its API. Deleting their rows with SQL would
   leave the files themselves behind.

3. **The rows**, emptied and marked deleted, so that every computer hears of it and drops its own.
   `machine` has to change with them: a computer skips the rows that carry its own name.
   Do it while nobody is working on those requests: what a computer writes in the same second comes back.

   ```sql
   with gone as (
     select workspace_id, uid from records
      where kind = 'ticket' and (data->>'requester_id' = '<account id>'
         or uid in (select ticket from api_tickets where requester_email = lower('person@example.com')))
   )
   update records r set deleted = true, data = '{}', machine = 'by hand',
          changed_at = (extract(epoch from now()) * 1000)::bigint
     from gone g
    where r.workspace_id = g.workspace_id
      and (r.kind = 'ticket' and r.uid = g.uid
        or r.kind like 'ticket\_%' and r.data->>'ticket_id_uid' = g.uid::text);

   update records set deleted = true, data = '{}', machine = 'by hand',
          changed_at = (extract(epoch from now()) * 1000)::bigint
    where kind in ('ticket_comment', 'ticket_attachment') and uid in ('<the ones chosen in step 1>');

   delete from api_tickets where requester_email = lower('person@example.com');
   ```

   Their name in the history of requests that stay goes the same way: the same `update` without
   `deleted`, and `data = data - 'who'`, where `kind = 'ticket_event'` and `data->>'who' = '<name>'`.

   The stream of events and the webhooks hold references only: with the rows gone there is nothing to
   read in them.

4. **The computers.** Leave k0 running, signed in, on each of them until the requests are gone from
   *Tickets*, then delete their folders in `~/.k0/cache/attachments/`. One that stays off would keep
   its copy.

5. **The account.** This takes away their projects, their counts and what they have opened too:

   ```sql
   delete from auth.users where id = '<account id>';
   ```

6. **The rest**: stories that quote them, the email in the owner's mailbox, backups older than the
   day when they expire.

Run the queries of step 1 again: they answer nothing. Then write back to the person.
