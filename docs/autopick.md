# Automatic source choice

> **Resumo (pt-BR).** O modo automático junta as fontes de todos os add-ons, dá uma nota a cada
> uma e o player tenta em ordem, pulando sozinho o que falha. A rodada de 2026-12-19 corrigiu as
> falhas que mais estragavam uma noite: episódio errado, clipe "baixando…" de debrid contado
> como sucesso, dublagem em terceiro idioma, fonte morta tentada de novo a cada noite, add-on
> lento com a fonte boa cortada pela espera, histórico que nunca esquecia. Uma revisão
> independente (2026-12-20) achou mais nove problemas, todos corrigidos: clipe ainda creditado
> no Android, fonte debrid tratada como torrent, histórico que "rejuvenescia" a cada tentativa,
> maratona que derrubava a resolução, "dual"/"multi" valendo como dublagem, episódios em
> sequência mal lidos, fontes atrasadas perdidas por 10 minutos, um simulador mais bondoso que o
> app e, o maior, todo pedido de add-on cortado em 8 s, perdendo os add-ons debrid lentos. Num
> simulador que roda a versão anterior (congelada) e a atual sobre as mesmas 400 noites, com a
> verdade de cada fonte escondida das duas e os limites reais do app (8 s por pedido no antigo,
> torrents abandonados no tempo do player), a atual acerta **95,2 %** das noites contra **69,0 %**
> (e 57,0 % de "tocar a primeira fonte"); em 8 sementes, de 94 a 95 % contra 65,5 a 72 %.
> Noite a noite: 108 só a nova acerta, 3 só a antiga (dublagens sem nenhuma marca no rótulo, que
> nenhuma das duas vê). Os números valem para o mundo que o simulador supõe (abaixo); a prova no
> mundo real é assistir com os add-ons de verdade.
>
> **A rodada de 2026-12-24** mediu isso: 43 títulos nos add-ons de uma casa brasileira (links
> diretos, quase sem torrent nem debrid), com uma amostra das fontes aberta para comparar o rótulo
> com o vídeo. Três achados: rótulos brasileiros não eram lidos, um servidor quebrado derrubava o
> add-on inteiro, e o add-on mais lento ficava quase sempre de fora. Com a página do título aberta
> por alguns segundos, a mediana até a imagem caiu de 8 para 4 a 5 s (ver *Real add-ons*).
>
> **A rodada de 2026-12-29** abriu as fontes de 25 títulos e viu que metade das da web não toca, e
> que o rótulo mente sobre a imagem. Agora o Tutio **olha o começo do arquivo** das melhores fontes
> antes de escolher (no máximo 4 por título, nunca debrid), e os pontos dos torrents seguem quantos
> abrem de verdade. Nas mesmas noites, a primeira fonte tentada passou a tocar em 16 de 20, contra
> 9, e a mediana até a imagem caiu de 17,5 para 12,2 s (ver *Reading the file*).
>
> **No mesmo dia, o modo automático passou a aprender** o que toca melhor para cada pessoa, em cada
> aparelho e em cada rede, só com o que acontece ali: quem levou a culpa de uma falha (o servidor, a
> rede ou o formato), que peso de filme a rede e o servidor aguentam sem parar, e o que a pessoa
> escolhe à mão. Num simulador de temporadas inteiras, as noites boas foram de 64,2 % para 76,0 %, e
> fora de casa de 56,3 % para 71,1 %. São casas inventadas, com suposições nossas: falta ver em casas
> de verdade (ver *What it learns*).

## How it works

```
title page open (0.6 s) ─┐
play ─► gather (every addon at once) ─► rank ─► player tries the best link ──► picture
           │ once a source this device would │ score per link         │ a link fails, stalls,
           │ try is in: 1 s more if nothing  │ (labels + history)     │ or is a "downloading"
           │ could beat it, 2.5 s if it is   │                        │ clip: rank again
           │ worth playing, 6 s if weak,     │                        │ credited
           │ 12 s at most; until then every  │                        │ once it can't be a clip
           │ add-on (20 s per request)       │                        │
           │ meanwhile the files of the best │                        │
           │ few are looked at: dead? really │                        │
           │ 1080p? fast enough? (1.2 s more │                        │
           │ at most)                        │                        │
           ▼                                 ▼                        ▼
      cache (10 min, the next          History (store):          report ─► history
      episode prefetched; late         per addon and kind,       (addon+kind, link)
      answers join it)                 per link, faded
```

- `crates/tutio-core/src/autopick/`: `traits.rs` reads the labels (resolution, seeders, size,
  episode tags, debrid cache marks, release, formats), `servers.rs` which server behind the add-on
  a source comes from, `gather.rs` asks the add-ons (one gathering per title, shared by its page
  and the player), `mod.rs` scores and orders, `browser.rs` says which sources a browser plays (the web version).
  `looks.rs` decides which files are looked at and keeps to the budget, `check.rs` makes the
  request, `container.rs` reads the bytes (*Reading the file*). `learn.rs` turns each play into
  records of the server, the network, the format and the pace, and `habits.rs` the sources picked
  by hand into leanings (*What it learns*).
- `crates/tutio-core/src/sources.rs`: the gathering cache, the batch the player tries and the
  attempt reports; `crates/tutio-core/src/player_prefs.rs`: the person's preferences.
  `crates/tutio-shell/src/commands/sources.rs` (the apps) and `crates/tutio-web` (the browser)
  are the commands (`auto_sources`, `prefetch_sources`, `source_report`, `source_ran`) over them.
  Each app says which network it is on (`tutio_shell::Platform::network`).
- `crates/tutio-core/src/store/cache.rs`: the history (`source_stats` per add-on and kind of source,
  server, network, format and pace, `link_stats` per source, `source_habits` per profile, all faded
  with time). What a person reads on the Add-ons page is another record
  ([source-health.md](source-health.md)): the ranking doesn't use it, and the wait for the add-ons only to
  leave out one that is down.
