# Tutio

A free, open-source media center that plays what Stremio add-ons offer and hides the technical
part: a family sets it up once, then everyone just presses Watch. This file names each concept
once; code, docs and the app's texts should use these words. Each entry gives, in parentheses,
the Portuguese (pt-BR) word the app shows or the Portuguese docs use.

This is a glossary and nothing else. Rules, limits and states live in
[docs/product/jornadas-regras-estados.md](docs/product/jornadas-regras-estados.md); how each
concept is stored and named in each layer (tables, the sync server, backup files) in
[docs/domain-model.md](docs/domain-model.md); the reasons behind the hard-to-reverse choices in
[docs/adr/](docs/adr/).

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
The optional sign-in that carries a household's **Profiles**, **Add-ons**, **Account settings**,
**Library**, **Progress** and **Seen marks** across **Devices**. Tutio works fully without one.
_Avoid_: user, login, cloud profile

**Sign-in code** (código de entrada):
A one-time code emailed to the **Account**'s address that signs a **Device** in without the
password ("Get a code by email instead"); how a family member's device joins.
_Avoid_: magic link, invite code, token, OTP (in the interface)

**Device** (aparelho):
One installed copy of Tutio, on a computer or phone, with its own **Device settings** and
**Source history**.
_Avoid_: client, install, machine

**Profile** (perfil):
One person's space in a household: their own **Library**, **Progress** and **Seen marks**, under
a name and an **Avatar**.
_Avoid_: user, account

**Main profile** (perfil principal):
The **Profile** that speaks for the household: it decides the **Account settings** and, while the
**Family lock** is on, is the only one that changes the **Add-ons**.
_Avoid_: owner, dono, admin profile, default profile

**Seeded profile** (perfil inicial):
The **Profile** a new **Device** starts with, before anyone creates another; named in the
person's language on the first launch. It is not necessarily the **Main profile**.
_Avoid_: default profile

**Family lock** (trava, "Addons para a família toda"):
The switch that lets only the **Main profile** change the **Add-ons**, so nobody else breaks the
setup by accident.
_Avoid_: parental control, PIN

**PIN** (PIN):
A 4 to 6 digit code that a **Profile** may have, asked whenever someone chooses that profile;
set on the **Account**'s web page, never in the app. A convenience lock for a shared screen,
not security.
_Avoid_: password, passcode, lock code

**Kids profile** (perfil infantil):
A **Profile** marked on the **Account**'s web page that sees only titles rated for children (by
TMDB's age ratings for the app language's country) and can't change **Add-ons**, other
profiles, the account or the device's data. Leaving it asks the **Main profile**'s **PIN** when
it has one. Never the main profile. Not security either.
_Avoid_: child profile, kid mode, parental control

**Avatar** (avatar):
The portrait that stands for a **Profile**: one of the project's own illustrations, or the first
letter of the name on the profile's colour.
_Avoid_: picture, icon, photo

**Account settings** (configurações da conta):
The household's choices that belong to the **Account** and reach every **Device**: which
**Profile** is the **Main profile**, and the **Family lock**.
_Avoid_: global settings, shared settings

**Device settings** (ajustes do aparelho):
The choices that stay on one **Device**: video quality, sound, appearance, which **Rows** show,
**Automatic mode** or **Manual mode**. What a **Profile** chose for itself (language, audio,
**Subtitles**, next episode, skipping intros) goes with it to every **Device** of the **Account**.
_Avoid_: preferences (when the device is meant), synced settings

## Add-ons and what they give

**Add-on** (addon):
A third-party service, speaking the Stremio add-on protocol, that gives Tutio **Catalogs**,
**Titles**, **Sources** or **Subtitles**. Tutio has no content of its own: everything a person
browses or plays comes from an add-on.
_Avoid_: plugin, extension, provider (in French the app says "extension")

**Add-on address** (endereço do addon):
Where an **Add-on**'s **Manifest** is reached, and what a person pastes to install it. It often
carries a personal key.
_Avoid_: link, add-on link

**Manifest** (manifesto, `manifest.json`):
An **Add-on**'s self-description: what it offers and for which kinds of **Title**.
_Avoid_: config

