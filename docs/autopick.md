# Automatic source choice

> **Resumo (pt-BR).** O modo automático junta os links de todos os add-ons, dá uma nota a cada
> um e o player tenta em ordem, pulando sozinho o que falha. A rodada de 2026-12-19 corrigiu as
> falhas que mais estragavam uma noite: episódio errado, clipe "baixando…" de debrid contado
> como sucesso, dublagem em terceiro idioma, link morto tentado de novo a cada noite, add-on
> lento com o link bom cortado pela espera, histórico que nunca esquecia. Num simulador que
> roda a versão anterior (congelada) e a atual sobre as mesmas 400 noites, com a verdade de
> cada link escondida dos dois, a atual acerta **92,8 %** das noites contra **71,2 %** (e
> 59,2 % de "tocar o primeiro link"); em 8 sementes, de 92 a 94 % contra 68 a 73 %. Noite a
> noite: 90 só a nova acerta, 4 só a antiga (dublagens sem nenhuma marca no rótulo, que
> nenhuma das duas vê). Os números valem para o mundo que o simulador supõe (abaixo); a prova
> no mundo real é assistir com os add-ons de verdade.

## How it works

```
play ─► gather (every addon at once) ─► rank ─► player tries links in order ─► picture
           │ waits 2.5 s after a link        │ score per link         │ a link fails, stalls,
           │ worth playing, 6 s after a      │ (labels + history)     │ or is a "downloading"
           │ weak one, 12 s at most          │                        │ clip: next one
           ▼                                 ▼                        ▼
      cache (10 min, the next          History (store):          report ─► history
      episode prefetched)              per addon and kind,       (addon+kind, link)
                                       per link, faded
```

- `crates/tutio-core/src/autopick/`: `traits.rs` reads the labels (resolution, seeders, size,
  episode tags, debrid cache marks, release, formats), `gather.rs` asks the addons, `mod.rs`
  scores and orders.
- `crates/tutio-shell/src/commands/sources.rs`: the commands (`auto_sources`,
  `prefetch_sources`, `source_report`), the person's preferences, the gathering cache.
- `crates/tutio-core/src/store/cache.rs`: the history (`source_stats` per addon and kind of link,
  `link_stats` per link, both faded with time).
- `packages/ui/src/routes/player/+page.svelte`: the attempts, timeouts and reports.

## What the 2026-12-19 round changed

| Failure | What a person saw | Now |
|---|---|---|
| A link naming another episode ranked first | The wrong episode played, as a success | Links whose label names other episodes are never tried; a pack of other seasons goes last |
| Debrid addons answer an uncached file with a few seconds' clip | The clip "played", counted as a success, and the title ended | Cache marks read as each addon writes them (Torrentio, Jackettio, Comet, MediaFusion, StremThru); a file under a minute (two for a long title) is a failure |
| No penalty for dubs in a third language | An English speaker got the Russian dub with the most seeders | A dub in another language counts −30 unless the original comes along (`multi`, `dual`, English, `German DL`) |
| Torrentio marks every Portuguese release, Brazilian dubs included, with 🇵🇹 | The dub was missed for a pt-BR viewer | 🇵🇹 counts; the listening language follows the audio preference first |
| The wait for slow addons started at the first playable answer | A fast addon with only a cam cut off a slower one with the film | A short wait (2.5 s) once a link worth playing arrived, up to 6 s otherwise |
| Each addon had one record for all its links | A debrid addon whose torrents crawl had its instant direct links ranked down | Records per addon *and* kind of link |
| Records faded per attempt only | An addon that failed a few times was never tried first again, so never recovered | Records fade with time (a month's half-life) |
| No memory of single links | The torrent that failed last night was tried first again, for 40 s | Each link's record (three days' half-life) |
| The player gave up after the first 12 links | "None worked" while the 13th would have | A second batch without the links tried |
| A torrent with no peer waited out the whole minute | 75 s per dead torrent | 15 s without any peer once open |
| Nothing linked one episode to the next | The next episode could start from another release, language or size | `bingeGroup` and the same season pack win among links alike |
| "1.2 TB" read as 1.2 GB | A whole-series pack passed a 20 GB limit | `TB`, `GiB`, `kB` read right |
| No device awareness | Dolby Vision without HDR10 in purple and green on a phone | 3D everywhere, and on phones AV1, DV-only and 10-bit HEVC, rank down |
| A duplicate kept whichever addon answered first | A shared link inherited a flaky addon's record | The best-scored copy is kept |

Hardening: at most 250 links per addon are scored, the spread across addons is linear (it was
quadratic; a test checks it gives the same order), labels with any emoji or unit never panic.

