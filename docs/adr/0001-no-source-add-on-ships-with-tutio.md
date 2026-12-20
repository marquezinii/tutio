# No source add-on ships with Tutio

Tutio installs only Cinemeta (catalogs) and OpenSubtitles (subtitles) on first launch, and no
text in the app, the site or the repository names, suggests or "recommends" an add-on whose
sources are not in the public domain. The add-on ecosystem is associated with piracy; shipping or pointing
to such an add-on risks DMCA takedowns of the repository and the release downloads, which would
end the project. The cost is real: a first launch shows full catalogs but plays nothing until the
person brings their own add-ons, so the app guides them there (import from Stremio or Nuvio, or
paste an add-on address) instead of filling the gap itself.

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