- `packages/ui/src/routes/player/+page.svelte`: the attempts, timeouts and reports;
  `packages/ui/src/lib/player/attempt.ts`: when a source that showed its picture can be credited
  to its add-on (`pastClip`, `isPlaylist`); `packages/ui/src/lib/player/run.ts`: how often a source
  that plays stopped for data. Who takes over in the middle of a film, and when, is
  `packages/ui/src/lib/player/failover.ts` ([seamless-failover.md](seamless-failover.md)); when the next
  episode's source is chosen and opened ahead, `preload.ts`
  ([predictive-preloading.md](predictive-preloading.md)).

## What the 2026-12-19 round changed

| Failure | What a person saw | Now |
|---|---|---|
| A source naming another episode ranked first | The wrong episode played, as a success | Sources whose label names other episodes are never tried; a pack of other seasons goes last |
| Debrid add-ons answer an uncached file with a few seconds' clip | The clip "played", counted as a success, and the title ended | Cache marks read as each add-on writes them (the marks of five widely used source add-ons); a file under a minute (two for a long title) is a failure |
| No penalty for dubs in a third language | An English speaker got the Russian dub with the most seeders | A dub in another language counts −30 unless the original comes along (`multi`, `dual`, English, `German DL`) |
| A widely used torrent add-on marks every Portuguese release, Brazilian dubs included, with 🇵🇹 | The dub was missed for a pt-BR viewer | 🇵🇹 counts; the listening language follows the audio preference first |
| The wait for slow add-ons started at the first playable answer | A fast add-on with only a cam cut off a slower one with the film | A short wait (2.5 s) once a source worth playing arrived, up to 6 s otherwise |
| Each add-on had one record for all its sources | A debrid add-on whose torrents crawl had its instant direct sources ranked down | Records per add-on *and* kind of source |
| Records faded per attempt only | An add-on that failed a few times was never tried first again, so never recovered | Records fade with time (a month's half-life) |
| No memory of single sources | The torrent that failed last night was tried first again, for 40 s | Each source's record (three days' half-life) |
| The player gave up after the first 12 sources | "None worked" while the 13th would have | A second batch without the sources tried |
| A torrent with no peer waited out the whole minute | 75 s per dead torrent | 15 s without any peer once open |
| Nothing linked one episode to the next | The next episode could start from another release, language or size | `bingeGroup` and the same season pack win among sources alike |
| "1.2 TB" read as 1.2 GB | A whole-series pack passed a 20 GB limit | `TB`, `GiB`, `kB` read right |
| No device awareness | Dolby Vision without HDR10 in purple and green on a phone | 3D everywhere, and on phones AV1, DV-only and 10-bit HEVC, rank down |
| The screen didn't count (2027-01-01) | On an HDR screen, the plain version of a film came before the HDR one | 6 points for HDR where the screen shows it ([Smart HDR](smart-hdr.md)): between sources alike, less than a resolution. Elsewhere nothing changes |
| A duplicate kept whichever add-on answered first | A shared source inherited a flaky add-on's record | The best-scored copy is kept |

## What the independent review found (2026-12-20)

A review of the round above, by a reader who hadn't written it, found eight problems; checking
them turned up a ninth. All were confirmed in the code before being fixed.

| # | Problem | What a person saw | Now |
|---|---|---|---|
| 1 | On Android the first picture arrives before the file's length (sent once the player is ready, or never), and the player kept the previous source's length and position | A "downloading…" clip credited to its add-on, or a real play not credited | Each attempt starts from zero; the add-on is credited only once the source can't be a clip (length known and long enough, or it played longer than a clip could); a source that ends before that, or turns out short once the runtime arrives, is a clip |
| 2 | An add-on's record was multiplied by 0.9 per attempt on its raw counts, and its date reset | An add-on broken two months ago lost ground with a success; one that worked gained with a failure | Counts are faded to now first, as source records were |
| 3 | The player called any source with a torrent hash a torrent, the backend plays its web address | Debrid sources skipped when the torrent engine was down, given torrent timeouts, reported to the add-on's torrent record; a debrid copy left out because its P2P twin failed | One rule, the backend's; sources are matched by the key the player uses |
| 4 | The previous episode's release won by +12 even a step down in picture | Under "Best" a 1080p of the same release beat a 4K | The bonus goes only to sources at the best picture among those worth playing |
| 5 | Sources gathered in a short window were kept ten minutes as they were | Add-ons the window cut off were missing from the second batch and from any retry | They keep answering in the background (a failed one is asked once more) and join; the prefetch waits for everyone |
| 6 | "Dual" and "MULTi" gave the full own-language bonus | "Dual Audio / 🇬🇧 / 🇵🇹" ranked as a Spanish dub, a French MULTi as a German one | +6, and only without another language's marker |
| 7 | Runs of episodes and seasons read short | S01E01-E02-E03 and S01E01-S01E03 dropped as "other episodes" for E02/E03; "Season 1-3" ranked down for season 2; "German.DTS.DL" taken for a German dub | Runs read to their end, in five languages; German DL with a codec in between; a source naming another episode is dropped only when another names this one (else kept, last) |
| 8 | The simulator was kinder than the app | Torrent pictures after 70 s counted (the player gives up at 40 + 35 s); the last episode's release was made to work, and fast | Fixed, see *How it was measured* |
| 9 | Every add-on request gave up after 8 s | The 12 s window was never reached: debrid add-ons that check their cache first were lost every time, in the manual list too | A stream list gets 20 s; catalogs and title pages keep 8 s |

Hardening: at most 250 sources per add-on are scored, the spread across add-ons is linear (it was
quadratic; a test checks it gives the same order), labels with any emoji or unit never panic.

## Real add-ons (2026-12-24)

The simulator can't show whether its assumptions hold, so this round started from real answers:
43 titles (25 films, 18 episodes) asked of the six source add-ons of a Brazilian household, 1,606
sources, and about 300 of the web ones opened with ffprobe to compare the label with the file.
Almost all were direct web links; the simulated world is mostly torrents and debrid.

