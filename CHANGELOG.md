# Changelog

What changed for people using Tutio, newest first. Version numbers are stamped by CI when a
release is published; each GitHub release also lists every commit.

## December 2026 (next release)

**Tutio is now in beta.** It is ready for every day; bug reports are as welcome as ever.

### Updates
- Tutio now updates itself silently in the background: no cards or pop-ups about a new
  version where it can install by itself. On Windows the new version installs when you close
  the app; on Android it installs while Tutio is in the background and you aren't watching
  anything, including after you close it by swiping it away from recent apps.
- Android: updates are looked up at tutio.online and on GitHub, and the newer of the two wins,
  so neither being down stops an update.
- Android: an update no longer restarts Tutio while you're away on something Tutio sent you to
  (a link, the backup file picker, your email for a sign-up code, Android's install
  permission), nor a second after you come back and leave again.
- Android: "Install now" works right after an update downloads, instead of doing nothing until
  it was set up. A download that isn't the announced version, or a copy of Tutio signed
  differently, is set aside with an explanation instead of failing over and over.
- Android: Settings explains what stops an update: a full phone, Samsung's Auto Blocker, a copy
  from somewhere else, or Android's developer verification. On Xiaomi phones that refuse silent
  installs, the Install button now asks the system the ordinary way.
- Android: an update download cut short (Wi-Fi gone, the app closed) picks up where it stopped
  instead of starting over; nothing downloads while you're watching; and an update that was
  ready still shows in Settings after a restart, even offline.
- Android: if the system won't let Tutio install by itself (Android 7–11, or the "install
  unknown apps" switch is off), a small dot on Settings shows an update is waiting, and
  Settings › Updates has the button. Updates download only on Wi-Fi unless you check by hand.
- Android: when an update needs your tap, a quiet notification says so the first time you leave
  Tutio (once more a few days later), and after a few days a small notice on the home page
  offers it too. Tapping either installs it; afterwards Tutio opens again by itself (Android 7
  to 9) or with one more tap on a notification (Android 10 and newer). On Android 13 and newer
  Tutio asks whether it may send notifications, only when an update is waiting for you.
- Android: updates hold up better. A phone without room for the download is told so instead of
  being filled up; a broken download isn't fetched again and again; a newer version that turns
  out bad no longer throws away the one already waiting; and "Install now" during a download
  says to wait a moment. Settings names more cases: a phone whose Android is too old for the
  new version, and phones where parental controls or a work profile forbid installing apps.
- Android: a tap on an old update notification never closes the video you're watching, and the
  notification goes away once you're back in Tutio. Updates that keep failing on their own are
  offered to you instead of waiting a day. On Android 7–11, leaving Android's install
  confirmation and tapping Install again brings it back instead of a screen that does nothing.
- Android 7: Tutio no longer closes as soon as it opens.
- A failed install is retried and shown in Settings instead of failing silently; updates never
  install while the computer shuts down.
- Opening Tutio again on Windows brings the open window forward instead of starting a second
  copy.
