-- Fixes from the 2026-12-17 sync and backend review.

-- 1. A byte budget per account. The row caps alone let one account fill most of the Free
--    plan's 500 MB: rows padded to the column limits, most of them deletion markers (which
--    kept their whole payload), and plain edits that grew rows were never checked. Over the
--    quota every request answers 402, for every user.
--
--    Budget per table: the live-row cap times about twice a real row, so an account full of
--    real, live rows still fits. pg_column_size of real rows (a series with a metahub poster
--    and a TMDB background): library 200 bytes, progress 288, watched 160.
--      library  20000 x 420 B =  8 MB      addons   200 x ~5 KB = 1 MB
--      progress 20000 x 630 B = 12 MB      settings 100 x ~10 KB = 1 MB
--      watched  20000 x 420 B =  8 MB      profiles: never near 1 MB (200 rows at most)
--    About 31 MB per account at worst, where it was about 350 MB.
--
--    Inserts: the same statement-level check as before, with the byte sum taken in the same
--    scan as the counts (one pass over the account's rows, as in 20261217000000). Over any
--    limit it raises the same error: installed apps read "row limit reached" as `sync_full`.
create or replace function public.tutio_row_cap_batch() returns trigger
language plpgsql set search_path = '' as $$
declare account uuid; live integer; total integer; bytes bigint;
begin
  for account in select distinct user_id from added order by 1 loop
    perform pg_advisory_xact_lock(hashtextextended(tg_table_name || ':' || account::text, 0));
    execute format(
      'delete from public.%I where user_id = $1 and deleted and synced_at < now() - interval ''180 days''',
      tg_table_name) using account;
    execute format(
      'select count(*) filter (where not deleted), count(*), coalesce(sum(pg_column_size(t.*)), 0)
         from public.%I t where user_id = $1',
      tg_table_name) into live, total, bytes using account;
    if live > tg_argv[0]::integer or total > tg_argv[1]::integer
       or (tg_nargs > 2 and bytes > tg_argv[2]::bigint) then
      raise exception 'row limit reached for %', tg_table_name using errcode = 'P0001';
    end if;
  end loop;
  return null;
end $$;

-- Updates: accounts whose statement brought rows back (fewer deletion markers after than
-- before) are held to the live cap, as in 20261218000000; accounts whose rows grew are held
-- to the byte budget. Edits that keep or shrink the size (moving a position, deleting) always
-- pass, so an account at its limit can still edit and free space.
create or replace function public.tutio_row_cap_update() returns trigger
language plpgsql set search_path = '' as $$
declare account uuid; revived boolean; grew boolean; live integer; bytes bigint;
begin
  for account, revived, grew in
    select w.user_id, n.d < w.d, n.b > w.b
    from (select o.user_id, count(*) filter (where o.deleted) as d, sum(pg_column_size(o.*)) as b
            from was o group by 1) w
    join (select c.user_id, count(*) filter (where c.deleted) as d, sum(pg_column_size(c.*)) as b
            from now c group by 1) n using (user_id)
    where n.d < w.d or n.b > w.b
    order by 1
  loop
    perform pg_advisory_xact_lock(hashtextextended(tg_table_name || ':' || account::text, 0));
    execute format(
      'select count(*) filter (where not deleted), coalesce(sum(pg_column_size(t.*)), 0)
         from public.%I t where user_id = $1',
      tg_table_name) into live, bytes using account;
    if (revived and live > tg_argv[0]::integer) or (grew and bytes > tg_argv[1]::bigint) then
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

create trigger profiles_cap after insert on public.profiles
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(8, 200, 1048576);
create trigger addons_cap after insert on public.addons
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(200, 2000, 1048576);
create trigger settings_cap after insert on public.settings
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(100, 200, 1048576);
create trigger library_cap after insert on public.library
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(20000, 60000, 8388608);
create trigger progress_cap after insert on public.progress
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(20000, 60000, 12582912);
create trigger watched_cap after insert on public.watched
  referencing new table as added for each statement execute function public.tutio_row_cap_batch(20000, 60000, 8388608);

drop trigger profiles_cap_revive on public.profiles;
drop trigger addons_cap_revive on public.addons;
drop trigger settings_cap_revive on public.settings;
drop trigger library_cap_revive on public.library;
drop trigger progress_cap_revive on public.progress;
drop trigger watched_cap_revive on public.watched;
drop function public.tutio_row_cap_revive();

create trigger profiles_cap_update after update on public.profiles
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_update(8, 1048576);
create trigger addons_cap_update after update on public.addons
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_update(200, 1048576);
create trigger settings_cap_update after update on public.settings
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_update(100, 1048576);
create trigger library_cap_update after update on public.library
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_update(20000, 8388608);
create trigger progress_cap_update after update on public.progress
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_update(20000, 12582912);
create trigger watched_cap_update after update on public.watched
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_update(20000, 8388608);

-- 2. Deletion markers keep only their key. The app drops the local row when a deletion
--    arrives and sends its own markers with these columns blank already, so nothing reads
--    them; kept, they were free storage for anyone filling an account. Rows already deleted
--    are left as they are: rewriting them would re-stamp synced_at and every device would
--    download them all again.
--    Named to sort after <table>_gone (which can turn a row into a deletion) and before
--    <table>_touch: BEFORE triggers run in name order.
create or replace function public.tutio_hollow_deleted() returns trigger
language plpgsql set search_path = '' as $$
begin
  if new.deleted then
    -- Keys a table doesn't have are ignored; key columns are never listed.
    new := jsonb_populate_record(new, case tg_table_name
      when 'library' then '{"meta_type": "", "name": "", "poster": null}'::jsonb
      else '{"meta_id": "", "meta_type": "", "name": "", "poster": null, "background": null}'::jsonb
    end);
  end if;
  return new;
end $$;

create trigger library_hollow before insert or update on public.library
  for each row execute function public.tutio_hollow_deleted();
create trigger progress_hollow before insert or update on public.progress
  for each row execute function public.tutio_hollow_deleted();
create trigger watched_hollow before insert or update on public.watched
  for each row execute function public.tutio_hollow_deleted();

-- 3. profile_uid had no length limit (profiles.uid has 64). Added NOT VALID so the migration
--    can't fail on an old row, then validated where every row fits (they all should: the app
--    makes uids as UUIDs). New and changed rows are checked either way.
alter table public.library add constraint library_profile_uid_len
  check (char_length(profile_uid) <= 64) not valid;
