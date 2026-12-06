-- Tutio optional cloud sync (Supabase Free).
--
-- Model: the desktop app is the source of truth (local-first SQLite). The cloud keeps a
-- mirror per account so several devices converge. Every row carries the client's
-- `updated_at` (last-writer-wins) and a soft `deleted` flag (tombstone). `synced_at` is
-- stamped by the server on every write and is the cursor for delta pulls:
--   pull:  select * from <table> where synced_at > :cursor order by synced_at
--   push:  upsert rows changed locally since the last push (batched)
-- Row Level Security confines every account to its own rows.

create table public.profiles (
  user_id    uuid not null default auth.uid() references auth.users on delete cascade,
  uid        text not null check (char_length(uid) between 1 and 64),
  name       text not null check (char_length(name) between 1 and 48),
  color      text not null default '#8CA0C8' check (char_length(color) <= 16),
  avatar     text check (char_length(avatar) <= 32),
  position   integer not null default 0,
  updated_at bigint not null,
  deleted    boolean not null default false,
  synced_at  timestamptz not null default now(),
  primary key (user_id, uid)
);

create table public.library (
  user_id     uuid not null default auth.uid() references auth.users on delete cascade,
  profile_uid text not null,
  meta_id     text not null check (char_length(meta_id) <= 200),
  meta_type   text not null check (char_length(meta_type) <= 32),
  name        text not null check (char_length(name) <= 300),
  poster      text check (char_length(poster) <= 1000),
  added_at    bigint not null,
  updated_at  bigint not null,
  deleted     boolean not null default false,
  synced_at   timestamptz not null default now(),
  primary key (user_id, profile_uid, meta_id)
);

create table public.progress (
  user_id       uuid not null default auth.uid() references auth.users on delete cascade,
  profile_uid   text not null,
  video_id      text not null check (char_length(video_id) <= 200),
  meta_id       text not null check (char_length(meta_id) <= 200),
  meta_type     text not null check (char_length(meta_type) <= 32),
  name          text not null check (char_length(name) <= 300),
  poster        text check (char_length(poster) <= 1000),
  background    text check (char_length(background) <= 1000),
  position_secs double precision not null check (position_secs >= 0),
  duration_secs double precision not null check (duration_secs >= 0),
  updated_at    bigint not null,
  deleted       boolean not null default false,
  synced_at     timestamptz not null default now(),
  primary key (user_id, profile_uid, video_id)
);

create table public.watched (
  user_id     uuid not null default auth.uid() references auth.users on delete cascade,
  profile_uid text not null,
  item_id     text not null check (char_length(item_id) <= 200),
  meta_id     text not null check (char_length(meta_id) <= 200),
  meta_type   text not null check (char_length(meta_type) <= 32),
  name        text not null check (char_length(name) <= 300),
  marked_at   bigint not null,
  updated_at  bigint not null,
  deleted     boolean not null default false,
  synced_at   timestamptz not null default now(),
  primary key (user_id, profile_uid, item_id)
);

create table public.addons (
  user_id       uuid not null default auth.uid() references auth.users on delete cascade,
  transport_url text not null check (char_length(transport_url) <= 2000),
  position      integer not null default 0,
  enabled       boolean not null default true,
  updated_at    bigint not null,
  deleted       boolean not null default false,
  synced_at     timestamptz not null default now(),
  primary key (user_id, transport_url)
);

create table public.settings (
  user_id    uuid not null default auth.uid() references auth.users on delete cascade,
  key        text not null check (char_length(key) <= 64),
  value      text not null check (char_length(value) <= 8000),
  updated_at bigint not null,
  deleted    boolean not null default false,
  synced_at  timestamptz not null default now(),
  primary key (user_id, key)
);

-- Delta-pull indexes.
create index profiles_sync on public.profiles (user_id, synced_at);
create index library_sync  on public.library  (user_id, synced_at);
create index progress_sync on public.progress (user_id, synced_at);
create index watched_sync  on public.watched  (user_id, synced_at);
create index addons_sync   on public.addons   (user_id, synced_at);
create index settings_sync on public.settings (user_id, synced_at);

