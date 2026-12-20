-- A PIN per profile (requirement F-11), set on the account's web page (tutio.online/account).
--
-- `pin` holds a PBKDF2-HMAC-SHA256 hash in the format docs/domain-model.md describes
-- (`pbkdf2-sha256$<iterations>$<salt b64>$<hash b64>`), never the PIN. It is a convenience
-- lock against children and relatives on a shared screen, not security: a 4-6 digit PIN is
-- found from its hash in seconds by anyone who can read the row.
--
-- Who writes it. Every device and the web page sign in as the same auth user (one account per
-- household), so row security cannot tell them apart: "own rows" (20261206000000) already keeps
-- the column to the account's own sessions, and that is the whole server-side rule. The app
-- never sends the column (its pushes list only the columns they change, and PostgREST's upsert
-- updates only those), so no device, this version or an older one, can wipe it. The web page
-- changes only `pin` (and leaves `updated_at` alone, so a device's pending edit of the name
-- still lands); devices pick the new value up because the write moves `synced_at`.
alter table public.profiles add column if not exists pin text
  check (pin is null or (char_length(pin) <= 200
         and pin ~ '^pbkdf2-sha256\$[0-9]{1,7}\$[A-Za-z0-9+/]+={0,2}\$[A-Za-z0-9+/]+={0,2}$'));

-- A deleted profile keeps only its key, as deletion markers of the other tables do
-- (20261219000000): its PIN hash goes. Named to sort before profiles_touch.
create or replace function public.tutio_profile_hollow() returns trigger
language plpgsql set search_path = '' as $$
begin
  if new.deleted then
    new.pin := null;
  end if;
  return new;
end $$;

create trigger profiles_hollow before insert or update on public.profiles
  for each row execute function public.tutio_profile_hollow();
