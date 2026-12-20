# No source add-on ships with Tutio

Tutio installs only Cinemeta (catalogs) and OpenSubtitles (subtitles) on first launch, and no
text in the app, the site or the repository names, suggests or "recommends" an add-on whose
sources are not in the public domain. The add-on ecosystem is associated with piracy; shipping or pointing
to such an add-on risks DMCA takedowns of the repository and the release downloads, which would
end the project. The cost is real: a first launch shows full catalogs but plays nothing until the
person brings their own add-ons, so the app guides them there (import from Stremio or Nuvio, or
paste an add-on address) instead of filling the gap itself.

The line is between metadata and the videos themselves. Shipping a catalog add-on (posters,
synopses, lists) and a subtitles add-on is what Stremio does and spares a blank home; shipping
sources would be distributing other people's films. Tutio feeds nothing: every title and every
video reaches the app through an add-on (the maintainer's words, 2026-12-20: "a gente não
alimenta o sistema").

## Considered Options

- **Bundle a public-domain source add-on** (Public Domain Movies) so the first Watch always plays.
  Rejected as a default: almost nothing on the home rows is public domain, so most titles would
  still have no source, and it opens the door to "the app comes with sources". It stays a one-tap
  suggestion on the Add-ons page.
- **A curated list of popular add-ons**, as some clients do. Rejected for the legal risk above.

## Consequences

- Activation depends on the person already having add-ons: the configurator, Tutio's main
  persona, usually does. The home says "Nothing will play yet" when no add-on gives sources.
- Screenshots, demos and docs use catalog-only or public-domain content (the Blender open films).
- The line is about what people are shown or pointed to. Code that reads the marks other source
  add-ons write in their labels (debrid cache marks, language flags), and the tests that copy
  those labels, name the add-ons as a data format; they never appear in the app, the site or a
  document meant for people choosing add-ons. Docs describe them generically ("a torrent add-on").
