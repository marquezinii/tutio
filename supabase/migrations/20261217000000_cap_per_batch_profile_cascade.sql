-- Phase 1 of the 2026-12-16 diagnosis (docs/superpowers/specs/2026-12-16-diagnostico-proxima-fase-design.md).

-- 1. The per-account row cap ran once per inserted row: each row of a 500-row push purged old
--    deletion markers and counted every row the account has. Near the cap one push did 500
--    full counts and could outlast the statement timeout, and that table then never synced
--    again. It now runs once per statement, once per account in the batch, with the same
--    limits, the same error and the same 180-day purge of deletion markers.
create or replace function public.tutio_row_cap_batch() returns trigger
language plpgsql set search_path = '' as $$
declare account uuid; live integer; total integer;
begin
  for account in select distinct user_id from added loop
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

drop trigger profiles_cap on public.profiles;
drop trigger addons_cap on public.addons;
drop trigger settings_cap on public.settings;
drop trigger library_cap on public.library;
drop trigger progress_cap on public.progress;
drop trigger watched_cap on public.watched;
drop function public.tutio_row_cap();

-- AFTER INSERT still: an upsert that only updates existing rows adds nothing to `added`, so
-- accounts at the cap can still edit their data.
create trigger profiles_cap after insert on public.profiles
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(8, 200);
create trigger addons_cap after insert on public.addons
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(200, 2000);
create trigger settings_cap after insert on public.settings
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(100, 200);
create trigger library_cap after insert on public.library
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(20000, 60000);
create trigger progress_cap after insert on public.progress
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(20000, 60000);
create trigger watched_cap after insert on public.watched
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(20000, 60000);

-- 2. A deleted profile takes its library, progress and watched rows with it. The app deletes
--    them locally and only sends the profile's deletion marker, so on the server they stayed
--    live for good: counted against the cap, downloaded and thrown away by every new device.
--    Every row of the profile gets a deletion marker, whatever its date (a device may have
--    written one after the deletion, while the deleting device was offline): the app drops
--    them all too. Runs as the caller: row security applies.
create or replace function public.tutio_profile_cascade() returns trigger
language plpgsql set search_path = '' as $$
begin
  update public.library set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.uid and not deleted;
  update public.progress set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.uid and not deleted;
  update public.watched set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.uid and not deleted;
  return null;
end $$;

create trigger profiles_cascade after insert or update of deleted on public.profiles
  for each row when (new.deleted) execute function public.tutio_profile_cascade();

-- 3. A row that reaches the server for a profile it already holds as deleted (a device that
--    wrote it between its pull and its push) is stored as deleted.
create or replace function public.tutio_profile_gone() returns trigger
language plpgsql set search_path = '' as $$
begin
  if not new.deleted and exists (
    select 1 from public.profiles
    where user_id = new.user_id and uid = new.profile_uid and deleted
  ) then
    new.deleted := true;
  end if;
  return new;
end $$;

-- Named to sort before the <table>_touch triggers (BEFORE triggers run in name order).
create trigger library_gone before insert or update on public.library
  for each row execute function public.tutio_profile_gone();
create trigger progress_gone before insert or update on public.progress
  for each row execute function public.tutio_profile_gone();
create trigger watched_gone before insert or update on public.watched
  for each row execute function public.tutio_profile_gone();