- Windows: updates no longer leave a copy of the installer (about 45 MB) in the temporary folder
  each time; the ones already there are cleaned up. A new version doesn't download on a metered
  connection (a phone's hotspot), unless you check for updates. An
  install that keeps failing stops retrying at every close after three tries, and Settings
  offers "Restart and update" instead. Installing a newer version by hand no longer shows "the
  last update didn't install", and neither does reopening Tutio while an update is still
  installing.
- Windows: an update download cut short (Wi-Fi gone, Tutio closed, the laptop asleep) picks up
  where it stopped instead of starting over. A disk without room for it is told so in Settings
  instead of failing over and over, and a broken release isn't downloaded again and again.
- Windows: an update no longer half-installs when another program (a virus scan, a backup)
  holds one of Tutio's files open: it waits for the file, and if it stays in use, the update
  stops before changing anything and is tried again the next time you close Tutio.
- Windows: updates now reach whoever opens Tutio, goes straight to a film and closes it. Tutio
  looks for a new version two seconds after opening, downloads it while you watch (the film
  always goes first: the download waits whenever the video has little saved up), and when you
  close halfway through, the window goes away and the rest finishes without it, for up to three
  minutes. An update that was ready the last two times you opened Tutio and found no moment to
  install goes in before the window, once; one left half in place repairs itself.

### In the browser
- **Tutio in the browser, at app.tutio.online.** The same Tutio with nothing to install: your
  profiles, add-ons, library and where you stopped arrive when you sign in. It plays direct links
  in the formats the browser understands; torrents and some formats (HEVC, DTS) play in the app.
- On a phone, or in a narrow window, it uses the phone layout, with the bar at the bottom. The
  player has full screen and picture-in-picture, and Settings shows only what works there.
- Skipping ahead no longer sends the film back to the start: if a source breaks on the jump, the
  next one starts where you went; one that can't skip says so and keeps playing.
- **It installs like an app** (Settings › App and updates, or the suggestion on Home): an icon and a
  window of its own, on computers and phones. On an iPhone, an iPad or in Safari, Tutio shows the
  steps in the browser's own menu.
- **It opens at once, even without internet**: after the first visit the program stays in the
  browser. Offline, your library and the lists already seen are there, a note says you're offline,
  and rows, posters, a title's page or the film that stopped come back by themselves with the
  internet.
- New versions come in by themselves while you aren't using Tutio, never during a film. Settings
  shows when one is ready.
- The film's name and poster show on the lock screen and in the system's media controls, where
  the media keys, headphones and the next episode button work.
- A title that doesn't open says why in plain words and has a "Try again" button.
- It opens with Tutio's mark while the program downloads, and says so when that takes too long.
- Subtitles are as large as in the apps, stay above the controls and no longer show codes such
  as {\an8}. The ones inside an HLS film are in the menu, off until you pick them.
- More HLS sources play, and a dub named only in the source's title no longer starts with
  subtitles in the same language.
- When a title's sources play only in the apps, the list and the player say so. An add-on address
  that can't work in a browser says why, and "See all" links no longer show an add-on's address.
- If Tutio doesn't finish loading, it says to check the connection and offers to reload.
- Settings says that without an account what you do stays only in that browser.

### Watching
- **Watch plays, wherever you see it.** On Home's highlight, in For you and on the top search result,
  Watch on a film now starts it at once, as Tonight already did; a series opens on its episodes.
  The title or its logo opens the page, and so do "Details" on Home and the card under a mouse in
  Continue watching.
- The player's list of subtitles opens at the one that is on, says which is which when several have
  the same name, and keeps the timing in sight. Picking an audio leaves the list open, so the
  subtitles can change too.
- In the player, the name of the source in use is now the way to another one, away from the full
  screen button; the volume bar shows its number and stops at 100% before going louder; on a phone,
  a tap on a paused film hides the controls.
- When a source fails, Tutio says it is trying another until the picture comes, and what is likeliest
  to help comes first. In manual mode the next episode waits for you to choose its source.
- **Playing starts sooner.** In automatic mode Tutio looks for sources as soon as you open a
  title's page, so pressing Watch finds them ready, with your slowest add-on heard too.
- **A better first choice.** Automatic mode reads many more add-ons' labels (Brazilian ones
  above all), learns which of an add-on's servers work for you instead of blaming the whole add-on, and
  after a failure chooses again among everything that has arrived, so an add-on that is down can't
  use up every try. Subtitles in your language no longer pass for a dub, and torrents with almost
  nobody sharing no longer go ahead of a direct source.
- **A film that stops halfway doesn't leave you waiting.** When a source sends nothing for
  30 seconds, Tutio moves on to another one from the same second. It never does while you're
  paused or offline, nor with a source you picked yourself.
- **When it won't play, Tutio says what is wrong.** On a Wi-Fi with no internet behind it (a hotel's
  login page, a dead line) it waits and goes on by itself, instead of running through every
  source and blaming them all. Add-ons that didn't answer are no longer reported as "no source":
  you can try again on the spot. A device short of space is told so.
- A film that had been playing well and loses its connection goes back to the same source, where it
  stopped, before any other is tried. The screen after a failure has a Try again button.
- "Pick a source myself" starts with what the title's page already found, without asking those
  add-ons twice.
- **The right Portuguese.** Many files carry a Brazilian and a European dub under the same code:
  Tutio now reads the track's name too and plays yours. An audio track you pick by hand is kept
  when the source changes and in the next episode, and a director's commentary or an audio
  description only plays if you choose it.
- Android: subtitles that arrive while the film is playing no longer make it load again. Those
  that come with the source follow the same choices as the subtitle add-ons'.
- **Sound without distortion, and sound modes.** A surround film on two speakers no longer
  distorts in loud scenes, nor does a volume above 100 %, which Android now has too (up to
  130 %). *Clearer voices* brings voices forward and holds back music and effects; *Night*
  brings whispers up and explosions down. *Original* leaves the film as it was mixed. Choose in
  the player, next to the audio tracks, or in Settings › Video and sound; "Even out the volume" became
  Night. In the browser the modes work with the sources that allow it.
- Windows: Dolby and DTS can go straight to a receiver or soundbar that decodes them (Settings
  › Video and sound, off by default). A device that refuses them gets the sound decoded, and Tutio
  says so.
- The cast, with faces and characters, on the title's page and during the film: a button at the
  top of the player opens it, guests of the episode first, and choosing someone shows who they
  are without closing the film. Nothing opens by itself, since a character's name can give the
  story away. Needs "Titles and posters in your language" on.