## Limits of the architecture

What the design can't do, fixed or not:

1. **Everything rests on free-text labels.** The Stremio protocol has no field for resolution,
   language, cache status or episode; every addon writes them its own way. The parser follows the
   formats in the addons' source code, but an addon that says nothing can't be read, and one that
   lies can't be caught. *Remains* (the evaluation's harsher world measures what it costs).
2. **Hand-tuned weights.** The score is a sum of points chosen by judgement, checked against the
   evaluation below. A weight that interacts badly with another is only caught by a scenario.
   *Mitigated*: the evaluation is a regression gate (see *Running it*).
3. **Serial attempts with long timeouts.** One link at a time, 20–40 s before giving up on a
   silent one. *Mitigated* (no-peer give-up, link memory, clip detection); hedged starts are
   the next step (below).
4. **A torrent's health is only known after its metadata.** The engine exposes no statistics
   while it looks for the metadata, so a torrent with no peer at all still costs the 40 s
   connection timeout. *Remains*.
5. **"A picture appeared" is the only success signal.** A link that stalls an hour in, or plays
   the wrong audio without saying so, still counts as a success. *Mitigated* for clips; stalls
   mid-film don't switch links. *Remains*.
6. **One window for the whole gathering.** Playback can't start on the first good link while
   slower addons are still answering. *Mitigated* by the two-level wait and the prefetch of the
   next episode.
7. **Local history only.** By design (the product never tracks anyone): each device learns
   alone, from a few attempts a week. Records fade so a bad week doesn't stick.

## Alternatives compared

