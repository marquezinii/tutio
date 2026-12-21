# @tutio/ui

The Tutio interface (Svelte 5 + SvelteKit, static build), used by every app.

- `src/routes`: screens (home, explore in `discover`, search, library, detail, player, add-ons,
  import, settings).
- `src/lib/components`: building blocks (hero, rows, cards, top bar, bottom navigation).
- `src/lib/api.ts`: every call to the Rust side (`crates/tutio-shell` and the apps' own commands).
- `src/lib/platform.ts`: where the page runs. Phone styles hang off `html.mobile`.
- `src/lib/i18n`: texts in English, Português (Brasil), Español, Français and Deutsch.
- `vite.config.js`: SvelteKit's options too (there is no `svelte.config.js`).

Pages and components import from `src/lib` as `#lib/…`, with the file's extension
(`#lib/api.ts`, `#lib/ui.svelte.ts`, `#lib/components/Icon.svelte`): a subpath import, declared in
`package.json`.

```bash
pnpm ui:dev    # from the root; open http://localhost:1420 (add ?mobile for the phone layout)
pnpm check     # types and Svelte checks
```
