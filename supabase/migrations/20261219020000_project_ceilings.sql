-- Limits for the whole project, from the third bug-hunt round (docs/bug-hunt-2026-12.md).
--
-- 1. A ceiling on the whole database. The byte budget (20261219000000) bounds each account
--    (~31 MB at worst) but not their sum: about ten to sixteen cheap accounts could fill the
--    Free plan's 500 MB, and over the quota every request answers 402, for everyone. Past
--    `db_bytes` (400 MB by default, in `tutio_limits`) nothing new may grow the database:
--    inserts with live rows and updates that grow rows fail with "server storage full";
--    deletions and edits that keep or shrink a row still land, so people can make room and
--    everything already stored keeps syncing. The size is read through a security definer
--    function (the API roles may not have the privilege to read it).
create table if not exists public.tutio_limits (
  key text primary key,
  value bigint not null
);
alter table public.tutio_limits enable row level security; -- no policies: API can't reach it
insert into public.tutio_limits (key, value) values ('db_bytes', 419430400)
  on conflict (key) do nothing;

create or replace function public.tutio_storage_full() returns boolean
language sql stable security definer set search_path = '' as $$
  select pg_database_size(current_database()) >
         coalesce((select value from public.tutio_limits where key = 'db_bytes'), 419430400);
$$;
revoke all on function public.tutio_storage_full() from public, anon, authenticated;
grant execute on function public.tutio_storage_full() to authenticated, service_role;

create or replace function public.tutio_row_cap_batch() returns trigger
language plpgsql set search_path = '' as $$
declare account uuid; live integer; total integer; bytes bigint;
begin
  -- The whole database near its quota: nothing new grows it. Deletions still land (a batch
  -- of deletion markers only), so people can make room.
  if exists (select 1 from added where not deleted) and public.tutio_storage_full() then
    raise exception 'server storage full' using errcode = 'P0001';
  end if;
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
    if grew and public.tutio_storage_full() then
      raise exception 'server storage full' using errcode = 'P0001';
    end if;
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

-- 2. Sign-up emails stay under the email quota. Resend's free plan sends 100 a day, and GoTrue
--    60 an hour (production config): the daily ceilings of 20261219000000 (300 requests, 500
--    addresses) sat above both, so a few connections could use up the day's email for
--    everyone, password recovery included. Now at most 20 requests an hour and 70 a day for
--    everyone together, which leaves room for recovery emails; and since GoTrue's hourly limit
--    is no longer reached by sign-ups, its 429 no longer tells a new address (refused) from a
--    taken one (answered without an email).
--    The per-address limits (5 an hour, 10 a day) count per network, so one connection can no
--    longer block a stranger's sign-up for a day; 20 a day per address from everywhere still
--    bounds the codes one inbox can get.
--    Same lock as 20261219010000; bodies otherwise as there.
create or replace function public.tutio_signup_allowed(p_ip text, p_net text, p_email text)
returns boolean
language plpgsql security definer set search_path = '' as $$
declare
  h text := encode(sha256(convert_to(lower(btrim(p_email)), 'UTF8')), 'hex');
  again integer; per_hour integer; per_day integer; net_day integer; all_day integer;
begin
  perform pg_advisory_xact_lock(hashtextextended('tutio_signup_allowed', 0));
  delete from public.tutio_signup_log where at < now() - interval '2 days';
  select count(*) into again from public.tutio_signup_log
    where email_hash = h and at > now() - interval '1 hour';
  if (select count(*) filter (where email_hash = h and net = p_net) >= 5
             or count(*) filter (where ip = p_ip) >= 6
             or count(*) >= 20
        from public.tutio_signup_log where at > now() - interval '1 hour') then
    return false;
  end if;
  if (select count(*) filter (where email_hash = h and net = p_net) >= 10
          or count(*) filter (where email_hash = h) >= 20
          or count(*) filter (where ip = p_ip) >= 20
          or count(*) filter (where net = p_net) >= 60
          or count(*) >= 70
        from public.tutio_signup_log where at > now() - interval '1 day') then
    return false;
  end if;
  if again = 0 then
    select count(distinct coalesce(email_hash, id::text))
             filter (where ip = p_ip and at > now() - interval '1 hour'),
           count(distinct coalesce(email_hash, id::text)) filter (where ip = p_ip),
           count(distinct coalesce(email_hash, id::text)) filter (where net = p_net),
           count(distinct coalesce(email_hash, id::text))
      into per_hour, per_day, net_day, all_day
      from public.tutio_signup_log where at > now() - interval '1 day';
    if per_hour >= 3 or per_day >= 10 or net_day >= 30 or all_day >= 70 then
      return false;
    end if;
  end if;
  insert into public.tutio_signup_log (ip, net, email_hash) values (p_ip, p_net, h);
  return true;
end $$;
revoke all on function public.tutio_signup_allowed(text, text, text) from public, anon, authenticated;
grant execute on function public.tutio_signup_allowed(text, text, text) to service_role;

-- The two-argument fallback (unused since the function passes the address): the same global
-- ceilings, so it can't be the way around them.
create or replace function public.tutio_signup_allowed(p_ip text, p_net text) returns boolean
language plpgsql security definer set search_path = '' as $$
declare per_hour integer; per_day integer; net_day integer; all_day integer;
begin
  perform pg_advisory_xact_lock(hashtextextended('tutio_signup_allowed', 0));
  delete from public.tutio_signup_log where at < now() - interval '2 days';
  select count(*) filter (where ip = p_ip and at > now() - interval '1 hour'),
         count(*) filter (where ip = p_ip),
         count(*) filter (where net = p_net),
         count(*)
    into per_hour, per_day, net_day, all_day
    from public.tutio_signup_log where at > now() - interval '1 day';
  if per_hour >= 3 or per_day >= 10 or net_day >= 30 or all_day >= 70
     or (select count(*) >= 20 from public.tutio_signup_log where at > now() - interval '1 hour') then
    return false;
  end if;
  insert into public.tutio_signup_log (ip, net) values (p_ip, p_net);
  return true;
end $$;
revoke all on function public.tutio_signup_allowed(text, text) from public, anon, authenticated;
grant execute on function public.tutio_signup_allowed(text, text) to service_role;