- A title's page has a Trailer button: the trailer plays right there, inside Tutio, on Windows
  and Android (Back closes it). It comes dubbed or subtitled in your language when TMDB has one,
  and titles whose add-on has no trailer now get one too (with "Titles and posters in your
  language" on). If YouTube won't play one inside the app, the next trailer plays instead.
- While a series plays, an Episodes button in the player lists its seasons and episodes, so
  you can go back one or skip ahead without leaving the video. The episode playing is marked,
  the ones you've seen have a check, and one you had started picks up where you left it.
- The player's controls are quieter: icons that show their name on hover, audio and subtitles
  in one panel, and the volume opening out of the speaker. Until the picture starts, the
  title's artwork stands in with what is happening and a way to choose another source. A click
  outside an open menu only closes it instead of pausing the film.
- Automatic mode picks better sources: it never plays a link labelled as another episode when
  one for this episode exists, prefers copies your debrid service already has, prefers your
  language (and the original over a dub in a third language), keeps the next episode on the
  release the last one played from, and ranks down formats your phone plays badly.
- Debrid add-ons that take a while to check their cache (Comet, MediaFusion, AIOStreams) now
  get 20 seconds to answer instead of 8, and an answer that arrives late is kept for the next
  try instead of being lost.
- A debrid service's few-seconds "downloading…" clip no longer counts as the film: Tutio tries
  the next source, and the clip's position never replaces where you had stopped. A torrent with
  no peers at all is skipped after 15 seconds instead of a minute, and when a full round of
  sources fails, automatic mode tries once more with the ones it hadn't.
- Android: you can watch during a phone or WhatsApp call. A ringing call pauses the film (it
  resumes if you decline); during the call, press play and it plays with sound, through the
  call's speaker or headset. Use headphones so the other person doesn't hear the film.
- Continue watching keeps a series after you finish an episode, even with auto-play off, and
  shows titles you watch again after marking them seen. A device with a wrong clock no longer
  hides your current episode.
- A connection that drops mid-film tries another source from where it stopped instead of
  ending the title or skipping to the next episode.
- Subtitles out of step with the picture? The audio and subtitles panel now shifts them earlier
  or later in tenths of a second (Z and X on a keyboard), and on Windows the sound too. The
  setting is for the file playing: another source starts back in sync.
- Android: picture-in-picture. Leave Tutio while a film plays (or tap the new button in the
  player) and it keeps going in a small window over your other apps, with its own play/pause.
  Closing the small window pauses the film, and calls still pause it as before.
- **Skip intro, recap and credits, on films and ordinary series too.** A button appears while
  one plays (S on a keyboard). The times come from the file's own chapters and, on Windows and
  Android, from two communities: IntroDB and, for anime, AniSkip. Asking them tells them which
  title and episode is playing; one switch in Settings › Video and sound turns both off. They
  only skip by themselves when Tutio is sure of the times.
- The next episode is offered as soon as the credits start, without a countdown, and playing it
  counts the current one as finished. Tutio also says when there is a scene after the credits,
  and one press takes you to it.
- The player's timeline shows the intro, the recap, the credits, a scene after them and the
  file's chapters, and names the place under the pointer.
- Resuming a title can no longer leave a black screen with no other source tried.
- The next episode starts where you left it if you had started it before.
- Live channels no longer fill Continue watching; "Clear" now clears all of it.
- Subtitles: a subtitle that fails to download no longer stops the video (Android); "Legendado
  PT-BR" releases keep their subtitles on.
- Android: the Back button closes an open player menu or the "Up next" card before leaving the
  film; live channels that fall behind jump back to live.
- Windows: Settings › Video and sound can show what you're watching on Discord ("Watching" with the
  title, the episode and the time watched), through the Discord app on the same computer.
  Off until you switch it on, for that computer only, never from a kids profile, and gone when
  you pause or leave the player.
