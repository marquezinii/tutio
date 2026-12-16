-- Sign-up by emailed code (functions/tutio-signup): an account still finishing its sign-up
-- carries app_metadata.signup_pending, which lets the function set its first password without
-- the "your password was changed" email. Whatever sets a password, by any path (the function,
-- a password reset, the dashboard), ends that state for good, so the quiet path can never be
-- used on an account that already has a password.
create or replace function public.tutio_end_signup_pending()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
begin
  if new.encrypted_password is distinct from old.encrypted_password
     and new.raw_app_meta_data ? 'signup_pending' then
    new.raw_app_meta_data := new.raw_app_meta_data - 'signup_pending';
  end if;
  return new;
end;
$$;

drop trigger if exists tutio_end_signup_pending on auth.users;
create trigger tutio_end_signup_pending
  before update of encrypted_password on auth.users
  for each row execute function public.tutio_end_signup_pending();

revoke all on function public.tutio_end_signup_pending() from public, anon, authenticated;