alter table public.progress add constraint progress_profile_uid_len
  check (char_length(profile_uid) <= 64) not valid;
alter table public.watched add constraint watched_profile_uid_len
  check (char_length(profile_uid) <= 64) not valid;
do $$
declare t text;
begin
  foreach t in array array['library', 'progress', 'watched'] loop
    begin
      execute format('alter table public.%I validate constraint %I', t, t || '_profile_uid_len');
    exception when check_violation then
      raise notice '% has rows with a profile_uid over 64 characters: constraint left not valid', t;
    end;
  end loop;
end $$;

-- 4. Sign-up resends. "Resend code" asks for the same address again, and every request counted
--    against the connection's 3 an hour: one sign-up and two resends used up the household's
--    hour. The limits on new accounts now count addresses, so a resend for an address asked
--    for in the last hour doesn't use one up. Each address gets at most 5 requests an hour and
--    each connection 6, whatever the address (every request emails someone). Addresses are
--    kept as hashes only, and the log still keeps two days.
alter table public.tutio_signup_log add column if not exists email_hash text;
create index if not exists tutio_signup_log_email on public.tutio_signup_log (email_hash, at);

create or replace function public.tutio_signup_allowed(p_ip text, p_net text, p_email text)
returns boolean
language plpgsql security definer set search_path = '' as $$
declare
  h text := encode(sha256(convert_to(lower(btrim(p_email)), 'UTF8')), 'hex');
  again integer; per_hour integer; per_day integer; net_day integer; all_day integer;
begin
  delete from public.tutio_signup_log where at < now() - interval '2 days';
  select count(*) into again from public.tutio_signup_log
    where email_hash = h and at > now() - interval '1 hour';
  -- Every request emails someone, resends included: at most 6 an hour per connection, so a
  -- few connections can't use up the project's hourly email allowance (sign-up and password
  -- recovery for everyone) through resends.
  if again >= 5 or (select count(*) from public.tutio_signup_log
                    where ip = p_ip and at > now() - interval '1 hour') >= 6 then
    return false;
  end if;
  -- Daily ceilings on requests (emails sent), resends included: a connection or a network
  -- resending to a few addresses all day can't drain the project's daily email quota, and
  -- everyone together stays under it.
  if (select count(*) filter (where email_hash = h) >= 10
          or count(*) filter (where ip = p_ip) >= 20
          or count(*) filter (where net = p_net) >= 60
          or count(*) >= 300
        from public.tutio_signup_log where at > now() - interval '1 day') then
    return false;
  end if;
  if again = 0 then
    -- A new address: the per-connection, per-network and daily limits of 20261216000000,
    -- counted in addresses (rows from the older two-argument calls count one each).
    select count(distinct coalesce(email_hash, id::text))
             filter (where ip = p_ip and at > now() - interval '1 hour'),
           count(distinct coalesce(email_hash, id::text)) filter (where ip = p_ip),
           count(distinct coalesce(email_hash, id::text)) filter (where net = p_net),
           count(distinct coalesce(email_hash, id::text))
      into per_hour, per_day, net_day, all_day
      from public.tutio_signup_log where at > now() - interval '1 day';
    if per_hour >= 3 or per_day >= 10 or net_day >= 30 or all_day >= 500 then
      return false;
    end if;
  end if;
  insert into public.tutio_signup_log (ip, net, email_hash) values (p_ip, p_net, h);
  return true;
end $$;
revoke all on function public.tutio_signup_allowed(text, text, text) from public, anon, authenticated;
grant execute on function public.tutio_signup_allowed(text, text, text) to service_role;
-- The one- and two-argument forms stay: the function in production calls the two-argument one
-- until the new function is deployed, and the new function falls back to it if it lands first.
