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

## Application state and client data

The UI is a static SvelteKit SPA (`routes/+layout.ts` disables SSR). Shared rune modules
live for one running window. The core owns profiles, the library, progress and saved settings.
The client reads them through `lib/api.ts` and listens for changes in the layout and open pages.

| Lifetime | What lives there | How it stays current |
| --- | --- | --- |
| Viewer | Page state, history snapshots, episode marks, pending playback | `session.svelte.ts` uses the local row, stable UID and kids flag. A rename keeps the page. A different viewer remounts it. The player consumes a request once. |
| Device | Appearance, player settings and hidden Home rows | `prefs.ts` orders writes per setting. A failed read blocks writes until a successful retry or a confirmed JSON parse error. Failed edits roll back to the last confirmed snapshot. |
| Browser storage | Search history, Explore filters, sort order and small UI choices | Searches and filters use the profile UID and kids flag. Legacy keys lack a verified owner and are ignored. Signing out with account data removal clears both generations of searches and filters. The UI also works when storage is unavailable. |
| Memory cache | Catalogs, metadata, recommendations and navigation snapshots | A viewer change, sync, add-on change, import or cache clear invalidates cached pages. The catalog and metadata cache holds up to 200 entries. Localization keeps up to 2,000 answers across languages and batches requests by language. |

Use `$state.raw` for responses that are replaced whole. A page that saves a snapshot on
navigation captures the viewer on entry (`lib/lastView.ts`). Keep edited fields separate from
the saved copy until committing a patch. Tests alongside these modules exercise delayed
replies and failed writes. `e2e/smoke.spec.ts` covers profile changes and storage failures in Chromium.

## Testing a second worktree

When another checkout runs the development server on port 1420, set `TUTIO_E2E_PORT`
to an unused port for Playwright. With that option Playwright starts this checkout's
server and fails if the port is taken.

```powershell
$env:TUTIO_E2E_PORT = "15128"
pnpm --filter @tutio/ui e2e
```
