# Changelog

What changed for people using Tutio, newest first. Only the latest releases are here: every
version, with its files, is on [GitHub](https://github.com/marquezinii/tutio/releases). Version
numbers are stamped by CI when a release is published.

## Next release

- **Seamless Failover: a source that fails no longer ends the film.** Tutio notices it early, gets
  another one ready while you watch, and goes on from the same second with the picture still on
  screen. In manual mode it asks before changing.
- **Smart Buffer: fewer stops on a bad connection.** When the connection falters, Tutio loads further
  ahead, and after a stop it waits for enough not to stop again right away. On a good one nothing
  changes.
- **Predictive Preloading: the next episode starts at once.** Before this one ends, Tutio finds the next
  one's source, opens it and loads its beginning, once what you are watching has all it needs.
- **Decoder AutoTune: the best way to play on your computer.** If a film loses frames, Tutio finds out
  whether decoding or drawing it is too slow, changes that while it plays and remembers it. When nothing
  on the device keeps up, automatic mode goes on with a lighter source. Settings tell what it found.
- **Smart HDR: HDR when your screen really shows it.** The player says whether a film is in HDR10, HDR10+
  or Dolby Vision, and how your screen is showing it. If HDR is off in Windows and the screen is worth it,
  Tutio asks once, then turns it on for those films and off again when you leave. Automatic mode prefers
  HDR sources there, and a browser no longer gets Dolby Vision it would show in purple and green.
- **Frame Rate Matching: films without the jerks.** Turn it on in Settings, and in full screen your screen
  goes to the film's own rate, such as 24 Hz, when it takes it, and back when you leave. Windows only.
- **Audio Normalizer: no more reaching for the volume.** *Even volume*, a new sound mode, brings action
  scenes down and whispers up, closer to a normal conversation. It is in Settings and in the player's audio
  menu; a film plays as it was mixed until you choose it.
- **Playback Diagnostics: see why a film stutters.** Press I in the player, or open it from the speed menu:
  codec, size, decoder, dropped frames, connection and how much is loaded ahead, second by second, ready to
  copy into a bug report. Your source's address never appears in it.
- **Closing Tutio while a film opens no longer crashes it.** That crash also kept a waiting update from
  being installed.
- **See how your add-ons are doing.** On the Add-ons page, each one that gives sources says whether it is
  answering, how fast, what went wrong and how its sources played, with the last 30 days one by one. It
  all stays on your device, and automatic mode no longer waits for one that is down.
- **Automatic mode checks before it chooses.** Tutio looks at the start of the best files first, so it
  skips the ones that don't open, the ten-second notices and the "1080p" that isn't. Fewer failed
  tries before the film starts.
- **And it learns with you.** Which sources play well on each network and on this device, how heavy a
  film they take without stopping, and what you pick by hand. It all stays on the device, and **Forget
  what Tutio learned** in Settings erases it.
- **Simpler Settings.** Grouped by subject, in fewer and plainer words, with the technical part folded under
  *Advanced*. Cinema recordings are now left out by default when Tutio picks the source.
- **Kids profiles hold better.** Leaving one now asks for a grown-up, who types four numbers written out,
  or for the main profile's PIN when there is one. And a child only sees the settings that are its own.
- **The Android app is on pause.** It keeps working and can still be downloaded, but gets nothing new for
  now, only a fix for something serious. On a phone, [app.tutio.online](https://app.tutio.online) has
  everything above; torrents and some formats (HEVC, DTS) still need an app.

## December 27, 2026 (v1.1044243.2026)

**Tutio is now in beta.** It is ready for every day; bug reports are as welcome as ever.

### In short
- **Tutio in the browser**, at [app.tutio.online](https://app.tutio.online): nothing to install.
- **What to watch tonight?** Say how long you have and what you feel like, and get three titles.
- **For you**: suggestions from what each profile watches, each with its reason.
- **Watch plays, wherever you see it**, sooner and with a better first choice of source.
- **Skip intros, recaps and credits**, and sound modes for clearer voices or a quiet night.
- **PINs, kids profiles, lists of your own, watch history** and a new **My account** page.

### In the browser
- The same Tutio: your profiles, add-ons, library and where you stopped arrive when you sign in. It
  plays direct links in the formats the browser understands; torrents and some formats (HEVC, DTS)
  play in the app, and Tutio says so when a title has nothing else.
- It installs like an app, on computers and phones, opens at once even without internet, and
  updates by itself while you aren't using it.
- The film shows on the lock screen and in the system's media controls, with full screen and
  picture-in-picture in the player.
- Without an account, what you do stays only in that browser.

### Watching
- On Home's highlight, in For you and on the top search result, Watch starts a film at once; a series
  opens on its episodes.
- **Playing starts sooner.** Tutio looks for sources as soon as you open a title's page.
- **A better first choice.** Automatic mode reads many more add-ons' labels (Brazilian ones above
  all), learns which of an add-on's servers work for you, and chooses again among everything that
  arrived when a source fails.
- **A film that stops halfway doesn't leave you waiting**: after 30 seconds with nothing arriving,
  Tutio goes on from the same second with another source. Never while you're paused or offline, nor
  with a source you picked yourself.
- **When it won't play, Tutio says what is wrong**: no internet behind the Wi-Fi, add-ons that didn't
  answer, a full device. Losing the network waits and goes on instead of blaming every source.
- **Skip intro, recap and credits**, on films and series. The times come from the file's chapters
  and, on Windows and Android, from IntroDB and AniSkip, which are told which title and episode is
  playing; one switch in Settings › Video and sound turns both off.
- The next episode is offered as soon as the credits start, and Tutio says when there is a scene
  after them. The timeline shows the intro, the credits and the file's chapters.
- **Sound without distortion, and sound modes.** *Clearer voices* brings voices forward; *Night* brings
  whispers up and explosions down; *Original* leaves the film as it was mixed. Android can go up to
  130 % too.
- Windows: Dolby and DTS can go straight to a receiver or soundbar (Settings › Video and sound).
- **The right Portuguese.** Tutio tells a Brazilian dub from a European one, keeps the audio you pick
  in the next episode, and never starts on a commentary track.
- Subtitles and sound out of step can be shifted in tenths of a second.
- Android: picture-in-picture. Subtitles that arrive during the film no longer make it load again.
- The cast, with faces and characters, on the title's page and during the film.
- Live TV opens at the live point.
- Optional: connect a profile to SIMKL (Settings › Connected services), or show what you're watching on
  Discord (Windows). Nothing is sent until you switch it on. Trakt follows once it approves Tutio's
  app.

### Finding something to watch
- **What to watch tonight?** Three titles that fit your time and your mood, each with its reason and
  the time it would end. "Surprise me" picks one.
- **Discover starts with For you.** Never something already seen, started or saved; "Not
  interested" changes the page at once. Your taste is worked out on the device and stays there.
- **Search finds more.** The title you meant comes first, sequels by number, typing mistakes and
  accents forgiven, and titles from your library even without internet.
- A film's page shows its whole saga in order. Names in the cast open a page about the person.
- What you have seen has a small check on its poster, and can be hidden from Home and Explore.
- Library › Calendar: the episodes of your series from the last week and the next 30 days. A series
  with a new episode says so on its card.
- What an add-on gains after you installed it arrives by itself, and one that still has to be set up
  opens its settings page. Windows: "Install" buttons on add-on pages can open Tutio (off by default).

### Profiles, account and your data
- **My account, on the web**, at [tutio.online/account](https://tutio.online/account): each profile's name,
  picture, language, PIN and history; your email, password and devices; the family add-on lock; and
  deleting the account. The lock and "Delete account" are now only there.
- **PINs and kids profiles**, set on that page. A kids profile shows only titles rated for children
  where you live, can't change add-ons or profiles, and is left with the main profile's PIN.
- **Your language and subtitles go with you**: each profile has its own, on every device of the
  account. Until you choose one, Tutio follows the device's language.
- **Lists of your own**, up to 25 per profile, and importing an IMDb CSV or a list a friend shared.
- **Watch history and time watched**, per profile. Any title can be taken out on all your devices, and
  the time watched, kept only on your devices and in your account, can be switched off or erased.
- Signing in can take a code by email instead of the password, and so can a forgotten password.
- Sync: the place you stopped at reaches the other devices sooner and never goes back to an older one;
  add-ons keep their order everywhere, and what you removed stays removed.
- Signing out says when something hasn't reached your account yet, and leaves a safety copy on the
  device for 30 days.
- Importing or restoring says what was left out, and why, and never undoes newer progress.
- The first launch is a short guided setup: add-ons, a profile per person, and the account.

### Look and feel
- Home, title pages, the player and Settings are calmer and clearer, above all on phones, where
  Settings is now a list of sections.
- Tutio uses much less processor and memory while it sits open: on a test PC the idle home went from
  about 210 MB to about 145 MB, and minimized it uses almost no processor.
- Windows: the window opens where you left it; Ctrl + and Ctrl − change the size of everything, and F11
  is full screen in the player.
- Screen readers, the keyboard, reduced motion, contrast themes and enlarged text work throughout.

### Updates, security and privacy
- Windows: updates now reach whoever opens Tutio, goes straight to a film and closes it. The film
  always goes first.
- The [privacy policy](https://tutio.online/en/privacy) covers all that is new here and who gets what.
- A downloaded subtitle can no longer make Tutio open other files, nor an add-on hide a second request
  inside a source's headers. Torrent uploads are capped at 2 Mbit/s.
- Android: when the phone's WebView is too old, Tutio says so instead of showing a blank screen.

### Fixes
- Closing Tutio during an episode's credits no longer drops the series from Continue watching.
- A subtitle you pick, or turn off, is no longer replaced when others arrive.
- "Mark season as seen" leaves out the episodes that haven't aired yet, and can be undone.
- With sources picked by hand, a series' page offers the episode you're on, not the first one.
- On a nearly full disk, the next episode no longer fails because of the one just watched.
- Films from catalogs that use TMDB's ids find their sources.
- Restoring a backup no longer changes a kids profile's language.
- Windows: going back from the "Up next" card keeps the film playing, F5 during a film no longer leaves
  it playing out of sight, and one network error no longer cuts a torrent off from part of its peers.
- Many smaller fixes to playing, sync, search, translations and phone layouts.

## December 20, 2026 (v1.1035063.2026)

- Tutio updates itself silently in the background, on Windows and Android, and says in Settings what
  stops an update when something does.
- Trailers play inside Tutio, and the player has an Episodes button.
- Automatic mode picks better sources, gives debrid add-ons time to answer and goes on from where the
  film stopped when a connection drops.
- Home has Top 10 rows; title pages have "More like this".
- Android: you can watch during a call, and backups are saved to Downloads.