| What the real answers showed | Now |
|---|---|
| Labels no rule read: `T04·E21`, `👥 15`, `📦 ~1.75 GB`, `Full HD`, `1280×534`, `404p` | Read. The frame beats the badge (a "720p" was 1920 wide in 13 of 79). Add-ons echo the episode asked for as `T04·E21` next to the file's own name, so that form only speaks when the name says nothing |
| Web add-ons send a title from a dozen servers, which fail apart: one failed every time while its neighbours never did, and the add-on took the blame | Each server has its own record, starting from its add-on's (`servers.rs`: the names that tell a source from its neighbours, no list to keep). A server known to fail stops counting against the add-on |
| The slowest add-on always takes 6 s, and was nearly always cut off | The title's page asks as it opens; a play joins that gathering, and the waits count from when each answer came |
| A play pressed during a prefetch waited for the whole prefetch | Whoever joins has their own patience |
| "Full HD" was 720p in all four opened from one add-on | A word without pixels counts about as much as 720p, and never ends the wait early |
| Torrents hanging on one peer beat web links, once their peers were read | Below five peers each one missing costs; above a dozen, more only break ties, below a web link alike |
| The first list was followed to its end, whatever failed on the way | The best sources left are asked for again after every failure: what failed changes the order, and more add-ons have answered |