-- Server-side cursor + last-writer-wins: an older client write never overwrites a newer row.
create or replace function public.tutio_touch() returns trigger
language plpgsql set search_path = '' as $$
begin
  if tg_op = 'UPDATE' and new.updated_at < old.updated_at then
    return null; -- stale write from a device that was offline: keep the newer row
  end if;
  -- clock_timestamp(), not now(): every row of a batch gets its own instant, so pulls page
  -- cleanly (now() would stamp a whole 500-row batch with one value).
  new.synced_at := clock_timestamp();
  return new;
end $$;

do $$
declare t text;
begin
  foreach t in array array['profiles','library','progress','watched','addons','settings'] loop
    execute format(
      'create trigger %I_touch before insert or update on public.%I
         for each row execute function public.tutio_touch()', t, t);
    execute format('alter table public.%I enable row level security', t);
    execute format(
      'create policy "own rows" on public.%I for all to authenticated
         using ((select auth.uid()) = user_id) with check ((select auth.uid()) = user_id)', t);
  end loop;
end $$;

-- Abuse guard for the free tier: per-account caps on live rows (first trigger argument;
-- profiles match the app's limit of 8) and on all rows including deletion markers (second),
-- so tombstones of past items never block new ones but can't grow without bound either.
-- AFTER INSERT on purpose: an upsert that updates an existing row never fires it, so
-- accounts at the cap can still edit their data.
create or replace function public.tutio_row_cap() returns trigger
language plpgsql set search_path = '' as $$
declare live integer; total integer;
begin
  execute format(
    'select count(*) filter (where not deleted), count(*) from public.%I where user_id = $1',
    tg_table_name) into live, total using new.user_id;
  if live > tg_argv[0]::integer or total > tg_argv[1]::integer then
    raise exception 'row limit reached for %', tg_table_name using errcode = 'P0001';
  end if;
  return null;
end $$;

create trigger profiles_cap after insert on public.profiles
  for each row execute function public.tutio_row_cap(8, 200);
create trigger addons_cap after insert on public.addons
  for each row execute function public.tutio_row_cap(200, 2000);
create trigger settings_cap after insert on public.settings
  for each row execute function public.tutio_row_cap(100, 200);
create trigger library_cap after insert on public.library
  for each row execute function public.tutio_row_cap(20000, 60000);
create trigger progress_cap after insert on public.progress
  for each row execute function public.tutio_row_cap(20000, 60000);
create trigger watched_cap after insert on public.watched
  for each row execute function public.tutio_row_cap(20000, 60000);

-- Sign-up throttle used by the tutio-signup function (service role only): per address and
-- overall per day, so nobody can mass-create accounts and fill the free database.
create table public.tutio_signup_log (
  ip text not null,
  at timestamptz not null default now()
);
create index tutio_signup_log_at on public.tutio_signup_log (at);
alter table public.tutio_signup_log enable row level security; -- no policies: API can't reach it

create or replace function public.tutio_signup_allowed(p_ip text) returns boolean
language plpgsql security definer set search_path = '' as $$
declare per_hour integer; per_day integer; all_day integer;
begin
  delete from public.tutio_signup_log where at < now() - interval '2 days';
  select count(*) filter (where ip = p_ip and at > now() - interval '1 hour'),
         count(*) filter (where ip = p_ip),
         count(*)
    into per_hour, per_day, all_day
    from public.tutio_signup_log where at > now() - interval '1 day';
  if per_hour >= 3 or per_day >= 10 or all_day >= 500 then
    return false;
  end if;
  insert into public.tutio_signup_log (ip) values (p_ip);
  return true;
end $$;
revoke all on function public.tutio_signup_allowed(text) from public, anon, authenticated;
grant execute on function public.tutio_signup_allowed(text) to service_role;

-- "Delete my account" from inside the app (data cascades with auth.users).
create or replace function public.delete_my_account() returns void
language plpgsql security definer set search_path = '' as $$
begin
  delete from auth.users where id = (select auth.uid());
end $$;
revoke all on function public.delete_my_account() from public, anon;
grant execute on function public.delete_my_account() to authenticated;
