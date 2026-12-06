-- A primary key for the sign-up throttle log (keeps the advisor quiet and lets logical
-- replication and row-level tooling address rows). RLS with no policies stays on purpose:
-- only the tutio-signup function, as service role, reads or writes this table.
alter table public.tutio_signup_log
  add column id bigint generated always as identity primary key;
