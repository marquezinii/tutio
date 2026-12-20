-- The sign-up throttle counts, then records, one request at a time.
--
-- `tutio_signup_allowed` counted the log and then inserted into it, under READ COMMITTED and
-- with no lock: requests arriving together all saw counts under the limits and all got
-- through. A burst of parallel calls from one host passed every limit (per address, per
-- connection, per network, per day) and could use up the project's hourly email allowance,
-- which blocks sign-up and password recovery for everyone. The row caps got this same fix
-- in 20261218000000.
--
-- One transaction-scoped lock for the whole function: sign-ups are few, so taking turns costs
-- nothing, and every limit (including the global ones) is then exact. The bodies are the ones
-- of 20261219000000 (three arguments) and 20261216000000 (two), with the lock added first.

create or replace function public.tutio_signup_allowed(p_ip text, p_net text, p_email text)
returns boolean
language plpgsql security definer set search_path = '' as $$
declare
  h text := encode(sha256(convert_to(lower(btrim(p_email)), 'UTF8')), 'hex');
  again integer; per_hour integer; per_day integer; net_day integer; all_day integer;
begin
  -- Held until the calling request commits: the next call counts this one's row.
  perform pg_advisory_xact_lock(hashtextextended('tutio_signup_allowed', 0));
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
  -- Daily ceilings on requests (emails sent), resends included.
  if (select count(*) filter (where email_hash = h) >= 10
          or count(*) filter (where ip = p_ip) >= 20
          or count(*) filter (where net = p_net) >= 60
          or count(*) >= 300
        from public.tutio_signup_log where at > now() - interval '1 day') then
    return false;
  end if;
  if again = 0 then
    -- A new address: the per-connection, per-network and daily limits, counted in addresses
    -- (rows from the older two-argument calls count one each).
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

-- The two-argument form, still the fallback of the deployed function: the same lock.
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
  if per_hour >= 3 or per_day >= 10 or net_day >= 30 or all_day >= 500 then
    return false;
  end if;
  insert into public.tutio_signup_log (ip, net) values (p_ip, p_net);
  return true;
end $$;
revoke all on function public.tutio_signup_allowed(text, text) from public, anon, authenticated;
grant execute on function public.tutio_signup_allowed(text, text) to service_role;
