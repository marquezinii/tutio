-- A deleted profile keeps its PIN and its kids mark (20261220000000 and 20261220010000 erased
-- them). A device that hadn't heard of the deletion can bring the profile back with a later
-- change of its own, and it never sends those two columns: the profile came back open, for
-- everyone, with nobody told. The deleted row still goes for good after 180 days
-- (20261216000000), and with the account.
drop trigger if exists profiles_hollow on public.profiles;
drop function if exists public.tutio_profile_hollow();
