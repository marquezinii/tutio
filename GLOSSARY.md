# Tutio

A free, open-source media center that plays what Stremio add-ons offer and hides the technical
part: a family sets it up once, then everyone just presses Watch. This file names each concept
once; code, docs and the app's texts should use these words. Each entry gives the word the app
shows in Portuguese (pt-BR) in parentheses.

Rules, limits and states live in [docs/product/jornadas-regras-estados.md](docs/product/jornadas-regras-estados.md);
the reasons behind the hard-to-reverse choices in [docs/adr/](docs/adr/).

## People

**Configurator** (configurador):
The person in a household who installs Tutio, brings the **Add-ons** and sets up the **Profiles**
for everyone else.
_Avoid_: admin, power user, owner (the **Main profile** is a profile, not a person)

**Viewer** (espectador):
Anyone in the household who only picks a **Profile** and presses Watch, without knowing what an
**Add-on** is.
_Avoid_: end user, guest

## Household

**Account** (conta):
The optional sign-in that carries a household's **Profiles**, **Add-ons** and history across
**Devices**. Tutio works fully without one.
_Avoid_: user, login, cloud profile

**Device** (aparelho):
One installed copy of Tutio, on a computer or phone; it keeps its own learning about which
**Sources** play well there.
_Avoid_: client, install, machine

**Profile** (perfil):
One person's space in a household: their own **Library**, **Progress** and **Seen marks**, under
a name and an **Avatar**.
_Avoid_: user, account

**Main profile** (perfil principal):
The **Profile** that holds the household's **Add-ons** and is the only one allowed to change them
while the **Family lock** is on; it can't be deleted.
_Avoid_: owner, admin profile, default profile

**Family lock** (trava / addons para a família toda):
The switch that lets only the **Main profile** change the **Add-ons**, so nobody else breaks the
setup by accident.
_Avoid_: parental control, PIN

**Avatar** (avatar):
The portrait that stands for a **Profile**; drawn from the project's own illustrated set only.
_Avoid_: picture, icon

## Add-ons and what they give

**Add-on** (addon):
A third-party service, speaking the Stremio add-on protocol, that gives Tutio **Catalogs**,
**Titles**, **Sources** or **Subtitles**. Tutio has no content of its own: everything a person
browses or plays comes from an add-on.
_Avoid_: plugin, extension, provider (in French the app says "extension")

**Manifest** (manifesto):
An **Add-on**'s self-description, reached at its address: what it offers and for which kinds of
**Title**. Installing an add-on means pasting this address.
_Avoid_: config, add-on URL

**Catalog add-on** (addon de catálogo):
An **Add-on** that gives **Catalogs** and the details of **Titles** (posters, synopsis, cast,
episode lists), but nothing that plays.
_Avoid_: metadata add-on, content add-on

**Source add-on** (addon de fontes):
An **Add-on** that gives **Sources**, the only kind that makes anything play. The movies and
series themselves reach Tutio only through source add-ons a person adds; Tutio never ships,
names or suggests one.
_Avoid_: stream add-on, provider, scraper

**Default add-ons** (addons que já vêm com o Tutio):
The **Catalog add-on** and the **Subtitles** add-on a new **Device** installs by itself, as
Stremio does, so the home isn't blank; third-party, removable, and never a **Source add-on**.
_Avoid_: built-in add-ons, Tutio's catalog

**Catalog** (catálogo):
A list of **Titles** an **Add-on** offers, such as "Popular movies"; the home shows each as a
**Row**.
_Avoid_: feed, collection

**Row** (fileira):
One horizontal strip on the home, made from a **Catalog** (or from **Continue watching** and the
**Library**); a person can hide rows.
_Avoid_: shelf, carousel, lane

**Title** (título):
A movie or a series as a whole, with its details, cast and, for a series, its **Episodes**.
_Avoid_: item, meta, content, media

**Episode** (episódio):
One video of a series, identified by season and number; season 0 holds the specials, which are
never the **Next episode**.
_Avoid_: chapter, video (when a series is meant)

**Source** (fonte):
One way to play a **Title** or **Episode** that a **Source add-on** offers: a web address or a
torrent, with its picture quality and language.
_Avoid_: link, stream, server, mirror (in code: "source"; "stream" only for the protocol's resource)

**Subtitles** (legendas):
Text tracks for a video, coming from the file itself or from a subtitles **Add-on**.
_Avoid_: captions, CC

## Playing

**Automatic mode** (fontes: automática):
The default way of playing: Tutio gathers every **Source**, ranks them and starts the best,
moving on to the next by itself when one fails.
_Avoid_: autoplay (that is the next-episode countdown), autopick (only the code module's name)

**Manual mode** (fontes: manual):
Playing by choosing a **Source** from the list, grouped by **Add-on**.
_Avoid_: advanced mode

**Fallback** (troca de fonte):
Automatic mode moving to the next **Source** after one fails to start or dies mid-play, resuming
where the last one stopped.
_Avoid_: retry, failover

**Source history** (histórico das fontes):
What one **Device** has learned about how each **Add-on**'s **Sources** played there, fading
over days; it shapes the next ranking.
_Avoid_: stats, telemetry (nothing leaves the device)

## Watching history

**Progress** (progresso):
The position reached in one video, kept per **Profile** so playback resumes at that second.
_Avoid_: watch state, resume point, bookmark

**Finished** (terminado):
A video watched past the point where its credits usually start; finishing it adds a **Seen mark**.
_Avoid_: completed, done

**Seen mark** (visto, "Marcar como visto"):
A **Profile**'s record that a **Title** or **Episode** was watched, set by finishing it or by hand.
_Avoid_: watched flag, history

**Continue watching** (continuar assistindo):
The **Row** of unfinished things, one card per **Title**: the **Episode** or movie touched last.
_Avoid_: recently watched, history

**Next episode** (próximo episódio):
The **Episode** after the one just **Finished**, queued into **Continue watching** and offered
when the credits roll.
_Avoid_: up next, autoplay

**Library** (biblioteca):
The **Titles** a **Profile** chose to keep for later; the home shows it as "Your library".
_Avoid_: my list, watchlist, favorites, saved

## Moving data

**Sync** (sincronização):
Copying **Profiles**, **Add-ons**, **Library**, **Progress** and **Seen marks** between a
household's **Devices** through the **Account**. **Sources** never take part.
_Avoid_: backup, cloud save

**Import** (importar):
Bringing a person's **Add-ons**, **Library**, **Progress** and **Seen marks** over from Stremio or
Nuvio; it adds to what is there and never deletes.
_Avoid_: migration, sync

**Backup** (backup):
A file with everything a **Device** holds except its sign-in, restored by adding to what is there.
_Avoid_: export (alone), snapshot

**Update** (atualização):
A newer, signed build of Tutio that downloads quietly and installs when nobody is using the app.
_Avoid_: upgrade, patch, release (a release is what the project publishes)
