# Tutio for TVs (planned)

Not started yet. The order we have in mind:

1. **Android TV / Google TV**: closest to `apps/android` (same Media3 player); needs remote
   navigation (D-pad focus) in `packages/ui` and the Leanback launcher entry.
2. **Samsung (Tizen) and LG (webOS)**: web apps on the TV; the interface can be reused, the
   Rust core would run elsewhere or be replaced by a thin web client.

What has to change for Android TV: any Android user agent counts as a phone (`platform.ts`), so a
TV mode; D-pad focus outside the player; `LEANBACK_LAUNCHER`, a banner, and `uses-feature` leanback
and touchscreen not required; sizes for ten feet; a disk rule for 8-16 GB boxes (`fits_on_disk` in
`tutio-stream`); a MediaSession. On hold by the maintainer's call (2026-12-17); it starts with a
design document of its own.

Want to help? Open an issue first so we can agree on the approach.