| Approach | For | Against | Verdict |
|---|---|---|---|
| Play the first link (Nuvio's "first source", Stremio's order) | Nothing to tune | Measured below: 59 % good evenings | Rejected |
| Hard tiers (filter, then sort by a fixed tuple) | Easy to explain | No trade-offs: a cached 720p can't beat an uncached 4K unless the tuple says so, and every new signal reshuffles the tuple | Rejected; the hard filters it would keep (wrong episode, size, words) are filters already |
| **Weighted score over parsed traits (kept)** | Trade-offs between signals; each one explainable and testable | Weights by judgement | Kept, with an evaluation gate |
| Learned ranker (regression or boosted trees) | Weights from data | Needs labelled outcomes from many people: central telemetry, which the product rules out; one device's data is too thin | Not now. Local online learning is what the history already does |
| Multi-armed bandit per addon (Thompson sampling) | Principled exploration | Exploring means picking links expected to fail, in front of someone who pressed play | Rejected; time fading gives a recovered addon its chance instead |
| Try several links at once (race) | Lower tail time | Measured below: more connections (with debrid, each one can start a download on the person's account) and worse picks (first picture wins) | Rejected |
| **Hedged start** (the next link joins after N s without a picture) | Most of the race's tail gain, few extra connections | The engine must pre-open a second link | **Recommended next step** |
| User rules (Nuvio's regex mode) | Power users | Configuration; Tutio is automatic by default | Only the existing exclude words |

## How it was measured

`crates/tutio-core/tests/autopick_eval/` plays the same evenings with each strategy:

- **v1**: the choice as it shipped before this round, frozen verbatim in `v1.rs` (with the
  player and gathering of the time);
- **v2 ranking only**: today's ranking with the old gathering and player (the ranking's share);
- **v2**: everything as it is now;
- **first link**: no ranking, addons and links in their own order, same fallback.

Each link carries a hidden truth (`world.rs`): what happens when it is played (picture after
n ms, error, a torrent with no metadata or no peers, a stall, a debrid clip), whether it is the
right episode, the right language, a fine picture. The simulator gathers inside each
strategy's window, orders the links, tries them with the player's timeouts and reports what the
person ended up watching and when. Strategies see only labels and history, never the truth.

Two sets of evenings:

- **16 regression scenarios**, one per failure above plus controls, written with labels as the
  addons write them;
- **a generated corpus**: 400 evenings drawn from a seeded model (`Model` in `world.rs`):
  viewers (40 % pt-BR, 25 % en, 15 % es, 10 % fr, 10 % de; 35 % on phones), one to five addons
  (Torrentio P2P, Torrentio/Comet/MediaFusion with debrid, a plain web addon), each with its
  answer time, health today and history, and 3–30 links each. Every probability is a named
  field of `Model`.

**What this can and can't show.** The truth model encodes assumptions: that a cache mark means
what the addon says, that more seeders mean a healthier torrent, that a viewer wants their own
language or the original. Under those assumptions the evaluation measures whether each strategy
uses the signals well, and catches regressions. It can't show that the assumptions hold for real
addons tonight: that takes watching with real addons on a real device. To keep it honest, the
corpus includes noise no strategy can see (untagged foreign dubs, untagged wrong episodes,
unmarked uncached links, stale seeders, histories that no longer match), the harsher world
raises it, and the losses are listed evening by evening.

### Results

Regression scenarios (verdict, resolution, dub, time to picture):

| scenario | first link | v1 | v2 ranking only | v2 |
|---|---|---|---|---|
| control: healthy torrents (en) | good 2160p (9.9 s) | good 1080p (4.9 s) | good 1080p (4.9 s) | good 1080p (4.9 s) |
| control: all cached (pt-BR) | good 1080p (3.2 s) | good 1080p (3.2 s) | good 1080p (3.2 s) | good 1080p (3.2 s) |
| pt-BR dub flagged 🇵🇹 by Torrentio | good 1080p (5.0 s) | good 1080p (5.0 s) | good 1080p dub (6.0 s) | good 1080p dub (6.0 s) |
| foreign dubs on top (en) | foreign dub (4.4 s) | foreign dub (4.4 s) | good 1080p (6.9 s) | good 1080p (6.9 s) |
| wrong episode on top (en) | wrong episode (3.9 s) | wrong episode (3.9 s) | good 1080p (5.9 s) | good 1080p (5.9 s) |
| uncached debrid first (en, best) | "downloading" clip (3.2 s) | "downloading" clip (3.2 s) | good 2160p (3.7 s) | good 2160p (3.7 s) |
| fast cam, slow good addon (en) | bad picture (4.7 s) | bad picture (4.7 s) | bad picture (4.7 s) | good 1080p (5.8 s) |
| dead link from last night (en) | good 1080p (46.2 s) | good 1080p (46.2 s) | good 1080p (5.9 s) | good 1080p (5.9 s) |
| old failures, works now (en) | good 1080p (2.9 s) | good 720p (3.4 s) | good 1080p (2.9 s) | good 1080p (2.9 s) |
| torrents drag direct links (en) | good 1080p (3.1 s) | good 1080p (7.4 s) | good 1080p (3.1 s) | good 1080p (3.1 s) |
| binge: same release next (pt-BR) | foreign dub (4.9 s) | foreign dub (4.9 s) | good 1080p (3.4 s) | good 1080p (3.4 s) |
| stale seeders, no peers (en) | good 1080p (88.5 s) | good 1080p (88.5 s) | good 1080p (88.5 s) | good 1080p (50.5 s) |
| 1.2 TB pack under a 20 GB limit (en) | good 1080p (57.2 s) | good 1080p (57.2 s) | good 1080p (6.9 s) | good 1080p (6.9 s) |
| Dolby Vision only on a phone (en, best) | bad picture (3.6 s) | bad picture (3.6 s) | good 2160p (3.6 s) | good 2160p (3.6 s) |
| twelve dead, then one (en) | nothing played (22.1 s) | nothing played (22.1 s) | nothing played (22.1 s) | good 720p (24.4 s) |
| audio preference over app language | good 1080p (4.9 s) | good 1080p (4.9 s) | good 1080p dub (5.4 s) | good 1080p dub (5.4 s) |

Generated corpus (400 evenings, seed 20261219):

| strategy | good | wrong episode | foreign dub | "downloading" clip | bad picture | nothing played | median s to good picture | p90 s | attempts per evening | resolution as asked | own-language dub when one existed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| first link | 59.2% | 2.5% | 10.2% | 18.0% | 6.2% | 3.8% | 8.3 | 58.2 | 1.67 | 38.4% | 24.5% |
| v1 | 71.2% | 2.8% | 8.0% | 13.5% | 1.2% | 3.2% | 6.7 | 25.5 | 1.37 | 89.5% | 85.3% |
| v2 ranking only | 91.2% | 0.5% | 2.5% | 2.2% | 0.2% | 3.2% | 5.9 | 17.9 | 1.38 | 88.2% | 82.2% |
| v2 | 92.8% | 0.5% | 2.5% | 0.0% | 0.2% | 4.0% | 5.9 | 17.4 | 1.47 | 87.6% | 81.7% |

The last two columns are over each strategy's own good evenings, which differ (v2's include
harder ones). Evening by evening, the fair comparison: good with both **281**, only with v2
**90**, only with v1 **4**. Over the 281: the resolution asked for v1 251 / v2 249, an
own-language dub v1 159 / v2 163, v2 faster on 83 evenings and slower on 46.