The same evenings before and after, on the links opened (time from play to the first data the
player can show; torrents weren't opened, so evenings that start with one have no time):

| quality asked | | median s | p90 s | first web source tried played | really 4K / 1080p / 720p |
|---|---|---|---|---|---|
| sharpest | before | 8.1 | 17.1 | 27 of 34 | 9 / 16 / 8 |
| | now, Watch pressed at once | 7.0 | 18.7 | 28 of 37 | 10 / 16 / 10 |
| | now, page open for 6 s | 3.9 | 16.0 | 28 of 35 | 10 / 16 / 8 |
| up to 1080p (default) | before | 7.9 | 18.8 | 25 of 32 | 2 / 20 / 8 |
| | now, Watch pressed at once | 6.9 | 16.6 | 24 of 34 | 2 / 19 / 10 |
| | now, page open for 6 s | 3.6 | 16.5 | 24 of 29 | 0 / 21 / 8 |

(Of the 43 titles, 9 to 14 start with a torrent, which isn't in these columns. "Before" is
approximate: the old order over everything, cut where the old wait would have ended.)

Playing them three nights over, learning as the player does (nights two and three counted): the
first source tried played on 80 of 86 evenings with one record per add-on and on 84 with one per
server; the slowest tenth took 11.1 and 7.3 s.

What this doesn't show: one household, one evening, a sample of the links, timed by ffprobe on a
PC and not by the players. `tests/autopick_live.rs` repeats the reading of the labels against
anybody's own add-ons (it prints no address).

## Reading the file (2026-12-29)

Labels promise; the file knows. This round recorded what the add-ons of the same Brazilian
household answered for 25 titles, opened the web sources with ffprobe and asked the swarms of the
torrents for their metadata.

| What the real sources showed | Now |
|---|---|
| About half of the web sources opened don't play: 403, 404, a web page, "Security error" sent as `video/mp4`, a server that never answers | The files of the best few are looked at before the choice: the request the player would make, dropped after 256 KB at most |
| One add-on answers a second request with a notice of ten seconds in place of the film, whatever the label says | A file that says it is under a minute is no film |
| One add-on's "1080p" was 720p in 42 of 52 | The file's own picture replaces the label's |
| A server gave 0.3 to 1.6 Mb/s for films that need 1 to 2.7 | Size over length says what the film needs; a slower server goes down |
| Torrents opened (metadata within 30 s) by seeders on the label: 14 of 74 with 1 to 4, 21 of 44 with 5 to 19, 12 of 20 with 20 to 49, 22 of 24 from 50 on, a third of those that name none | `swarm_points` follows that curve, and not a guess. A dead one costs half a minute |

**What a look reads** (`container.rs`): whether the bytes are a video at all (MP4, Matroska, HLS,
MPEG-TS, AVI and a few more), and from the header of the first three the length, the picture and the
audio languages. An MP4 whose header is at the end takes one more request, there. On the same
addresses it agreed with ffprobe on the length in 28 of 28 and knew the picture in 28 of 29. The
bytes come from strangers: every read is bounds checked, and a test feeds it 60,000 broken files.

**What it is worth** (`check_points`): a file seen to play gains up to 12 points, less its delay; a
dead one goes last and stays in the list, since a look is no player. The gain never makes up for a
step of the picture against a torrent or a debrid source, which can't be looked at: a web 1080p
that plays is still no 4K. Audio in the person's language counts for a source, and another one
never against it: rippers write anything there.

**When it waits** (`Sure`, `SourceCache::auto_batch`): the looks run while the add-ons are still
answering, so most cost nothing. After that the choice waits at most 1.2 s more, and only for a look
that could still change it: not with a single source, not when the server nearly always played here
(80 %), not when no rival could pass the best even if its label proved true. A file seen to be all
the person asked for ends every wait at once. While the player opens the first, the next ones are
looked at, so a failure already knows where to go.

**The budget is small on purpose** (`looks.rs`): only once somebody pressed play, one look at a time
per server, two in all, four a title, never at the server the player is on, none for ten minutes at
a server that said "too many requests". Never a source a debrid service may answer for: asking may
start a download on the person's account. Never in a browser, where a page can't read other sites'
files. What was seen of a file isn't stored: it holds three minutes, and twenty seconds when nobody
answered, which may have been this device's own network. Only whether its server answered, and how
fast, goes on that server's record (*What it learns*). None of it leaves the device.

> **A warning for whoever measures again.** One add-on took this round's few hundred requests in
> minutes for an attack and shut the household's address out. Record once, work offline, and ask real
> servers only what pressing play would. `tests/autopick_live.rs` does that for a few titles.

The same 25 evenings before and after, replayed offline from what was recorded (each evening
teaches the next; 5 of the 25 had nothing that plays, whatever the choice):

| quality asked | | first source tried plays | median s | failures per evening |
|---|---|---|---|---|
| sharpest | before | 9 of 20 | 17.5 | 1.08 |
| | torrents by the new curve alone | 12 of 20 | 13.1 | 0.88 |
| | now | 16 of 20 | 12.2 | 0.72 |
| | before, page open | 14 of 20 | 10.3 | 0.88 |
| | now, page open | 17 of 20 | 8.1 | 0.68 |
| up to 1080p (default) | before | 12 of 20 | 17.5 | 1.08 |
| | now | 16 of 20 | 12.6 | 0.80 |

With one more add-on, which nearly always plays and mislabels most of its files, the first source
played on 21 of 25 evenings before and after; pictures below their label went from 15 to 3 and the
slowest tenth from 19.0 to 13.9 s.

Small numbers, to be read as such: one household, one evening, and the weights were chosen on these
same 25 titles. The simulator is the second opinion. In its usual world, where 80 % of the web
sources play, looking changes nothing much (95.0 % good against 95.2 %, 1.43 attempts against 1.49,
5.9 s against 5.7); where half are dead, as here, the first source plays on 73.8 % of the evenings
against 67.4 % and attempts fall from 1.80 to 1.60 at about the same median (6.9 s against 6.7). It
also caught two faults the recorded evenings had no case for: a cinema recording seen to play ended
the wait as "all that was asked", and a web 1080p seen to play passed a healthy 4K torrent.

**Tried and left out:**

| Idea | What it measured |
|---|---|
| SIMD or assembly in the ranking | A choice costs 1 to 2 ms of processor against 2 to 8 s of network: nobody could tell. Reading each label once was enough (32 → 19 µs per source) |
| More public trackers for every torrent | The same torrents opened with and without them |
| Asking a tracker for live peer counts before choosing | Hardly better than the label at telling which opens (AUC 0.82 against 0.81), nothing gained once files are looked at (16 against 17 evenings), and it tells a tracker what the person considered |
| Looking while the title's page is merely open | Requests for films nobody plays, at servers that shut people out |
| Three looks at once, or six and more a title | No better than two and four |
| Waiting less than 1.2 s, or more | At 0.8 s and below fewer first sources play; up to 2.5 s about the same |

## What it learns (2026-12-29)

Until this round a device kept one count of plays and failures per add-on, per server behind it and
per source. A failure on a hotel's Wi-Fi made an add-on worse at home, a phone that can't show a
format blamed whoever sent it, a film that stopped every few minutes counted as a success, and
somebody who picked small files by hand every night was offered the big one again.

| What is learned | From what | Kept by | In the ranking |
|---|---|---|---|
| What plays **on each network** | A play or a failure there | Network and add-on (or server) | Up to about 40 points down; also in how likely it plays, which decides the waits |
| Which **formats** this device shows (AV1, 10-bit HEVC, Dolby Vision alone, 4K) | A picture, or none; one nothing on the device keeps up with ([Decoder AutoTune](decoder-autotune.md)) counts once, and three times when the film before it was too heavy too | Device | Starts where the fixed points of a phone were, and moves with what happens |
| How **heavy a film** the network and the server keep up with | Stops for data while it played; a server seen in a look to be too slow for the file | Network and server, by steps of twice the data | 40 points for each, a certainty lost or gained |
| Whether a **server** works, without playing it | Files looked at and never played | Server | As a failure, for half; one that opens only takes back what failed before |
| What this **person** likes better | A source picked by hand, against the one automatic mode would have played | Profile | 14 points at most between two sources, about a step of picture; nothing for one that fails |

**Sharing the blame** (`learn.rs` `start_lessons`). A source shows its picture when its server works
*and* the network lets it through *and* the device decodes it. When it plays, all of them did. When
it doesn't, only one had to fail, and each takes the share of the failure that its record so far
makes likely: `(1 − holds) / (1 − all of them hold)`. The network's share goes on the add-on's
record *on that network*. Where an add-on that plays elsewhere never played, all its failures have
one reason, so each says half as much of the add-on itself as the one before (`news`): twenty in a
row at a hotel cost it less than a tenth of its chance at home (0.89 → 0.83 or so), where before they
halved it. Where it did play, a failure counts whole. A player that says it couldn't decode the file
clears the server and the network at once.

**What a look says** (`look_lessons`). A file that opens may still never play (a playlist whose
pieces are refused), and a server that starts fast may stop later. So a look that goes well only
takes back what failed before, up to what an unknown source is worth: it makes no add-on trusted and
no network fast. One that goes badly counts, for half a play.

**The pace** (`run_lessons`). How often the film stopped is counted while it plays: not before the
picture, after a jump, in pause, without internet, nor when the film was going faster than 1×. Twice
or more, for long enough to notice, is "didn't keep up"; three minutes nearly without a stop is "kept
up". A network that keeps up with a heavy film keeps up with a lighter one, and one that doesn't
with a light one won't with a heavier, so each evening teaches of more than its own film. A film left
on another network than it started on teaches nothing: on which of them it stopped, nobody knows.

**The habits** (`habits.rs`). Each pick by hand is one comparison between two sources (their
picture, how big they are for it, torrent or not, the add-on, the person's own language) and moves a
small Bayesian logistic regression kept per profile. It says how unsure it is: a first pick, that may have had any reason, is worth less than a
step of picture. Nothing is learned when both agree, or when the pick doesn't play, and a source that
comes back after the internet did is still one pick. What somebody likes gains less when it plays
less than half of the time here, and nothing under a third.

**Without evidence every one of these is worth exactly 0**: a new device, network or profile ranks
as it did before, and the 400 evenings below come out the same (95.0 % good). Records halve in 30
days without news, habits in 90; a network unseen for 400 days is forgotten.

**Where it stays.** On the device: never synced, never in a backup. A network goes by a hash of what
the system calls it (Windows' id of the network; on Android the router's addresses, since its name
would need the location permission; mobile data is one network), never by its name or its address.
Two routers with the same address and nothing else to tell them apart are one network to Tutio, and
somebody with the database in hand could check a usual router address against the hash.
A browser doesn't say which network it is on, so there the network part of it all is left out.
**Forget what Tutio learned** in Settings erases everything, and leaving the account does too.

### What it is worth

`crates/tutio-core/tests/autopick_season/` makes up 150 households (45 % on phones, away from home
on 40 % of the evenings, and the computers on 5 %; two to five add-ons, whose servers break and mend; three networks, that let through
less or more; on 15 % of the web servers what is dead opens to a look all the same; a taste of their
own in 60 %) and lets each watch 60 evenings with the real ranking and
the real lessons. A good evening: the first source tried plays, never stops for data, and nobody
would rather have had another that was there.

| evenings 11 to 60 | good | first source plays | stops for data | would rather have another |
|---|---|---|---|---|
| as before | 64.2 % | 90.0 % | 9.9 % | 31.9 % |
| **everything** | **76.0 %** | **92.0 %** | **3.9 %** | **21.2 %** |
| without the networks | 74.4 % | 91.7 % | 4.3 % | 23.8 % |
| without the formats | 75.4 % | 91.3 % | 3.9 % | 21.3 % |
| without the pace | 70.8 % | 92.0 % | 9.7 % | 21.8 % |
| without the looks | 74.5 % | 91.3 % | 4.5 % | 22.4 % |
| without the habits | 69.0 % | 91.9 % | 3.9 % | 32.6 % |
| *away from home*, as before | 56.3 % | 84.1 % | 19.1 % | 26.2 % |
| *away from home*, **everything** | **71.1 %** | **87.0 %** | **8.9 %** | **15.9 %** |
| *away from home*, without the networks | 67.9 % | 86.7 % | 11.1 % | 18.8 % |

In the first ten evenings good ones already go from 62.6 % to 66.3 %. Five other sets of 150
households agree: from between 63.4 and 68.2 % to between 76.5 and 79.1 %, and away from home from
between 55.5 and 60.7 % to between 71.7 and 74.8 %.

Most of it is the pace and the habits. Telling networks apart is worth a point and a half on
the whole, and three away from home; so are the looks, and two there.

**What this can't show.** Every number about these households is an assumption of ours: how many
servers break, how fast networks are, that 60 % of people have a taste and pick by hand on four
evenings in ten when they aren't given it. Somebody who never picks by hand gains nothing from the
habits. The weights were chosen on households of this same world. What it does show is that each
part learns what it should from what the player really tells it, and that together they don't get in
each other's way.

**Tried and left out:**

| Idea | What it measured |
|---|---|
| Watching for a server that suddenly changed (Bayesian change detection) | Nothing over counting each older play a tenth less, which was there |
| One record per network for all torrents, and one for all web sources | Nothing over the record by add-on |
| The pace of the slower of the two (network, server) instead of both added | Fewer good evenings |
| Points only against a pace, never for it | Up to 2 points more stops away from home |
| Looks that go well counted like plays, and make a network fast | No more good evenings (75.5 %), the first source plays less often (91.4 %), and an add-on whose files open and never play came to be trusted |
| Habits worth up to 14 points on each source, so 28 between two | One more good evening in a hundred, but a habit outweighed two steps of picture |
| Habits twice as quick to form | One more good evening in a hundred, but a single pick outweighed a step of picture |

## Limits of the architecture

What the design can't do, fixed or not:

1. **Everything rests on free-text labels.** The Stremio protocol has no field for resolution,
   language, cache status or episode; every add-on writes them its own way. The parser follows the
   formats in the add-ons' source code, but an add-on that says nothing can't be read. One that
   lies about a web file's picture, or whether it plays, is caught by a look at it. *Mitigated* on
   the web; *remains* for torrents, debrid sources, the episode and the audio (the evaluation's
   harsher world measures what it costs).
2. **Hand-tuned weights.** The score is a sum of points chosen by judgement, checked against the
   evaluation below. A weight that interacts badly with another is only caught by a scenario.
   *Mitigated*: the evaluation is a regression gate (see *Running it*), and the torrents' points
   follow how many real ones opened.
3. **Serial attempts with long timeouts.** One source at a time, 25–40 s to connect and 20–35 s more for a first picture
   before giving up on a silent one. *Mitigated* (no-peer give-up, source memory, clip detection); hedged starts are
   the next step (below).
4. **A torrent's health is only known after its metadata.** The engine exposes no statistics
   while it looks for the metadata, so a torrent with no peer at all still costs the 40 s
   connection timeout. *Mitigated*: the points of a torrent with few seeders say how rarely those
   open. *Remains* once it is tried.
5. **"A picture appeared" is nearly the only success signal.** A source that plays the wrong audio
   without saying so still counts as a success here. *Mitigated* for clips, for a film that keeps
   stopping (its pace is learned, see *What it learns*), and for the person watching: a film that stands still moves automatic mode on to the next source,
   from the same second (R-PLAY-14, R-PLAY-23). *Remains* for the audio.
6. **One window for the whole gathering.** The first choice never sees what comes after the
   window. *Mitigated*: the title's page starts the gathering before play is pressed (as the
   credits do for the next episode), the wait is short once nothing could beat what is there, and
   late answers are in the choice made after a failure. The window only opens once a source
   this device would try is in (before that every add-on is waited for, each request up to
   20 s, about 33 s when one fails late and its second try hangs), and a choice with nothing
   left waits for the add-ons still asking. One that is down holds nobody back who has something to
   play ([source-health.md](source-health.md)).
7. **Local history only.** By design (the product never tracks anyone): each device learns
   alone, from a few attempts a week. Records fade so a bad week doesn't stick. *Mitigated*: each
   attempt now teaches of everything the source depended on, and files looked at teach as well.

## Alternatives compared

| Approach | For | Against | Verdict |
|---|---|---|---|
| Play the first source (Nuvio's "first source", Stremio's order) | Nothing to tune | Measured below: 57 % good evenings | Rejected |
| Hard tiers (filter, then sort by a fixed tuple) | Easy to explain | No trade-offs: a cached 720p can't beat an uncached 4K unless the tuple says so, and every new signal reshuffles the tuple | Rejected; the hard filters it would keep (wrong episode, size, words) are filters already |
| **Weighted score over parsed traits (kept)** | Trade-offs between signals; each one explainable and testable | Weights by judgement | Kept, with an evaluation gate |
| Learned ranker (regression or boosted trees) | Weights from data | Needs labelled outcomes from many people: central telemetry, which the product rules out; one device's data is too thin | Not for the whole ranking. Its small parts that one device can learn do learn (*What it learns*), around the same weighted score |
| Multi-armed bandit per add-on (Thompson sampling) | Principled exploration | Exploring means picking sources expected to fail, in front of someone who pressed play | Rejected; time fading gives a recovered add-on its chance, and looks at files explore without anybody waiting |
| Try several sources at once (race) | Lower tail time | Measured below: more connections (with debrid, each one can start a download on the person's account) and worse picks (first picture wins) | Rejected |
| **Hedged start** (the next source joins after N s without a picture) | Most of the race's tail gain, few extra connections | The engine must pre-open a second source | **Recommended next step** |
| User rules (Nuvio's regex mode) | Power users | Configuration; Tutio is automatic by default | Only the existing exclude words |

## How it was measured

`crates/tutio-core/tests/autopick_eval/` plays the same evenings with each strategy:

- **v1**: the choice as it shipped before this round, frozen verbatim in `v1.rs` (with the
  player and gathering of the time);
- **v2 ranking only**: today's ranking with the old gathering and player (the ranking's share);
- **v2**: everything as it is now;
- **first source**: no ranking, add-ons and sources in their own order, the same way on after a failure.

Each source carries a hidden truth (`world.rs`): what happens when it is played (picture after
n ms, error, a torrent with no metadata or no peers, a stall, a debrid clip), whether it is the
right episode, the right language, a fine picture. The simulator gathers inside each
strategy's window, orders the sources, tries them with the player's timeouts and reports what the
person ended up watching and when. Strategies see only labels and history, never the truth.

Two sets of evenings:

- **16 regression scenarios**, one per failure above plus controls, written with labels as the
  add-ons write them;
- **a generated corpus**: 400 evenings drawn from a seeded model (`Model` in `world.rs`):
  viewers (40 % pt-BR, 25 % en, 15 % es, 10 % fr, 10 % de; 35 % on phones), one to five add-ons
  (a P2P torrent add-on, torrent add-ons with a debrid service, a plain web add-on), each with its
  answer time, health today and history, and 3–30 sources each. Every probability is a named
  field of `Model`.

**The yardstick changed on 2026-12-20** (finding 8 above): every add-on request now gives up at
the timeout the app really had (8 s before this round; v2's stream lists get 20 s), a torrent's
time to picture is split into opening (40 s allowed) and first picture (35 s more), as the
player's watchdogs are, and the previous episode's release is as healthy as any other source
(only a season pack, sharing the torrent, starts faster). The corpus draws the same evenings.
With today's ranking unchanged, the new yardstick alone moved v2 from 92.8 % to 91.2 % good, v1
from 71.2 % to 69.0 %, first source from 59.2 % to 57.0 %: the earlier tables flattered every
strategy a little. The fixes of 2026-12-20 were then measured one by one on it: the weak
language markers 91.2 → 91.5 %, the binge bonus at the best picture only (resolution as asked
88.0 → 88.3 %, good unchanged), the 20 s stream timeout 91.5 → 93.0 % (nothing played 5.5 →
4.0 %, p90 16.7 → 18.4 s: slow add-ons are now worth their wait). The parsing fixes and late
answers change no evening of the corpus (its labels have no runs; second batches are rare and
it doesn't model retries or prefetches): unit tests cover them.

**Two waits changed on 2026-12-24.** The window no longer closes while there is nothing this
device would try (a torrent with torrents off or in a browser, or no answer at all by 12 s), and
a batch that runs out waits for the add-ons still asking, short batches included. The first rule
moved v2 from 93.0 % to 95.0 % good (nothing played 4.0 → 2.0 %; p90 18.4 → 21.9 s and attempts
1.48 → 1.51: evenings that ended in "no sources" now play, later); the second changes no evening
of the corpus. Browser gathering and the second try of a failed add-on aren't modelled: the
tests in `tests/autopick_gather.rs` cover them.

**The player and the waits changed later on 2026-12-24** (see *Real add-ons*), and the simulator
with them: today's strategy waits by what each answer is worth, asks again after every failure (24
tries at most), and can start with the title's page open. The new weights and waits together moved
v2 from 6.2 to 5.7 s (median) and from 21.9 to 18.9 s (p90) at the same share of good evenings; the
page open for 6 s takes them to 3.6 and 14.4 s. Servers behind an add-on aren't modelled.

**A second reading of all this on 2026-12-24** found nine more faults, each now with a test: since
the player asks again after every failure, an add-on that was down took every try (what was tried
of an add-on now makes room for the others, `rank_left`); "Legendado PT-BR" and lists of subtitles
counted as the sound's language; a 4K torrent of 20 to 40 GB lost to a web 1080p though the
sharpest was asked for; aggregator labels (`☁⚡`, `🚀 FHD`, `❌ Not Ready`, `📅 3d`) and Portuguese
runs (`T04E01-E24`, `1 a 5ª Temporada`) were misread; a picture's name passed for a server's. The
corpus knows none of these labels: it moves by the wider spread and the size rule alone (p90 18.9 →
18.5 s, good unchanged), and two regression evenings hold the first and the third.

**What this can and can't show.** The truth model encodes assumptions: that a cache mark means
what the add-on says, that more seeders mean a healthier torrent, that a viewer wants their own
language or the original. Under those assumptions the evaluation measures whether each strategy
uses the signals well, and catches regressions. It can't show that the assumptions hold for real
add-ons tonight: that takes watching with real add-ons on a real device. To keep it honest, the
corpus includes noise no strategy can see (untagged foreign dubs, untagged wrong episodes,
unmarked uncached sources, stale seeders, histories that no longer match), the harsher world
raises it, and the losses are listed evening by evening.

### Results

Regression scenarios (verdict, resolution, dub, time to picture):

| scenario | first source | v1 | v2 ranking only | v2 |
|---|---|---|---|---|
| control: healthy torrents (en) | good 2160p (9.9 s) | good 1080p (4.9 s) | good 1080p (4.9 s) | good 1080p (4.9 s) |
| control: all cached (pt-BR) | good 1080p (3.2 s) | good 1080p (3.2 s) | good 1080p (3.2 s) | good 1080p (3.2 s) |
| pt-BR dub flagged 🇵🇹 by a torrent add-on | good 1080p (5.0 s) | good 1080p (5.0 s) | good 1080p dub (6.0 s) | good 1080p dub (6.0 s) |
| foreign dubs on top (en) | foreign dub (4.4 s) | foreign dub (4.4 s) | good 1080p (6.9 s) | good 1080p (6.9 s) |
| wrong episode on top (en) | wrong episode (3.9 s) | wrong episode (3.9 s) | good 1080p (5.9 s) | good 1080p (5.9 s) |
| uncached debrid first (en, best) | "downloading" clip (3.2 s) | "downloading" clip (3.2 s) | good 2160p (3.7 s) | good 2160p (3.7 s) |
| fast cam, slow good add-on (en) | bad picture (4.7 s) | bad picture (4.7 s) | bad picture (4.7 s) | good 1080p (6.8 s) |
| dead source from last night (en) | good 1080p (46.2 s) | good 1080p (46.2 s) | good 1080p (5.9 s) | good 1080p (5.9 s) |
| old failures, works now (en) | good 1080p (2.9 s) | good 720p (3.4 s) | good 1080p (2.9 s) | good 1080p (3.9 s) |
| torrents drag direct sources (en) | good 1080p (3.1 s) | good 1080p (7.4 s) | good 1080p (3.1 s) | good 1080p (3.1 s) |
| binge: same release next (pt-BR) | foreign dub (4.9 s) | foreign dub (4.9 s) | good 1080p (3.4 s) | good 1080p (3.4 s) |
| stale seeders, no peers (en) | good 1080p (88.5 s) | good 1080p (88.5 s) | good 1080p (88.5 s) | good 1080p (50.5 s) |
| 1.2 TB pack under a 20 GB limit (en) | good 1080p (57.2 s) | good 1080p (57.2 s) | good 1080p (6.9 s) | good 1080p (6.9 s) |
| Dolby Vision only on a phone (en, best) | bad picture (3.6 s) | bad picture (3.6 s) | good 2160p (3.6 s) | good 2160p (3.6 s) |
| twelve dead, then one (en) | nothing played (22.1 s) | nothing played (22.1 s) | nothing played (22.1 s) | good 720p (21.6 s) |
| an add-on down with 26 links, another works (en) | nothing played (22.2 s) | good 720p (6.5 s) | good 720p (8.3 s) | good 720p (6.5 s) |
| 4K torrent beside a web 1080p (en, best) | good 2160p (7.9 s) | good 2160p (7.9 s) | good 2160p (7.9 s) | good 2160p (7.9 s) |
| audio preference over app language | good 1080p (4.9 s) | good 1080p (4.9 s) | good 1080p dub (5.4 s) | good 1080p dub (5.4 s) |

Generated corpus (400 evenings, seed 20261219):

| strategy | good | wrong episode | foreign dub | "downloading" clip | bad picture | nothing played | median s to good picture | p90 s | attempts per evening | resolution as asked | own-language dub when one existed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| first source | 57.0% | 2.8% | 10.0% | 18.5% | 6.2% | 5.5% | 8.5 | 56.3 | 1.66 | 37.7% | 24.8% |
| v1 | 69.0% | 2.8% | 7.8% | 14.5% | 1.2% | 4.8% | 6.7 | 25.6 | 1.35 | 89.5% | 85.0% |
| v2 ranking only | 90.2% | 0.2% | 2.0% | 2.5% | 0.2% | 4.8% | 5.8 | 14.1 | 1.36 | 89.2% | 82.7% |
| v2 | 95.0% | 0.2% | 2.2% | 0.0% | 0.5% | 2.0% | 5.9 | 16.4 | 1.43 | 89.0% | 83.5% |

(A third table, *Half of the web sources dead*, is quoted under *Reading the file*.)

The last two columns are over each strategy's own good evenings, which differ (v2's include
harder ones). Evening by evening, the fair comparison: good with both **273**, only with v2
**107**, only with v1 **3**. Over the 273: the resolution asked for v1 244 / v2 242, an
own-language dub v1 157 / v2 166, v2 faster on 120 evenings and slower on 66 (looking at a file
that would have played anyway costs a little).

Where each evening went (v1's verdict in rows, v2's in columns):

| v1 \ v2 | good | wrong episode | foreign dub | "downloading" clip | bad picture | nothing played |
|---|---|---|---|---|---|---|
| good | 273 | 0 | 3 | 0 | 0 | 0 |
| wrong episode | 11 | 0 | 0 | 0 | 0 | 0 |
| foreign dub | 27 | 0 | 4 | 0 | 0 | 0 |
| "downloading" clip | 52 | 1 | 2 | 0 | 0 | 3 |
| bad picture | 3 | 0 | 0 | 0 | 2 | 0 |
| nothing played | 14 | 0 | 0 | 0 | 0 | 5 |

The three evenings v1 got right and v2 didn't are foreign dubs with no mark in the label (noise
no strategy can see; v1 dodged them by chance). v2's three "nothing played" from a v1 clip were
evenings where v1 "played" a debrid clip and nothing else worked. Of the fourteen the other way,
six came with the 20 s stream timeout (v2's "nothing played" fell by exactly six evenings in the
step where only the timeout changed: add-ons answering after 8 s, which v1 never heard) and eight
with the wait of 2026-12-24 (add-ons answering after the 12 s limit, with nothing else there).

Other seeds (good evenings; evenings good only with v2 / only with v1):

| seed | first source | v1 | v2 ranking only | v2 | only v2 / only v1 |
|---|---|---|---|---|---|
| 1 | 55.5% | 67.2% | 88.5% | 94.0% | 114 / 7 |
| 2 | 57.2% | 72.2% | 90.2% | 94.0% | 91 / 4 |
| 3 | 53.8% | 65.5% | 89.8% | 93.8% | 117 / 4 |
| 4 | 58.5% | 67.8% | 89.2% | 93.0% | 107 / 6 |
| 5 | 55.5% | 68.2% | 91.2% | 94.2% | 107 / 3 |
| 6 | 56.0% | 65.5% | 88.0% | 94.5% | 120 / 4 |
| 7 | 54.8% | 67.2% | 92.5% | 94.5% | 112 / 3 |
| 8 | 52.2% | 70.8% | 90.5% | 94.2% | 99 / 5 |

A harsher world (`Model::harsh`: 60 % of uncached debrid sources unmarked, 8 % of sources the wrong
episode with no tag, 12 % foreign dubs with no tag, 40 % stale seeders, 60 % of histories out of
date): v2 83.0 %, v1 61.3 %, first source 48.0 %; evening by evening 101 only with v2, 14 only with
v1. The gain shrinks as labels say less, and stays.

Alternatives not built, same corpus:

| approach | good | median s to good picture | p90 s | sources opened per evening |
|---|---|---|---|---|
| v2, one source at a time | 95.0% | 5.9 | 16.4 | 1.43 |
| v2, labels alone, no file looked at first | 95.2% | 5.7 | 16.4 | 1.49 |
| v2, the title's page open for 3 s (built) | 95.0% | 3.9 | 15.3 | 1.45 |
| v2, the title's page open for 6 s (built) | 95.0% | 3.7 | 13.0 | 1.45 |
| v2, 2 sources at once | 93.2% | 5.2 | 10.3 | 2.26 |
| v2, 3 sources at once | 92.5% | 4.8 | 9.6 | 3.18 |
| v2, the next source joins after 4 s without a picture | 95.0% | 5.7 | 12.4 | 1.60 |
| v2, the next source joins after 8 s without a picture | 95.0% | 5.7 | 13.4 | 1.46 |

Hedging and racing are measured without looking at files first, so their yardstick is "labels
alone". The hedged start at 4 s cuts the slowest tenth from 16.4 s to 12.4 s and opens 7 % more
sources, for one good evening in 400; racing two sources cuts more, but loses eight and opens half
again as many.

Browser evenings (Tutio in the browser, 2026-12-21): the batch keeps only sources
`autopick::browser_playable` passes (no torrents, only https to a named host on the internet,
no header proxies, no codec the browser lacks), measured on the same corpus. Since 2027-01-01 a
source in Dolby Vision alone counts as a codec too: a plain browser plays 51.3% of the sources
instead of 53.6%, and not one evening less:

| browser | evenings with a source it plays | with one that plays well | sources it plays |
|---|---|---|---|
| plain (H.264, AAC) | 94.2% | 90.8% | 51.3% |
| HEVC, AV1, Dolby audio | 94.5% | 92.8% | 82.5% |

The model's evenings carry many debrid web links, so these shares say what happens *if* a
person's add-ons answer like that; someone whose add-ons send only torrents has no evening in a
browser at all (the player then says so and points to the apps). Labels that don't name a codec
pass, so a source can still fail in the `<video>`: the player moves on to the next, as with any
broken source.

## Running it

```
cargo test -p tutio-core --test autopick_eval -- --nocapture
```

prints the regression and corpus tables and fails when v2 does worse than v1 (good evenings,
losses evening by evening, wrong episodes, foreign dubs, bad pictures, clips, the resolution
asked for, the dub, the median wait) or drops below the floors measured on 2026-12-19 (90 %
good, at most 1 % wrong episodes; they still hold on the stricter yardstick of 2026-12-20) or,
for browser evenings, on 2026-12-21 (88 % good on a plain browser). A third corpus, where half of
the web sources are dead, fails when looking at the files first stops saving attempts. A fourth, where every
evening has one silent add-on more, fails when knowing that it is down stops saving the wait (its table is in
[source-health.md](source-health.md)). The diagnostics run with `--ignored` (add `--release`, they
are slow in debug builds):

- `other_seeds_agree`, `a_harsher_world_still_prefers_v2`, `alternatives`, `transitions`;
- `where_v2_loses` lists the evenings v1 got right and v2 didn't;
- `EVAL_SHOW=9,34 … show_evenings` prints both rankings of those evenings, scores and truth.

When a change moves the numbers on purpose, update the tables here and, if it raises them, the
floors in `main.rs`. Never edit `v1.rs`: it is the baseline.

```
cargo test --release -p tutio-core --test autopick_season -- --ignored --nocapture
```

prints the tables of *What it learns* (under a minute). The regular run plays 36 households and
fails when what is learned stops paying: 8 points more good evenings, 5 more away from home, no
more failures, and fewer stops and wishes for another source.

## Next steps

1. **Watching with it**: the looks were measured on recorded evenings and tested against local
   servers, not lived with. What to watch for: a server that dislikes the extra request. The same
   goes for what it learns, measured only on made-up households: whether the picks of a real one
   move the choice the way they meant.
2. **Hedged start**: when the source being tried shows nothing after 4 s, open the next one
   alongside (the torrent engine fetching its metadata, or a range request on a web source) and
   play whichever shows a picture first, preferring the better-ranked one when both arrive
   within a second or two (the likely cause of the evening it loses in the simulator).
3. **Real-world check, the rest**: 2026-12-24 covered web add-ons in Portuguese from a PC. Still
   to do: a phone, a torrent add-on with and without a debrid service, and English
   (`tests/autopick_live.rs`, then watching).
4. **Torrent health before metadata**: expose peer counts while the engine looks for metadata,
   so a dead torrent is dropped in seconds, not 40.
