-- Each profile's own lists (R-LIB-8): a list (`lists`) and its titles (`list_items`), synced
-- like the library (crates/tutio-core/src/store/lists.rs, sync/). Apps from before this
-- migration never read them; apps from after it read a 404 from an older server as "no lists
-- yet" and keep theirs on the device.
--
-- A list's uid is random and made of `A-Z a-z 0-9 _ -` only: the app keys a title's deletion
-- marker as `<list uid>|<title id>`.

create table public.lists (
  user_id     uuid not null default auth.uid() references auth.users on delete cascade,
  profile_uid text not null check (char_length(profile_uid) <= 64),
  uid         text not null check (uid ~ '^[A-Za-z0-9_-]{1,64}$'),
  name        text not null check (char_length(name) <= 60),
  position    integer not null default 0,
  updated_at  bigint not null,
  deleted     boolean not null default false,
  synced_at   timestamptz not null default now(),
  primary key (user_id, profile_uid, uid)
);

create table public.list_items (
  user_id     uuid not null default auth.uid() references auth.users on delete cascade,
  profile_uid text not null check (char_length(profile_uid) <= 64),
  list_uid    text not null check (list_uid ~ '^[A-Za-z0-9_-]{1,64}$'),
  meta_id     text not null check (char_length(meta_id) <= 200),
  meta_type   text not null check (char_length(meta_type) <= 32),
  name        text not null check (char_length(name) <= 300),
  poster      text check (char_length(poster) <= 1000),
  added_at    bigint not null,
  updated_at  bigint not null,
  deleted     boolean not null default false,
  synced_at   timestamptz not null default now(),
  primary key (user_id, profile_uid, list_uid, meta_id)
);

create index lists_sync      on public.lists      (user_id, synced_at);
create index list_items_sync on public.list_items (user_id, synced_at);

-- Server cursor, last writer wins and own rows only, as for every synced table.
do $$
declare t text;
begin
  foreach t in array array['lists', 'list_items'] loop
    execute format(
      'create trigger %I_touch before insert or update on public.%I
         for each row execute function public.tutio_touch()', t, t);
    execute format('alter table public.%I enable row level security', t);
    execute format(
      'create policy "own rows" on public.%I for all to authenticated
         using ((select auth.uid()) = user_id) with check ((select auth.uid()) = user_id)', t);
  end loop;
end $$;

-- Caps: live rows (the app's MAX_LISTS = 25 and MAX_LIST_ITEMS = 2500 per profile, times
-- eight profiles; model.test.mjs keeps them equal), all rows including deletion markers, and
-- a byte budget as in 20261219000000 (a real list title is about the size of a library row).
create trigger lists_cap after insert on public.lists
  referencing new table as added
  for each statement execute function public.tutio_row_cap_batch(200, 600, 1048576);
create trigger list_items_cap after insert on public.list_items
  referencing new table as added
  for each statement execute function public.tutio_row_cap_batch(20000, 60000, 8388608);
create trigger lists_cap_update after update on public.lists
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_update(200, 1048576);
create trigger list_items_cap_update after update on public.list_items
  referencing old table as was new table as now
  for each statement execute function public.tutio_row_cap_update(20000, 8388608);

-- A row for a profile the server holds as deleted is stored as deleted (20261217000000).
create trigger lists_gone before insert or update on public.lists
  for each row execute function public.tutio_profile_gone();
create trigger list_items_gone before insert or update on public.list_items
  for each row execute function public.tutio_profile_gone();

-- A title for a list the server holds as deleted (added on a device that hadn't heard yet) is
-- stored as deleted too. Named to sort after list_items_gone and before list_items_hollow:
-- BEFORE triggers run in name order.
create or replace function public.tutio_list_gone() returns trigger
language plpgsql set search_path = '' as $$
begin
  if not new.deleted and exists (
    select 1 from public.lists
    where user_id = new.user_id and profile_uid = new.profile_uid and uid = new.list_uid
      and deleted
  ) then
    new.deleted := true;
  end if;
  return new;
end $$;

create trigger list_items_gone_list before insert or update on public.list_items
  for each row execute function public.tutio_list_gone();

-- Deletion markers keep only their key (as 20261219000000 does for the library). A function
-- of its own: tutio_hollow_deleted's fallback blanks meta_id, which is part of a list title's
-- key.
create or replace function public.tutio_list_hollow() returns trigger
language plpgsql set search_path = '' as $$
begin
  if new.deleted then
    if tg_table_name = 'lists' then
      new.name := '';
      new.position := 0;
    else
      new.meta_type := '';
      new.name := '';
      new.poster := null;
    end if;
  end if;
  return new;
end $$;

create trigger lists_hollow before insert or update on public.lists
  for each row execute function public.tutio_list_hollow();
create trigger list_items_hollow before insert or update on public.list_items
  for each row execute function public.tutio_list_hollow();

-- A deleted list takes its titles: every live title gets a deletion marker, dated no earlier
-- than the list's. Runs as the caller: row security applies.
create or replace function public.tutio_list_cascade() returns trigger
language plpgsql set search_path = '' as $$
begin
  update public.list_items set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.profile_uid and list_uid = new.uid
      and not deleted;
  return null;
end $$;

create trigger lists_cascade after insert or update of deleted on public.lists
  for each row when (new.deleted) execute function public.tutio_list_cascade();

-- A deleted profile takes its lists and their titles too (20261217000000, extended).
create or replace function public.tutio_profile_cascade() returns trigger
language plpgsql set search_path = '' as $$
begin
  update public.library set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.uid and not deleted;
  update public.progress set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.uid and not deleted;
  update public.watched set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.uid and not deleted;
  update public.list_items set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.uid and not deleted;
  update public.lists set deleted = true, updated_at = greatest(updated_at, new.updated_at)
    where user_id = new.user_id and profile_uid = new.uid and not deleted;
  return null;
end $$;