- Settings › Connected services: connect a profile to SIMKL with a short code typed on
  its site. What the profile watches goes there (when it starts, pauses and stops, and what
  you mark as seen), and what you watched there comes back: seen episodes and films join
  yours, and where you stopped shows in Continue watching. Nothing is sent until you connect;
  unmarking here never deletes anything there; a service being down never gets in the way of
  playing (what didn't go is sent later). A very long history comes in newest first, only up
  to what your account can still sync; Settings says how much stayed on the service. Per
  profile and per device, never from a kids profile. Trakt follows in a later version, once it
  approves Tutio's app.
- Windows: the keyboard's media keys, a headset's buttons and Windows' media panel control the
  film, with its title and episode.
- Android: a headset's buttons and media keys play, pause and seek; the small window has back
  and forward buttons.
- Android: the screen no longer turns off while a source is being found, which left the next
  episode paused. The brightness you set by swiping stays for the next episode, and pulling down
  the status bar no longer changes brightness or volume.
- **Subtitles in your language come first, and sooner.** They show as soon as they download,
  without waiting for the others; one from an add-on takes over when the film only has other
  languages, unless you picked a track yourself; and picking "Portuguese" once no longer puts
  Portugal's ahead of Brazil's in the next titles.
- Subtitles are no longer last, or missing, when an add-on uses another code for your language.
  Android: accents show correctly in older subtitle files.
- Torrents: peers are found again as soon as the internet is back, and the player says when
  you're offline. One you just closed reopens at once, and a season pack without your episode is
  skipped instead of playing another one.
- Android: a torrent stops downloading and sharing 30 seconds after you leave the app, and goes
  on when you return. One you picked yourself is waited for as long as it takes.
- **A series opens where you are.** Its page starts on the episode Continue watching has, even when
  the ones before it were never marked as seen, and follows what you watched on another device.
- Choosing an episode brings its sources into view. Coming back from the player finds the list as
  you left it, and "Try again" asks the add-ons that didn't answer.
- Sources that are another site's page, such as Netflix, open there instead of failing.
- A film with sound but no picture moves on to the next source (Android and the browser), and films
  a server is still converting open at the beginning.
- A film you watched further on another device opens at the newer place, even right after opening
  Tutio. A paused film stays paused when its source is replaced.
- Continue watching goes on to the next episode you haven't seen, a special no longer takes the
  series out of the row, and a title taken out by mistake can be put back.
- Player: turning the volume up brings back a muted film's sound, Esc calls off the next episode's
  countdown, the end of a film waits for the panel you are reading, and the controls stay readable
  over a bright picture. On phones, audio and subtitles open in a full-height panel.
- Android: subtitles keep their italics.
- Windows: closing the laptop's lid pauses the film, and it stays paused when the computer wakes.

### Your data
- A finished import from Stremio or Nuvio shows its result where the form was, instead of under it.
  Whoever made their Stremio account with Facebook is told how to sign in.
- The account page keeps "Saved" and errors in sight, has PINs and kids profiles at the top of each
  profile, and "Forgot your password?" goes straight to setting a new one.
- Settings says when something you changed on this device hasn't reached your account yet,
  including what you deleted.
- The privacy policy (tutio.online/en/privacy) covers what is new here and who gets what: TMDB is
  asked for titles like the ones you like (the suggestions themselves are worked out on your
  device), Discord and SIMKL hear what you watch only if you switch them on, and the account now
  also keeps your lists, the profiles' PINs (as a hash) and the kids marks.
- A profile can have a PIN, set on your account's page at tutio.online (Settings › Profiles
  has the link). Choosing that profile then asks for it, and five wrong tries in a row pause
  it for a moment. It keeps the kids out of your profile on a shared TV; it isn't a password.
- Lists of your own: make up to 25 per profile ("Weekend films", "For the kids") from the
  Lists button on a title's page, and find them in the Library. They sync like the library
  and travel in backups.