**Catalog add-on** (addon de catálogo):
An **Add-on** that gives **Catalogs** and the details of **Titles** (posters, synopsis, cast,
episode lists), but nothing that plays.
_Avoid_: metadata add-on, content add-on

**Source add-on** (addon de fontes):
An **Add-on** that gives **Sources**, the only kind that makes anything play. The movies and
series themselves reach Tutio only through source add-ons a person adds.
_Avoid_: stream add-on, provider, scraper

**Debrid service** (serviço de debrid):
A paid service a person connects to a **Source add-on**, which downloads torrents on its own
servers and hands back web addresses that start at once.
_Avoid_: premium link, cache

**Default add-ons** (addons que já vêm com o Tutio):
The **Catalog add-on** and the **Subtitles** add-on a new **Device** installs by itself, as
Stremio does, so **Home** isn't blank; third-party, removable, and never a **Source add-on**.
_Avoid_: built-in add-ons, Tutio's catalog

**Catalog** (catálogo):
A list of **Titles** an **Add-on** offers, such as "Popular movies"; **Home** shows each as a
**Row**.
_Avoid_: feed, collection

**Title** (título):
A movie or a series as a whole, with its details, cast and, for a series, its **Episodes**. A
title is the one its **Add-on** names: the same film from two catalog add-ons is two titles.
_Avoid_: item, meta, content, media

**Episode** (episódio):
One video of a series, as its **Add-on** numbers it, usually by season and number; season 0
holds the specials.
_Avoid_: chapter, video (when a series is meant)

**Season** (temporada):
A numbered run of a series' **Episodes**. Season 0 comes last and is shown as Extras; when the
**Add-on** numbers no seasons, the series is one plain list of episodes.
_Avoid_: series (for one season), specials, part

**Cast** (elenco):
The people who act in a **Title** or in one **Season**, each with the character they play. The
**Guests** (convidados) are the ones in a single **Episode**, listed apart from its season's cast.
_Avoid_: credits, actors, crew, X-Ray

**Saga** (saga):
The movies that tell one story, in the order they came out, as TMDB groups them. A movie is part
of one saga at most; series and movies only announced are not in it.
_Avoid_: collection, franchise, universe

**Source** (fonte):
One way to play a **Title** or **Episode** that a **Source add-on** offers: a web address or a
torrent, with its picture quality and language.
_Avoid_: link, stream, server, mirror

**Server** (servidor):
Where a **Source add-on** keeps the files behind some of its **Sources**, by the name its labels
give it. Many web add-ons offer the same **Title** from a dozen; automatic mode judges each apart.
Never shown to people as a word of ours.
_Avoid_: mirror, host

**Subtitles** (legendas):
Text tracks for a video, coming from the file itself or from a subtitles **Add-on**.
_Avoid_: captions, CC

## Browsing

**Home** (Início):
The first page: the **Highlight**, **Continue watching**, the **Library** and a **Row** for each
**Catalog**.
_Avoid_: board, dashboard, main page

**Row** (fileira):
One horizontal strip on **Home**, made from a **Catalog** (or from **Continue watching** and the
**Library**); a person can hide rows.
_Avoid_: shelf, carousel, lane, line

**Top result** (melhor resultado):
The one **Title** a search shows above its **Rows** because it is most likely what the person
wants: two when a movie and a series answer equally well, none when nothing convinces.
_Avoid_: best match, featured, hero

**Highlight** (destaque):
The large artwork at the top of **Home**, which moves through **Titles** from the **Rows**.
_Avoid_: hero, banner

**Discover** (Descobrir):
The menu's entry to finding something new, with two halves: **For you** and **Explore**.
_Avoid_: recommendations, browse

**For you** (Para você):
The half of **Discover** that suggests **Titles** by the **Profile**'s **Taste**, each group with
its **Reason**.
_Avoid_: recommended, personalized feed

**Tonight** (Para hoje):
The screen that answers "what do I watch now?": how long there is and a **Mood**, and three
**Titles** that fit, each with its **Reason**. In the other languages: Para hoy, Pour ce soir, Für
heute.
_Avoid_: picker, wizard, roulette

