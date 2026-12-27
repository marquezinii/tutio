-- Kids profiles (requirement F-11), marked on the account's web page (tutio.online/account).
--
-- A kids profile sees only titles rated for children and can't manage add-ons, other profiles
-- or the account; the app enforces it (crates/tutio-core/src/kids.rs, store/household.rs).
--
-- Who writes it: as for `pin` (20261220000000), every device and the web page sign in as the
-- same auth user, so "own rows" is the whole server-side rule and the column belongs to the
-- account's sessions. The app never sends it (its pushes leave the column out, and PostgREST's
-- upsert only updates the columns it is sent), so no device can undo the mark; a new profile
-- pushed by a device starts as not a kids profile (the default). The web page changes only
-- `kids` and leaves `updated_at` alone.
alter table public.profiles add column if not exists kids boolean not null default false;

-- A deleted profile keeps only its key: its marks go with it (as 20261220000000 does for the
-- PIN). Same trigger, replaced.
create or replace function public.tutio_profile_hollow() returns trigger
language plpgsql set search_path = '' as $$
begin
  if new.deleted then
    new.pin := null;
    new.kids := false;
  end if;
  return new;
end $$;