Where each evening went (v1's verdict in rows, v2's in columns):

| v1 \ v2 | good | wrong episode | foreign dub | "downloading" clip | bad picture | nothing played |
|---|---|---|---|---|---|---|
| good | 281 | 0 | 4 | 0 | 0 | 0 |
| wrong episode | 10 | 1 | 0 | 0 | 0 | 0 |
| foreign dub | 28 | 0 | 4 | 0 | 0 | 0 |
| "downloading" clip | 49 | 1 | 1 | 0 | 0 | 3 |
| bad picture | 3 | 0 | 1 | 0 | 1 | 0 |
| nothing played | 0 | 0 | 0 | 0 | 0 | 13 |

The four evenings v1 got right and v2 didn't are foreign dubs with no mark in the label (noise
no strategy can see; v1 dodged them by chance). v2's three extra "nothing played" were evenings
where v1 "played" a debrid clip and nothing else worked.

Other seeds (good evenings; evenings good only with v2 / only with v1):

| seed | first link | v1 | v2 ranking only | v2 | only v2 / only v1 |
|---|---|---|---|---|---|
| 1 | 59.5% | 70.5% | 92.2% | 93.5% | 96 / 4 |
| 2 | 58.2% | 73.0% | 92.8% | 94.2% | 87 / 2 |
| 3 | 56.2% | 68.0% | 91.0% | 93.2% | 104 / 3 |
| 4 | 58.8% | 68.2% | 90.2% | 92.2% | 102 / 6 |
| 5 | 56.2% | 69.5% | 92.2% | 92.2% | 93 / 2 |
| 6 | 58.0% | 68.0% | 90.5% | 92.5% | 102 / 4 |
| 7 | 56.0% | 68.5% | 93.5% | 93.8% | 103 / 2 |
| 8 | 52.0% | 71.8% | 92.8% | 93.2% | 87 / 1 |

A harsher world (`Model::harsh`: 60 % of uncached debrid links unmarked, 8 % of links the wrong
episode with no tag, 12 % foreign dubs with no tag, 40 % stale seeders, 60 % of histories out of
date): v2 82.0 %, v1 63.2 %, first link 48.8 %; evening by evening 88 only with v2, 13 only with
v1. The gain shrinks as labels say less, and stays.

Alternatives not built, same corpus:

| approach | good | median s to good picture | p90 s | links opened per evening |
|---|---|---|---|---|
| v2, one link at a time | 92.8% | 5.9 | 17.4 | 1.47 |
| v2, 2 links at once | 91.8% | 5.4 | 10.0 | 2.23 |
| v2, 3 links at once | 91.0% | 5.1 | 9.2 | 3.12 |
| v2, the next link joins after 4 s without a picture | 92.8% | 5.9 | 12.4 | 1.59 |
| v2, the next link joins after 8 s without a picture | 92.8% | 5.9 | 14.2 | 1.46 |

The hedged start at 4 s keeps every good evening, cuts the slowest tenth from 17.4 s to 12.4 s
and opens 8 % more links; racing two links cuts more but picks worse links and opens half again
as many.

## Running it

```
cargo test -p tutio-core --test autopick_eval -- --nocapture
```

prints the regression and corpus tables and fails when v2 does worse than v1 (good evenings,
losses evening by evening, wrong episodes, foreign dubs, bad pictures, clips, the resolution
asked for, the dub, the median wait) or drops below the floors measured on 2026-12-19 (90 %
good, at most 1 % wrong episodes). The diagnostics run with `--ignored` (add `--release`, they
are slow in debug builds):

- `other_seeds_agree`, `a_harsher_world_still_prefers_v2`, `alternatives`, `transitions`;
- `where_v2_loses` lists the evenings v1 got right and v2 didn't;
- `EVAL_SHOW=9,34 … show_evenings` prints both rankings of those evenings, scores and truth.

When a change moves the numbers on purpose, update the tables here and, if it raises them, the
floors in `main.rs`. Never edit `v1.rs`: it is the baseline.

## Next steps

1. **Hedged start**: when the link being tried shows nothing after 4 s, open the next one
   alongside (the torrent engine fetching its metadata, or a range request on a web link) and
   play whichever shows a picture first.
2. **Real-world check**: watch a few series episodes and films on a phone with real addons
   (Torrentio with and without debrid), Settings → Playback in Portuguese and in English.
3. **Torrent health before metadata**: expose peer counts while the engine looks for metadata,
   so a dead torrent is dropped in seconds, not 40.
4. **Stalls mid-film**: switch link (resuming at the same second) when one stops for good.
