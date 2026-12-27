-- 1. The account page's list of devices, as on Netflix: GoTrue keeps one row per sign-in in
--    auth.sessions, which the API can't reach, so these two functions show an account its own
--    and end one of them. Only what the page shows leaves the table: never the address (IP) a
--    device used, nor anything a session could be used with.
create or replace function public.tutio_sessions()
returns table (id uuid, seen_at timestamptz, user_agent text, current boolean)
language sql stable security definer set search_path = '' as $$
  select s.id,
         -- refreshed_at is a plain timestamp, in UTC.
         coalesce(s.refreshed_at at time zone 'utc', s.updated_at, s.created_at),
         s.user_agent,
         coalesce(s.id::text = (select auth.jwt()) ->> 'session_id', false)
    from auth.sessions s
   where s.user_id = (select auth.uid())
     and (s.not_after is null or s.not_after > now())
   order by 2 desc
   limit 100;
$$;
revoke all on function public.tutio_sessions() from public, anon;
grant execute on function public.tutio_sessions() to authenticated;

-- Its refresh tokens go with it (on delete cascade), so the device can't renew its access: it
-- stops syncing when the token it holds runs out, within the hour. Another account's session, or
-- one already gone, is nothing to do.
create or replace function public.tutio_end_session(p_session uuid) returns void
language sql security definer set search_path = '' as $$
  delete from auth.sessions s where s.id = p_session and s.user_id = (select auth.uid());
$$;
revoke all on function public.tutio_end_session(uuid) from public, anon;
grant execute on function public.tutio_end_session(uuid) to authenticated;

-- 2. A deleted profile takes its preferences too (`account.prefs.<uid>`, R-SET-6). The row goes
--    for good, without a deletion mark: a device drops its copy with the profile, and nobody
--    reads one whose profile is gone. Left there, each would take one of the account's 100
--    settings. The rest is 20261220020000's.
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
  delete from public.settings where user_id = new.user_id and key = 'account.prefs.' || new.uid;
  return null;
end $$;
