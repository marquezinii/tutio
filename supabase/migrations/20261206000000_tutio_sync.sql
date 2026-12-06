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
  new.synced_at := now();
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

-- Abuse guard for the free tier: cap rows per account and table.
create or replace function public.tutio_row_cap() returns trigger
language plpgsql set search_path = '' as $$
declare n integer;
begin
  execute format('select count(*) from public.%I where user_id = $1', tg_table_name)
    into n using new.user_id;
  if n >= 20000 then
    raise exception 'row limit reached for %', tg_table_name using errcode = 'P0001';
  end if;
  return new;
end $$;

do $$
declare t text;
begin
  foreach t in array array['library','progress','watched'] loop
    execute format(
      'create trigger %I_cap before insert on public.%I
         for each row execute function public.tutio_row_cap()', t, t);
  end loop;
end $$;

-- "Delete my account" from inside the app (data cascades with auth.users).
create or replace function public.delete_my_account() returns void
language plpgsql security definer set search_path = '' as $$
begin
  delete from auth.users where id = (select auth.uid());
end $$;
revoke all on function public.delete_my_account() from public, anon;
grant execute on function public.delete_my_account() to authenticated;
