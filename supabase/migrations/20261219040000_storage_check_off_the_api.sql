-- tutio_storage_full() (20261219020000) sat in the API's schema: any signed-in user could call
-- it through /rest/v1/rpc and have the server size the database's files on demand. It moves to
-- a schema the API doesn't serve; the cap triggers, which run as the user, still reach it.
create schema if not exists tutio_private;
revoke all on schema tutio_private from public;
grant usage on schema tutio_private to authenticated, service_role;

create or replace function tutio_private.storage_full() returns boolean
language sql stable security definer set search_path = '' as $$
  select pg_database_size(current_database()) >
         coalesce((select value from public.tutio_limits where key = 'db_bytes'), 419430400);
$$;
revoke all on function tutio_private.storage_full() from public, anon, authenticated;
grant execute on function tutio_private.storage_full() to authenticated, service_role;

create or replace function public.tutio_row_cap_batch() returns trigger
language plpgsql set search_path = '' as $$
declare account uuid; live integer; total integer; bytes bigint;
begin
  -- The whole database near its quota: nothing new grows it. Live rows are refused. New
  -- deletion markers (for rows the server never had: deletions of stored rows come through the
  -- update path) delete nothing on any device, and kept they would grow a full database: they
  -- are taken out again here, so the app's push still succeeds and its tombstones clear.
  if tutio_private.storage_full() then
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
    if grew and tutio_private.storage_full() then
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

drop function public.tutio_storage_full();
