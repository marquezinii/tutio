-- Two ways past the per-account row limit (diagnosis 2026-12-16, deferred from phase 1).
--
-- 1. Concurrent pushes: each statement counted the account's rows without seeing the other's
--    uncommitted ones, so two devices pushing at once could both land and go past the limit.
--    The count now waits for any other push to the same table of the same account (an
--    advisory lock held until commit), and then sees its rows.
-- 2. Revives: only inserts were checked, and bringing a deleted row back is an update. An
--    account could keep a few live rows and many deleted ones, then revive them all. Updates
--    that revive rows are now checked against the live limit too; other edits are not, so an
--    account at the limit can still edit its data.
create or replace function public.tutio_row_cap_batch() returns trigger
language plpgsql set search_path = '' as $$
declare account uuid; live integer; total integer;
begin
  for account in select distinct user_id from added order by 1 loop
    perform pg_advisory_xact_lock(hashtextextended(tg_table_name || ':' || account::text, 0));
    execute format(
      'delete from public.%I where user_id = $1 and deleted and synced_at < now() - interval ''180 days''',
      tg_table_name) using account;
    execute format(
      'select count(*) filter (where not deleted), count(*) from public.%I where user_id = $1',
      tg_table_name) into live, total using account;
    if live > tg_argv[0]::integer or total > tg_argv[1]::integer then
      raise exception 'row limit reached for %', tg_table_name using errcode = 'P0001';
    end if;
  end loop;
  return null;
end $$;

-- Accounts that had fewer deleted rows after the update than before: something came back.
create or replace function public.tutio_row_cap_revive() returns trigger
language plpgsql set search_path = '' as $$
declare account uuid; live integer;
begin
  for account in
    select w.user_id
    from (select user_id, count(*) filter (where deleted) as d from was group by 1) w
    join (select user_id, count(*) filter (where deleted) as d from now group by 1) n using (user_id)
    where n.d < w.d
    order by 1
  loop
    perform pg_advisory_xact_lock(hashtextextended(tg_table_name || ':' || account::text, 0));
    execute format(
      'select count(*) filter (where not deleted) from public.%I where user_id = $1',
      tg_table_name) into live using account;
    if live > tg_argv[0]::integer then
      raise exception 'row limit reached for %', tg_table_name using errcode = 'P0001';
    end if;
  end loop;
  return null;
end $$;

create trigger profiles_cap_revive after update on public.profiles
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_revive(8);
create trigger addons_cap_revive after update on public.addons
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_revive(200);
create trigger settings_cap_revive after update on public.settings
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_revive(100);
create trigger library_cap_revive after update on public.library
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_revive(20000);
create trigger progress_cap_revive after update on public.progress
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_revive(20000);
create trigger watched_cap_revive after update on public.watched
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_revive(20000);
