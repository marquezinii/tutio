-- Fixes from the December 2026 review.

-- 1. Ties. The app takes a deletion over a live row with the same updated_at, and otherwise
--    the copy the server kept. The trigger let a live row replace a deletion of the same
--    instant, so devices and the server could disagree for good.
create or replace function public.tutio_touch() returns trigger
language plpgsql set search_path = '' as $$
begin
  if tg_op = 'UPDATE' and (
       new.updated_at < old.updated_at
       or (new.updated_at = old.updated_at and old.deleted and not new.deleted)
     ) then
    return null; -- stale write from a device that was offline: keep the newer row
  end if;
  -- clock_timestamp(), not now(): every row of a batch gets its own instant, so pulls page
  -- cleanly (now() would stamp a whole 500-row batch with one value).
  new.synced_at := clock_timestamp();
  return new;
end $$;

-- 2. Deletion markers (deleted = true) were kept forever and counted towards the per-account
--    cap. Markers older than 180 days are dropped when the account writes: every device that
--    synced in that time has applied them. A device away for longer catches up from the live
--    rows (it can only re-send an item it still holds, as a fresh copy).
create or replace function public.tutio_row_cap() returns trigger
language plpgsql set search_path = '' as $$
declare live integer; total integer;
begin
  execute format(
    'delete from public.%I where user_id = $1 and deleted and synced_at < now() - interval ''180 days''',
    tg_table_name) using new.user_id;
  execute format(
    'select count(*) filter (where not deleted), count(*) from public.%I where user_id = $1',
    tg_table_name) into live, total using new.user_id;
  if live > tg_argv[0]::integer or total > tg_argv[1]::integer then
    raise exception 'row limit reached for %', tg_table_name using errcode = 'P0001';
  end if;
  return null;
end $$;

-- 3. Sign-up throttle by network as well as by address: one network (an IPv4 /24, an IPv6
--    /64) could rotate addresses and use up the day's global allowance for everyone. The
--    global cap stays at 500 a day.
alter table public.tutio_signup_log add column if not exists net text not null default '';
create index if not exists tutio_signup_log_net on public.tutio_signup_log (net, at);

create or replace function public.tutio_signup_allowed(p_ip text, p_net text) returns boolean
language plpgsql security definer set search_path = '' as $$
declare per_hour integer; per_day integer; net_day integer; all_day integer;
begin
  delete from public.tutio_signup_log where at < now() - interval '2 days';
  select count(*) filter (where ip = p_ip and at > now() - interval '1 hour'),
         count(*) filter (where ip = p_ip),
         count(*) filter (where net = p_net),
         count(*)
    into per_hour, per_day, net_day, all_day
    from public.tutio_signup_log where at > now() - interval '1 day';
  if per_hour >= 3 or per_day >= 10 or net_day >= 30 or all_day >= 500 then
    return false;
  end if;
  insert into public.tutio_signup_log (ip, net) values (p_ip, p_net);
  return true;
end $$;
revoke all on function public.tutio_signup_allowed(text, text) from public, anon, authenticated;
grant execute on function public.tutio_signup_allowed(text, text) to service_role;
-- The old one-argument form stays until the new function is deployed (either may go first).
create or replace function public.tutio_signup_allowed(p_ip text) returns boolean
language sql security definer set search_path = '' as $$
  select public.tutio_signup_allowed(p_ip, p_ip);
$$;
revoke all on function public.tutio_signup_allowed(text) from public, anon, authenticated;
grant execute on function public.tutio_signup_allowed(text) to service_role;