**Mood** (vontade):
What somebody feels like watching in **Tonight** (a laugh, suspense, another world). A rule over
genres, not a genre.
_Avoid_: vibe, category, filter

**Explore** (Explorar):
The half of **Discover** for browsing each **Catalog** by genre, beyond what **Home** shows.
_Avoid_: discover (the whole), browse

**Taste** (gosto):
What a **Profile** tends to like (genres, people, period, kind, language), worked out on the
device from what it watched, saved, picked and refused. Never stored as such, never sent.
_Avoid_: preferences (those are settings), profile, algorithm

**Reason** (motivo):
The true fact of a **Profile**'s history that a suggestion is there for: "Because you finished
Dark".
_Avoid_: explanation, label

**Safe bet** (aposta certa):
The first answer of **Tonight**: of what fits, what is closest to the **Taste** and well rated.
_Avoid_: best match (that opens **For you**), top pick

**Best match** (melhor opção):
The one **Title** that opens **For you**. A search's first answer is its **Top result**.
_Avoid_: hero, featured, highlight

**Opinion** (opinião):
What a **Profile** said about a **Title** in **Discover**, by hand: **Not interested** (não tenho
interesse) or that it likes it (one of its **Picks**, escolhas).
_Avoid_: rating, vote, dislike

## Playing

