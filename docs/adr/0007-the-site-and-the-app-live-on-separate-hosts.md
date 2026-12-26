# The site and the app live on separate hosts

`tutio.online` is the public site: what Tutio is, downloads, help, privacy, and nothing that
signs anyone in. Everything that signs in (the account page and, later, Tutio in the browser)
lives on `app.tutio.online`. The site exists to be found by search engines and answer engines;
the app exists to be used, and is kept out of their indexes.

Decided 2026-12-20, when the account page (Netflix-style: PIN, kids profiles, family lock,
password and deletion managed on the web) and a browser version were added to the plan.

## Why two hosts

- **Security.** Different hosts are different browser origins: a session kept in the app's
  `sessionStorage` cannot be read by any script on the site, and the site keeps its analytics
  beacon and looser CSP without ever touching a signed-in page. The app host gets its own CSP,
  with no inline script and no analytics: the account page names only the sync server in
  `connect-src`; the browser app opens `connect-src`, `img-src` and `media-src` to `https:`
  (never `http:`), because add-ons are installed by each user and live on any host, and adds
  `'wasm-unsafe-eval'` for the core (the 2026-12-20 web spike measured both).
- **Search.** The site's pages stay static, fast and fully crawlable (sitemap, `hreflang`
  pt-BR/en, `SoftwareApplication` and FAQ structured data, plain-text answers that answer engines
  can quote). The app sends `X-Robots-Tag: noindex` on every answer, and its own `robots.txt`
  allows everything so that crawlers can read that, so sign-in screens and empty shells never
  compete with the site in results.
- **Cost.** Both are static assets on the same Cloudflare account (free tier); the second host
  is a DNS record and a route, nothing that bills monthly.
- **Moving later.** The apps link to `https://tutio.online/account`, a redirect the site's Worker
  answers. The real address can change without shipping a new app.

## Considered options

- **Everything under one host** (`tutio.online/app`, `tutio.online/conta`). Rejected: the
  signed-in pages would share an origin with the public site, its beacon and every page that
  will ever be added there, and keeping app paths out of indexes would rely on per-path rules.
- **A second domain** (e.g. `tutio.app`). Rejected: another yearly cost and a name that splits
  the brand's search signals; a subdomain carries the main domain's trust.
- **`www` for the site.** Not needed: `tutio.online` stays canonical and `www` keeps redirecting.

## Consequences

- Routes: `tutio.online/account` (and `/conta`, `/en/account`) redirect to
  `app.tutio.online/account`, keeping the language. The account page lives in the app host from
  the start, even before the browser version exists.
- The site links to the app from its menu ("Minha conta" / "My account", and "Assistir no
  navegador" / "Watch in the browser" once that ships), always as a plain link.
- The site keeps the only `sitemap.xml`. The app's pages never appear in it.
- Help and privacy texts name "your account at tutio.online" as the place to change a PIN, the
  family lock, the password or to delete the account.