- Kids profiles, also set on your account's page: they show only titles rated for children
  where you live (by TMDB's age ratings; a title without one stays hidden), can't change
  add-ons, profiles or the account, and leaving one asks the main profile's PIN.
- Updating never loses your library, progress or settings: the local database is copied before
  each upgrade, and settings are only saved once they were read.
- Sync: when the server asks you to sign in again, nothing is erased; signing out always keeps a
  safety copy first.
- Android: backups are saved to Downloads, so they survive uninstalling the app.
- Restoring a backup brings back profile pictures, profile order and disabled add-ons.
- Removing Cinemeta now sticks; re-adding a title removed on another device is no longer lost.
- Importing from Stremio brings Continue watching for titles that weren't in the library.
- Continue watching across devices whose clocks disagree: marking an episode as seen takes it
  off the row everywhere, watching it again brings it back, and every device shows the same
  episode when two were watched in the same second.
- **Watch history.** The Library shows what each profile has watched, latest first. Any title
  can be taken out on all your devices, with its progress, seen marks and time watched.
- **Time watched.** Tutio keeps how long each profile watches each title, by day and time of
  day, on your devices and, with an account, in your account. Nobody else gets it. Settings can
  switch it off or erase it, and backups include it.
- **Bring a list.** Library › Import titles takes an IMDb CSV or a list a friend shared, and shows
  what is in it before adding anything. Share copies your library or one of your lists,
  with only names, types and IMDb codes.
- Tutio can ask who's watching again after 5 to 60 minutes without use (Settings › This device).
  It never interrupts a video.
- Sync: a film left paused on one device no longer goes back to the old place after you watched
  further on another, with SIMKL connected too, and neither does the next episode in Continue
  watching.
- Sync: the place you stopped at leaves the phone sooner, other devices' changes arrive sooner,
  and a long history no longer gets stuck on a slow connection. In the browser, what you change
  reaches your other devices even if you close the tab soon after.
- Sync: add-ons keep the same order on every device, and adding, removing or switching one off
  updates the open screens on the others right away. Cinemeta or OpenSubtitles, once removed, no
  longer comes back months later.
- Sync: a profile deleted on one device and changed later on another no longer comes back empty,
  and joining another account after deleting one no longer replaces its main profile.
- Signing out with changes that haven't reached your account says plainly that they would be
  lost, with "Export backup" right there.
- Importing or restoring asks a slow add-on again before giving up on it, and says how many were
  left out, and why. Restoring without internet no longer leaves Home without catalogs.
- Importing again, or restoring an old backup, no longer sends a series back to an episode you
  finished, brings back what you removed, or undoes an add-on you set up again. The first import
  brings your add-ons' order, and two copies of one add-on (one per debrid service) both stay.
- A big import no longer makes every sync slow.
- Signing out also clears cached pages and the copy an update made. The safety copy it leaves on
  the computer is deleted after 30 days.
- A device your account signed out says so on Home, instead of quietly not syncing.
- When Tutio can't open its data, it says whether the disk may be full or the data is damaged, in
  your language, and offers a newer version.
- Trakt and SIMKL finish connecting even if Tutio was closed while you typed the code, and stay
  connected when a hotel's network blocks them for a while.
- Android 7 to 9: exporting a backup asks where to keep it, so it survives uninstalling.
- Windows: uninstalling Tutio also deletes a film left in its cache.

### Look and feel
- Buttons say what they do: the Library button on a title's page has its name, lists and imports have
  icons of their own, and a dozen texts are shorter and plainer in all five languages.
- **What to watch tonight?** Say how long you have and what you feel like, and get three titles
  that fit, each with its reason, its length and the time it would end. "Surprise me" picks one
  for you. It is a row on Home, which Settings › Home screen can hide.
- **What you have seen has a small check** on its poster: films, and series once you have seen
  every episode that is out. "Hide what I've seen" (Settings › Appearance) keeps seen titles out
  of Home and Explore, and the Library has "To watch" and "Seen" filters.
- **A film's page shows its whole saga** in release order, with what you have seen and which one
  to watch next. In a kids profile, only the films it may see.
- Explore separates its three choices: films or series, the catalog, and the genre, whose row
  scrolls with arrows on the PC. Posters fill the width of the window.
- Library starts with its name and your lists, the calendar puts each day beside its episodes,
  and the Add-ons page says what the address field takes and what the order means.
- Settings on a phone has a strip of sections at the top to jump between them.
- Tutio uses much less processor and memory while it sits open. The home page builds each row
  only when you come near it and no longer animates posters you haven't reached, and the
  featured title's progress bar stops while you scroll past it: on a test PC the idle home went
  from about a third or more of a processor core to around a tenth, and from about 210 MB of
  memory to about 145 MB. On Windows, a minimized Tutio now stops drawing altogether (from up to
  three quarters of a core to almost nothing), and while a video plays the controls update a few
  times a second instead of on every frame.
- A series you follow (in your library or in Continue watching) shows "New episode" on its
  card when an episode came out since you last watched it and you haven't seen it yet. Only
  inside the app: no notifications.
- Home: "Top 10 movies" and "Top 10 series" rows with big rank numbers, and a row with the
  titles in your library. Both can be turned off in Settings › Home screen.
- Title pages: a "More like this" row.
- Search: popular titles show while the search box is empty.
- Hovering a poster on the computer shows its rating and year.
- Titles, synopses, posters and logos in the app's language when an official version exists
  (from TMDB): "Esqueceram de Mim" instead of "Home Alone" in Portuguese. Without one, the
  original stays. Your library and progress keep the original names, so other devices in
  other languages are unaffected. Settings › Appearance turns it off.
- "Who's watching?" and the welcome screen no longer open with a white frame around the first
  button on the computer.
- Android: the home highlight is a card you swipe sideways, with Movies, Series and
  Categories shortcuts under the top bar; the top bar hides while you scroll down; title pages
  have a full-width Play button with Library, Seen and Trailer underneath; posters are smaller,
  so more fit across a row; the play button on Continue watching is always visible.
- The first launch is a short guided setup for whoever sets Tutio up for the family, in three
  steps you can each skip: bring your add-ons (import from Stremio or Nuvio right there, add one
  by its address, sign in, or restore a backup), make a profile with a portrait for each person,
  and create or sign in to an account so everything reaches every device. What is already done
  turns into a quick confirmation. Settings › Profiles › "Set up again" opens it any time.
- Windows: Tutio opens where you left its window, at the same size, maximized or not, and fits
  smaller screens the first time. Ctrl + and Ctrl − (or Ctrl + wheel) make everything larger or
  smaller, and F11 is full screen in the player.
- Titles made in the app's language keep their own name, such as "Cidade de Deus" in Portuguese,
  and new releases get their translated title and poster within days instead of up to a month.
- Kids profiles show titles that Spain and Portugal rate for children too, and say when age
  ratings can't be checked instead of an empty screen, which then fills by itself.
- Libraries with thousands of titles open much faster.
- Going back to Home finds each row where you had scrolled it, and the title you had opened when
  you use the keyboard.
- Marking a season as seen can be undone, and keeps the dates of what you had already seen.
- Home's highlight has a button to stop it changing by itself.
- Tutio left open notices the new day: the calendar moves on, and an episode that came out plays.
- Windows and Android say when they are offline.
- "Who's watching?" opened from your avatar can be cancelled, and a forgotten PIN says where to
  change it.
- For screen readers, the keyboard and reduced motion: titles, errors and the next episode are
  announced, the clock is no longer read every second, the control in use is never hidden under a
  bar, and nothing flashes or stands still when it is loading.
- Home's highlight is sharp and evenly lit on large screens, and the top bar fades into the artwork
  instead of ending in a dark band.
- A row's arrows stop at whole posters. Posters no longer jump as Explore and Library load, and a
  search that finds nothing offers what is popular.
- What is left of a title reads "30 min left" instead of "30:00 left".
- On a phone, a title's artwork shows clearly with the logo below the faces, For you's is no longer
  blacked out, rows show part of the next poster, and Library and Explore start much higher up.
- On a phone, "Save to a list" opens as a sheet from the bottom, and Home fits a phone held sideways.
- Marking an episode as seen no longer moves the list, episodes without a picture show the title's
  artwork, and a title's name is there while its logo loads.
- Everything stays in view with a Windows contrast theme, or with Android's text enlarged.

### Add-ons and browsing
- **Search finds more, and says more.** A sequel by its number ("gladiator 2"), "rick e morty"
  however the title writes its "and", and titles from your library and history, even without
  internet. When an add-on doesn't answer, Tutio says so and offers to try again; one that is
  slow no longer holds up every letter you type.
- What an add-on gains after you installed it (a new year, a new list) arrives by itself, at
  most once a day, without removing and installing it again. Home's rows of new films and series
  follow the year.
- An add-on that still has to be set up is no longer installed as if it were ready: Tutio says
  so and opens its settings page. An address can be typed without https://.
- Windows: Settings › Add-ons can let "Install" buttons on add-on pages open Tutio with the
  address filled in. Off by default, and nothing installs until you press Install.
- For you can be filtered by genre, year and IMDb rating.
- **Discover starts with For you**: suggestions from what each profile watches, each with its
  reason ("Because you finished Dark", "With Pedro Pascal"). Never something already seen,
  started or saved; "Not interested" changes the page at once, and Adjust shows your choices.
  With nothing watched yet, picking three titles is enough. Your taste is worked out on the
  device and stays there. Explore, with the whole catalog, is next to it.
- Search puts the title you meant first: "breaking bad" opens with the series, large, one
  click from its page. Accents, punctuation and small typing mistakes don't get in the way,
  and the same title from several add-ons shows once at the top.
- A title's seasons are in one button that opens the list, with how many episodes each has and
  how many you've seen, instead of a button per season. The page opens on the season you're
  in, and long seasons show the episodes around the next one, with the rest a click away.
- When none of your add-ons gives videos yet (as on a first launch, which brings only catalogs
  and subtitles), the home says so and offers Import and Add-ons, instead of letting Watch fail.
  Watching a title no add-on has a source for now offers Manage add-ons.
- A reconfigured add-on (new key) replaces the old one instead of showing twice.
- One slow or broken add-on no longer holds up a title page or search.
- New episodes show up within minutes instead of up to half an hour later; episodes are listed
  in order, and series without seasons no longer show "Extras" or "S0 E5".
- Explore keeps loading as you scroll; automatic source choice no longer retries a link that
  already failed or picks links the player can't open.
- Title pages: the names in the cast and the director open a page about the person, with a
  photo, a short biography (in your language when TMDB has one) and the movies and series they
  are known for, each opening its own page. Needs "Titles and posters in your language" on.
- Library › Calendar: the episodes of the series in your library and in Continue watching
  that came out in the last week or are announced for the next 30 days, day by day. Tap one
  to open its series on that episode.
- Films from catalogs that use TMDB's ids now find their sources.
- A series whose first add-on sends no episodes gets them from the next one, and an add-on that
  stops answering no longer holds up every title you open.
- If Tutio first opens without internet, its catalogs and subtitles arrive once it is back.
- A Home row whose add-on didn't answer has a "Try again" button.
- The Add-ons page confirms what was installed and leads back to the title you came from. Moving an
  add-on no longer brings back one removed on another device.
- For you learns from the whole of a long imported history, and a series stopped at a later
  episode no longer counts as dropped.
- Long file names, names such as "Josh O'Connor" and titles without a rating show as they should,
  and a poster whose address stopped working gives way to the title's usual one.

### Security and privacy
- Torrents can no longer write or delete files outside Tutio's cache on Windows.
- Debrid keys and other add-on headers are never sent to subtitle servers.
- A self-hosted sync server must use https (http only on your local network), and Tutio never
  signs in to the official server while showing yours.
- Posters and backgrounds served over plain http show again.
- tutio.online counts how many times a day the installed apps check for updates, per platform
  (Windows or Android) and nothing else: no address, device or account.
- The account page lives on its own address (app.tutio.online), away from the public site: its
  session stays in the open tab only, it has no visit statistics or cookies, a PIN is hashed in
  the browser before it leaves, and search engines are asked not to list it.
- Windows: a downloaded subtitle can no longer make Tutio open other files or network shares.
- An add-on can no longer hide a second request inside a source's request headers.
- Settings says that watching a torrent also shares it; uploads are capped at 2 Mbit/s.
- For "What to watch tonight?", TMDB may get the mood's genre and the longest length you choose,
  under the same switch as before ("Titles and posters in your language").

### Settings
- **Settings on a phone is a list.** Each section opens on its own and Back returns to where you were,
  instead of one very long page. An update waiting for you is marked on its line.
- Add-ons are with the profiles and the account, which is where they belong. The menu on a computer
  marks the section you picked, and "Clear Continue watching" says that it reaches all your devices.
- In the setup guide, "Next" no longer drops a name you were typing.
- **Your language, by itself.** Until you choose one, Tutio is in your device's language (or
  in English where it doesn't speak it), with titles and posters to match, and follows the
  device if you change it. It used to keep the one it first opened in. The language you choose
  always wins. A kids profile's titles stay rated by the country they were rated by.
- **Your language and subtitles go with you.** Each profile has its own language for Tutio,
  audio and subtitle languages, subtitle look, "Play the next episode" and "Skip intros and
  recaps", the same on every device of the account. Changing yours no longer changes anyone
  else's. Quality, data use, sound and appearance stay with each device, which is what they
  depend on; Settings is now in three groups that say which is which.
- **Skip intros and recaps** by itself, when Tutio knows where they are: off until you turn it
  on. Go back into one and it plays; the credits are always yours to skip.
- **My account, on the web, as on Netflix.** At tutio.online/account you sign in with your
  password or an emailed code. For each profile: name and picture, language, playback and
  subtitles, PIN, whether it's a kids profile, and its history, where you can take a title out,
  clear it all or download it. Create and delete profiles there too. For the account: change
  the email (with a code to the old address and one to the new) or the password, see the devices signed
  in and sign one out, turn the family add-on lock on or off, see how much is in use, and delete
  the account. PINs, kids profiles, the lock, the password and the account itself are changed
  only there; Settings no longer has the lock switch or "Delete account". Without an account
  there's no lock, PIN or kids profile. "My account" is in the profile menu.
- Signing in can take a code by email instead of the password, so a family member's device
  joins without anyone typing the password there; signed in, Settings › Account and sync
  shows how to add such a device (nothing secret on screen).
- Settings › About has "Report by email", for people without a GitHub account. The message
  carries only Tutio's version and your system's name and version.
- Settings › About has "Support Tutio", for anyone who wants to chip in. Tutio stays free:
  supporters only ever get cosmetic extras.
- My account on the web: whoever forgot the password sets another with a code from the email, a
  closed tab leaves the list of devices at the next sign-in, and deleting a profile or its history
  leaves no name, avatar or position behind.
- Editing a profile opens right under it, every on/off option reads the same way, and the first
  setup no longer jumps between steps.

### Fixes
- Closing Tutio during an episode's credits no longer drops the series from Continue watching:
  the next episode waits there as soon as the credits start. Rewinding from "Up next",
  finishing again and cancelling no longer removes it either.
- Losing the network while watching no longer marks sources and add-ons as failed: playback
  waits and goes on where it stopped. On Android, leaving the app while a source is still
  opening no longer makes Tutio give up on source after source.
- Automatic source choice says "no sources" less often: it waits for slow add-ons and asks a
  failed one again while there is nothing to play, tries the sources that arrive late when the
  first ones fail, and, in the browser or with torrents off, no longer stops at sources this
  device can't play.
- A subtitle you pick, or turn off, while others are still downloading is no longer replaced
  when they arrive.
- Marking a season as seen leaves out the episodes without a date that come after one still to air.
- Making a child's profile on the account page keeps the family's language, in Spanish, French and
  German homes too.
- After clicking a player button with the mouse, Space pauses or plays instead of pressing
  that button again. On Windows, going back from the "Up next" card keeps the film playing.
- Live TV opens at the live point: on Android no longer at the oldest moment the server keeps,
  and another source of the channel no longer starts where the previous one was.
- On a nearly full disk, the next episode no longer fails for lack of space because the one
  just watched still held it (Windows and Android).
- "Mark season as seen" leaves out the episodes that haven't aired yet.
- With sources picked by hand, a series' page offers Resume and Watch for the episode you're
  on, not the season's first one. Caught up with a series, Watch and the Continue watching
  card say when the next episode comes instead of searching for it.
- Signing out brings back the default add-ons you had removed, as a fresh install would.
- Restoring a backup no longer changes a kids profile's language, and with it which country's
  ratings it goes by.
- The Lists panel no longer opens under the phone's bottom bar the first time.
- In the browser, opening a second tab no longer updates Tutio under the tab in use.
- A title's logo drawn in dark or dull letters is turned light more reliably, including the ones
  that reached Tutio through a redirect. In Settings on a phone, "Use" and "Edit" stay beside a
  profile's name.
- On a phone held upright, Settings no longer runs past the edge of the screen, and the player's
  full screen button (Tutio in the browser) is no longer cut off.
- Phones: a trailer's window fits the screen with its Close button in view; the Lists button
  on a title's page looks like its neighbours, its menu stays on screen above the bottom bar,
  and Back closes it before leaving the page. Cast names are separated by a comma and a space.
- Android: subtitles in Indonesian (and other languages the player writes as "ms-ind") show
  their language's name; scrolled content no longer runs under the status bar.
- The emails with a sign-up or password code, and the app's message after sending one, now say
  the code lasts 15 minutes, as it does, instead of an hour.
- A tap that fails no longer pretends it worked: removing a title from Continue watching, the
  language, Settings switches, the player's volume, speed and tracks, and the Library button on
  the home page say so and go back. Clearing Continue watching no longer reports a thousand
  titles removed when it couldn't remove them.
- On phones the home page's featured titles keep rotating after you tap them.
- Restoring a backup no longer changes which profile is the main one (and with it who may
  change add-ons in a family setup).
- Picking a source automatically reads "1,234 seeders" as 1,234, not 1, and no longer takes the
  film *Cam* for a cinema recording.
- Android: "Install now" no longer stops your video for a system dialog you can still cancel,
  and a failed install for a passing reason is tried again instead of being blocked for good.
- Windows: the window can be closed, minimized and moved during the welcome screen and "Who's
  watching?".
- Signing in on the welcome screen asks who's watching when there are several profiles.
- A torrent setting saved with a bad network port no longer blocks every torrent.
- Binge-watching a season pack no longer fills the disk with episodes already watched.
- "Last sync" shows hours and days, not only minutes.
- Titles and posters in your language come back by themselves after a moment offline, instead
  of staying in the add-on's language until Tutio restarts; new releases get their translated
  title within days.
- Settings › Home screen: switching one row on or off no longer brings back every row you had
  hidden, on every device.
- A damaged or hand-edited backup can no longer keep Tutio from opening, and restoring a family
  backup on a new install keeps everyone's profile.
- Sync: when your account is full, what you delete to make room now reaches the server.
- Signing up: trouble on the server right after you type the code no longer leaves the new
  account without a password.
- The home page no longer shows an endless placeholder when your add-ons have no wide artwork.
- A title's Library button no longer shows the previous title's state, and Search's "Popular"
  list follows the add-ons you have.
- Android: an update that was set aside says why again later (a phone too old for it, a copy
  signed differently), instead of "not the announced version".
- With a player menu open (audio and subtitles, speed, episodes), the keyboard works the menu
  only: a digit no longer jumps the film, nor M mutes it.
- Many smaller fixes to accessibility, translations and Android layouts.
- Hiding the "Popular" list in Settings › Home screen now hides its genre rows too (Action,
  Comedy and the rest are that same list by genre). "New" rows keep their own switch.
- Picking a source automatically no longer takes a film for a low-quality copy when its add-on
  sends no file size: the size written in the source's label counts instead.
- An add-on that another app saved to your account with its address written another way is
  kept as one add-on on the account once Tutio installs it, so removing it later removes it
  for good instead of bringing it back on a new device.
- Settings: an audio or subtitle language saved by an older version no longer shows twice in
  the list.
- A torrent that couldn't be opened because the previous one was still closing no longer keeps
  downloading in the background.
- Home and Search show today's lists sooner after days away, and a slow add-on no longer holds
  back the big picture at the top.
- An episode dated for tomorrow is no longer offered, or marked as new, the evening before.
- Windows: F5 or Ctrl+R during a film no longer leaves it playing out of sight with a window
  that won't close, and the window can be moved or closed while a trailer or the PIN prompt is
  open.
- Android: when the phone's WebView is too old, Tutio says so and offers the update instead of a
  blank screen.
- Search: going back from a popular title returns to its card; on a phone, Enter puts the
  keyboard away.
- A title saved from Home is recognised on its own page, and one press removes it. Finding a
  title in the Library ignores accents.
- Settings: what an export or a restore did stays on screen instead of vanishing after 3
  seconds.

- On phones, Home no longer jumps when the big picture at the top loads.
- In French, Settings and messages call "Continuer à regarder" by its name.