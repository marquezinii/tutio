# Add-ons belong to the account, not to each profile

One set of add-ons, in one order, serves every profile and every device signed in to the
account; only libraries, progress and seen marks are per profile. Tutio exists so one person can
set up streaming for a whole family and stop being everyone's tech support: per-profile add-ons
would make them install everything again for each person and each device. A family lock lets
only the main profile change the add-ons, so a grandparent or a child can't break the setup by
accident; that is also why the main profile can't be deleted.

## Considered Options

- **Add-ons per profile** (Nuvio's model). Flexible (a child's profile could have fewer
  add-ons), but it multiplies the configurator's work by the number of people, which is the very
  pain Tutio sells against. A restricted kids' profile, if people ask for it, can filter on top of
  the shared set instead.
- **Add-ons per account without a lock** (Stremio's model). Anyone in the household can remove or
  reorder the add-ons by mistake, and the configurator only finds out when nothing plays.

## Consequences

- Who may change what is answered in one place, `tutio-core` `store/household.rs`; the store
  itself refuses to delete the main profile.
- The add-ons table has no profile column, and sync carries add-ons and the lock as account-wide
  data. Moving to per-profile add-ons later means a data migration on every device and in the
  cloud.
