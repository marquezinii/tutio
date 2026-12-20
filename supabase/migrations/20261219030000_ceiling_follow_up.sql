-- Follow-up to 20261219020000, from a security review of it.
--
-- 1. New deletion markers got past the database ceiling: a statement made only of them was let
--    through, and each account could still store as many as its own caps allow. With the
--    database full they are now taken out again as they land (see tutio_row_cap_batch).
--
-- 2. The global sign-up ceiling (20 an hour, 70 a day) was cheap to use up: a /24 could take 6
--    an hour and 60 a day. Each network now gets at most 6 an hour and 20 a day, whatever the
--    connection, so using up the day takes at least four networks. A whole lockout is still
--    possible for someone with many networks: the ceiling guards the email quota, whose loss
--    would also stop password recovery; a proof of work or CAPTCHA would close it (recorded in
--    docs/bug-hunt-2026-12.md).

create or replace function public.tutio_row_cap_batch() returns trigger
language plpgsql set search_path = '' as $$
declare account uuid; live integer; total integer; bytes bigint;
begin
  -- The whole database near its quota: nothing new grows it. Live rows are refused. New
  -- deletion markers (for rows the server never had: deletions of stored rows come through the
  -- update path) delete nothing on any device, and kept they would grow a full database: they
  -- are taken out again here, so the app's push still succeeds and its tombstones clear.
  if public.tutio_storage_full() then
    if exists (select 1 from added where not deleted) then
      raise exception 'server storage full' using errcode = 'P0001';
    end if;
    execute format(
      'delete from public.%I t using added a
        where t.user_id = a.user_id and t.deleted and (t.*) is not distinct from (a.*)',
      tg_table_name);
    return null;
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
             or count(*) filter (where net = p_net) >= 6
             or count(*) >= 20
        from public.tutio_signup_log where at > now() - interval '1 hour') then
    return false;
  end if;
  if (select count(*) filter (where email_hash = h and net = p_net) >= 10
          or count(*) filter (where email_hash = h) >= 20
          or count(*) filter (where ip = p_ip) >= 20
          or count(*) filter (where net = p_net) >= 20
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
