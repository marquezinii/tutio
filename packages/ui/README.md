# @tutio/ui

The Tutio interface (Svelte 5 + SvelteKit, static build), used by every app.

- `src/routes`: screens (home, explore in `discover`, search, library, detail, player, add-ons,
  import, settings).
- `src/lib/components`: building blocks (hero, rows, cards, top bar, bottom navigation).
- `src/lib/api.ts`: every call to the Rust side (`crates/tutio-shell` and the apps' own commands).
- `src/lib/platform.ts`: where the page runs. Phone styles hang off `html.mobile`.
- `src/lib/i18n`: texts in English, Português (Brasil), Español, Français and Deutsch.

```bash
pnpm ui:dev    # from the root; open http://localhost:1420 (add ?mobile for the phone layout)
pnpm check     # types and Svelte checks
```