**Automatic mode** (fontes: automática):
The default way of playing: Tutio gathers every **Source**, ranks them and starts the best,
moving on to the next by itself when one fails.
_Avoid_: autoplay (that is the next-episode countdown), autopick (only the code module's name)

**Look** (olhada no arquivo):
**Automatic mode** asking for the first bytes of a web **Source**'s file before choosing, to know
whether it plays and what it really is. Never shown to people as a word of ours.
_Avoid_: probe, health check, ping

**Manual mode** (fontes: manual):
Playing by choosing a **Source** from the list, grouped by **Add-on**.
_Avoid_: advanced mode

**Seamless Failover** (troca de fonte sem perder o ponto):
Another **Source** going on with the film from the same second when the one playing fails: found
while the film still plays, with the last picture on screen until the new one comes. By itself in
**Automatic mode**, offered in **Manual mode**.
_Avoid_: fallback, retry

**Smart Buffer** (buffer que acompanha a conexão):
How much of the film the player keeps loaded, and how much it waits for after a stop, following how
steady the connection is.
_Avoid_: cache, preloading

**Predictive Preloading** (próximo episódio pronto antes da hora):
The next episode's **Source** chosen, opened and its beginning loaded behind the episode that is about
to end, so it starts as soon as it is wanted. Only in **Automatic mode**.
_Avoid_: prefetch (that is its first step, gathering the sources), autoplay

**Decoder AutoTune** (decodificação ajustada ao aparelho):
Who decodes a film (graphics card or processor) and how it is drawn, found out on each **Device** for each
kind of film (codec, size, frames a second) by the frames it loses while it plays, and remembered there.
_Avoid_: benchmark, hardware acceleration (that is only one of its choices)

**Smart HDR** (HDR quando a tela mostra de verdade):
A film's HDR format told from the file, what each screen really does with HDR, and Windows' own HDR turned
on for the film when the screen **gains** from it and the person said it may.
_Avoid_: HDR mode, tone mapping (that is what happens when the screen doesn't gain)

**Frame Rate Matching** (a tela na taxa de quadros do vídeo):
In full screen, the screen at the film's own **rate** (or a multiple of it) instead of the person's **usual** one.
_Avoid_: refresh rate switching, sync to display (that is mpv changing the sound's speed, which Tutio doesn't do)

**Audio Normalizer** (volume equilibrado):
The sound mode "Even volume": action scenes and whispers closer to the volume of a normal conversation.
One of the four sound modes, with Original, Clearer voices and Night.
_Avoid_: normalize (the old switch, which now reads as Night), loudness levelling (between one film and
another, which Tutio doesn't measure)

**Playback Diagnostics** (diagnóstico da reprodução):
The player's technical panel: what plays, who decodes it and how it arrives, as the player measures it now.
_Avoid_: stats for nerds, debug info, Source health (that is how an add-on has been doing)

**Source history** (histórico das fontes):
What one **Device** has learned about how each **Add-on**'s **Sources** played there, fading
with time; it shapes the next ranking. It never leaves the device.
_Avoid_: stats, telemetry

**Source health** (saúde das fontes):
How each **Add-on** that gives **Sources** has been doing on one **Device** over the last 30 days: how
often and how fast it answered, what went wrong, how its **Sources** played. Shown on the Add-ons
page for a person to read; the ranking goes by the **Source history**, and all **Automatic mode**
takes from here is not to wait for an **Add-on** that is down. It never leaves the device.
_Avoid_: status, uptime, monitoring

## Watching history

**Progress** (progresso):
The position reached in one video, kept per **Profile** so playback resumes at that second.
_Avoid_: watch state, resume point, bookmark

**Finished** (terminado):
A video watched past the point where its credits usually start; finishing it adds a **Seen mark**.
_Avoid_: completed, done

**Seen mark** (visto, "Marcar como visto"):
A **Profile**'s record that a **Title** or **Episode** was watched, set by finishing it or by hand.
_Avoid_: watched flag, history, marcação

**Time watched** (tempo assistido):
How long each **Title** really played for a **Profile**, per day and part of the day: pauses,
stalls and skipped parts don't count, watching again does. In code, the viewing log.
_Avoid_: watch time, stats, retrospective (planned for December 2027; nothing in the app says so)

**Continue watching** (Continuar assistindo):
The **Row** of unfinished things, one card per **Title**: the **Episode** or movie touched last.
_Avoid_: recently watched, history, resume (that is the action that plays from the **Progress**)

**Watch history** (histórico):
What a **Profile** has watched, one line per **Title** by the last time it was played or marked as
seen: the **Progress** and the **Seen marks** seen together, not a record of its own. Taking a
title out erases both, and its **Time watched**. In the Library page and in the account page.
_Avoid_: activity, log. Not the **Source history**, which is about add-ons

**Next episode** (próximo episódio):
The **Episode** after the one just **Finished**, queued into **Continue watching** and offered
when the credits roll.
_Avoid_: up next, autoplay

**Library** (biblioteca):
The **Titles** a **Profile** chose to keep for later; **Home** shows it as "Your library".
_Avoid_: my list, watchlist, favorites, saved

**List** (lista):
A named set of **Titles** a **Profile** makes itself ("Weekend films"), besides the
**Library**; synced like it. Found in the Library page and filled from a title's page.
_Avoid_: collection, playlist, folder, custom list (in the interface)

**Followed series** (série acompanhada):
A series in a **Profile**'s **Library** or with **Progress** saved: the ones the **Calendar**
lists.
_Avoid_: subscription, favorite, tracked show

**Calendar** (calendário):
The page of the **Library** that lists the **Followed series**' **Episodes** of the last week and
the next month, day by day.
_Avoid_: schedule, agenda, upcoming

## Moving data

**Sync** (sincronização):
Copying **Profiles**, **Add-ons**, **Account settings**, **Library**, **Progress** and **Seen
marks** between a household's **Devices** through the **Account**. **Sources** and **Device
settings** never take part.
_Avoid_: backup, cloud save

**Import** (importar):
Bringing a person's **Profiles**, **Add-ons**, **Library**, **Progress** and **Seen marks** over
from Stremio or Nuvio, added to what is there. A list of titles (IMDb's CSV, or one shared from
another Tutio) brings **Library** titles only.
_Avoid_: migration, sync

**Backup** (backup):
A file with a **Device**'s **Profiles**, **Add-ons**, **Library**, **Progress**, **Seen marks**
and **Device settings**, restored by adding to what is there.
_Avoid_: export (alone), snapshot

**Connected service** (serviço conectado):
Trakt or SIMKL, connected by one **Profile** on one **Device** with a short code typed on the
service's site. What the profile watches goes there, and its history and **Progress** there come
back. Never part of **Sync** or a **Backup**.
_Avoid_: tracker (in the app's texts; the code says `trackers`), integration, scrobbler

**Update** (atualização):
A newer, signed build of Tutio that downloads quietly and installs when nobody is using the app.
_Avoid_: upgrade, patch, release (a release is what the project publishes)
