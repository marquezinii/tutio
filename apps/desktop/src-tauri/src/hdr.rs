//! Smart HDR (docs/smart-hdr.md): an HDR film on a screen that shows HDR, with HDR off in Windows.
//! Tutio turns it on for the film, if the person said it may, and back off when they leave the
//! player. What a screen is worth is `tutio_core::hdr`'s rule; the page shows what came of it.
//!
//! All of it happens on one thread: turning HDR on takes a second or more, which neither mpv nor
//! the page can wait for.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tutio_player::{Hdr, Player, PlayerEvent};
use tutio_shell::hdr::Screen;

use crate::screen::{self, Found};

/// The screen stays in HDR this long after a film stops: another one may be opening.
const LINGER: Duration = Duration::from_secs(3);
/// How long the film waits for the screen, at most, and then for its picture to be back.
const TURNS_ON: Duration = Duration::from_secs(3);
const SETTLES: Duration = Duration::from_secs(1);
/// How long closing waits for the screen to be as it was. Longer than it takes to be turned on, in
/// case that has just begun.
const LETS_GO: Duration = Duration::from_secs(8);
/// The file that says which screens Tutio has in HDR, one a line, for a Tutio that closed without
/// undoing it.
const NOTE: &str = "hdr-on";

/// What the thread hears.
pub enum Word {
    /// A film is about to open.
    Opening,
    /// What the player says of the one that is open.
    Film {
        film: Option<Hdr>,
        shown: bool,
    },
    /// Whether Tutio may turn HDR on; `None`: the person was never asked.
    Wish(Option<bool>),
    Stopped,
    /// The screens go back now, with no wait for another film. In both, nothing is ever sent back:
    /// it is dropped once that is done.
    LetGo(Sender<()>),
    Closed(Sender<()>),
}

/// What the page shows of the film's HDR (`packages/ui/src/lib/hdr.ts`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Told {
    format: Hdr,
    shown: bool,
    screen: Option<Screen>,
    /// The screen would show it, if the person lets Tutio turn HDR on.
    offer: bool,
}

/// What Smart HDR does to the world, for the tests to stand in for.
trait World {
    /// The screen the film is on.
    fn screen(&self) -> Option<Found>;
    fn set_hdr(&self, path: &str, on: bool) -> bool;
    /// Holds the film while the screen is dark; whether it was going on.
    fn hold(&self) -> bool;
    fn go_on(&self);
    /// The screen is in HDR and ready.
    fn settle(&self, path: &str);
    /// The screens noted as turned on.
    fn noted(&self) -> Vec<String>;
    fn note(&self, paths: &[String]);
    fn tell(&self, told: Option<Told>);
}

/// The film that is open.
#[derive(Default)]
struct Film {
    /// What the player said of it last.
    told: Option<(Option<Hdr>, bool)>,
    /// Its screen's HDR was seen to: turned on for it, or off by the person while it played. Once a
    /// film, or nobody could turn it off in Windows with one playing.
    seen_to: bool,
}

struct SmartHdr<W> {
    world: W,
    linger: Duration,
    wish: Option<bool>,
    /// None between one that stopped and the next: a late word of it changes nothing.
    film: Option<Film>,
    /// The screens Tutio turned HDR on for and has still to put back; the note says the same. One
    /// unplugged meanwhile stays here until it is back.
    owed: Vec<String>,
}

impl<W: World> SmartHdr<W> {
    fn new(world: W) -> Self {
        Self {
            linger: LINGER,
            wish: None,
            film: None,
            owed: world.noted(),
            world,
        }
    }

    fn hear_film(&mut self, format: Option<Hdr>, shown: bool) {
        let Some(film) = &mut self.film else {
            return;
        };
        let was = film.told.replace((format, shown));
        if was.is_some_and(|(_, was_shown)| was_shown) && !shown {
            // The person turned it off in Windows, or took the window to another screen.
            film.seen_to = true;
            if let Some(here) = self.world.screen()
                && !here.screen.on
            {
                self.owes(|path| path != here.path);
            }
        }
        self.look();
    }

    /// What can be done for the film that is open, and what the page is to know of it.
    fn look(&mut self) {
        let Some(film) = &mut self.film else {
            return;
        };
        let Some((format, shown)) = film.told else {
            return;
        };
        let Some(format) = format else {
            return self.world.tell(None);
        };
        let here = self.world.screen();
        let could = here
            .as_ref()
            .filter(|f| !shown && !film.seen_to && !f.screen.on && f.screen.gains);
        let offer = could.is_some() && self.wish.is_none();
        if let Some(found) = could
            && self.wish == Some(true)
        {
            film.seen_to = true;
            self.turn_on(&found.path);
        }
        let screen = here.map(|f| f.screen);
        self.world.tell(Some(Told {
            format,
            shown,
            screen,
            offer,
        }));
    }

    fn turn_on(&mut self, path: &str) {
        // The film was moved to another screen, and opened again.
        self.put_back();
        let going = self.world.hold();
        // Before the change: cut short in the middle, it is still undone at the next start.
        self.owed.retain(|p| p != path);
        self.owed.push(path.to_owned());
        self.world.note(&self.owed);
        if self.world.set_hdr(path, true) {
            self.world.settle(path);
        } else {
            // Windows refuses while another desktop is in front (locked, a permission asked), and
            // still writes it down as the person's choice, for the next time it sets the screen up.
            self.put_back();
        }
        if going {
            self.world.go_on();
        }
    }

    /// Every screen as it was. One that isn't there stays owed.
    fn put_back(&mut self) {
        let owed = self.owed.clone();
        let left: Vec<_> = owed
            .into_iter()
            .filter(|path| !self.world.set_hdr(path, false))
            .collect();
        self.owes(|path| left.iter().any(|p| p == path));
    }

    /// Only these screens are still to put back. The note is left alone when that changes nothing:
    /// it may be another player's by then.
    fn owes(&mut self, still: impl Fn(&str) -> bool) {
        let had = self.owed.len();
        self.owed.retain(|path| still(path));
        if self.owed.len() != had {
            self.world.note(&self.owed);
        }
    }

    /// Until the player closes; answers who waits for that.
    fn run(mut self, words: &Receiver<Word>) -> Option<Sender<()>> {
        let mut back_at: Option<Instant> = None;
        let waits = loop {
            let word = match back_at {
                Some(at) => words.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => words.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match word {
                Ok(Word::Opening) => (back_at, self.film) = (None, Some(Film::default())),
                Ok(Word::Film { film, shown }) => self.hear_film(film, shown),
                Ok(Word::Wish(wish)) => {
                    if std::mem::replace(&mut self.wish, wish) != wish {
                        self.look();
                    }
                }
                Ok(Word::Stopped) => {
                    self.film = None;
                    back_at = (!self.owed.is_empty()).then(|| Instant::now() + self.linger);
                }
                Ok(Word::LetGo(waits)) => {
                    (back_at, self.film) = (None, None);
                    self.put_back();
                    drop(waits);
                }
                Err(RecvTimeoutError::Timeout) => {
                    back_at = None;
                    self.put_back();
                }
                Ok(Word::Closed(waits)) => break Some(waits),
                Err(RecvTimeoutError::Disconnected) => break None,
            }
        };
        self.put_back();
        waits
    }
}

struct Here {
    app: AppHandle,
    player: Player,
    /// The film is paused for the screen, and not by somebody ([`Keeper::pause_is_theirs`]).
    held: Arc<AtomicBool>,
}

impl World for Here {
    fn screen(&self) -> Option<Found> {
        screen::all(&self.app).into_iter().next()
    }
    fn set_hdr(&self, path: &str, on: bool) -> bool {
        screen::set_hdr(path, on)
    }
    fn hold(&self) -> bool {
        let paused = self.player.get_property("pause").ok().flatten();
        let going = paused.as_deref() == Some("no");
        self.held.store(going, Ordering::SeqCst);
        going && self.player.set_property("pause", "yes").is_ok()
    }
    fn go_on(&self) {
        if self.held.swap(false, Ordering::SeqCst) {
            let _ = self.player.set_property("pause", "no");
        }
    }
    fn settle(&self, path: &str) {
        let until = Instant::now() + TURNS_ON;
        while !screen::in_hdr(path) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(SETTLES);
    }
    fn noted(&self) -> Vec<String> {
        note_file(&self.app).map_or_else(Vec::new, |file| noted(&file))
    }
    fn note(&self, paths: &[String]) {
        if let Some(file) = note_file(&self.app) {
            note(&file, paths);
        }
    }
    fn tell(&self, told: Option<Told>) {
        let event = PlayerEvent::Property {
            name: "hdr".into(),
            value: serde_json::to_value(told).unwrap_or_default(),
        };
        let _ = self.app.emit("player", event);
    }
}

fn note_file(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_local_data_dir().ok()?.join(NOTE))
}

fn noted(file: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

fn note(file: &Path, paths: &[String]) {
    let done = match paths {
        [] => std::fs::remove_file(file),
        _ => std::fs::write(file, paths.join("\n")),
    };
    if let Err(e) = done {
        tracing::warn!(error = %e, "could not note the screen's HDR");
    }
}

/// Tutio closed in the middle of a film with the screen in HDR (it crashed, the power went): back
/// to how the person had it.
pub fn undo_last(app: &AppHandle) {
    let Some(file) = note_file(app).filter(|f| f.exists()) else {
        return;
    };
    std::thread::spawn(move || undo(&file, screen::set_hdr));
}

fn undo(file: &Path, set_hdr: impl Fn(&str, bool) -> bool) {
    // One that isn't there may be back another day.
    let left: Vec<_> = noted(file)
        .into_iter()
        .filter(|path| !set_hdr(path, false))
        .collect();
    note(file, &left);
}

/// The thread, as the player holds it. Dropped with it, the screen is as it was before.
pub struct Keeper {
    words: Sender<Word>,
    held: Arc<AtomicBool>,
}

impl Keeper {
    pub fn tell(&self, word: Word) {
        let _ = self.words.send(word);
    }

    /// Somebody paused the film, or went on with it: it isn't held for the screen any more.
    pub fn pause_is_theirs(&self) {
        self.held.store(false, Ordering::SeqCst);
    }

    /// The screens are as they were when this returns. The next film may turn HDR on again.
    pub fn let_go(&self) {
        self.wait_for(Word::LetGo);
    }

    fn wait_for(&self, word: impl FnOnce(Sender<()>) -> Word) {
        let (waits, over) = channel();
        self.tell(word(waits));
        let _ = over.recv_timeout(LETS_GO);
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.wait_for(Word::Closed);
    }
}

/// Starts it for `player`, whose events already go to `words`.
pub fn keep(
    app: AppHandle,
    player: Player,
    (words, heard): (Sender<Word>, Receiver<Word>),
) -> Keeper {
    let held = Arc::<AtomicBool>::default();
    let here = Here {
        app,
        player,
        held: held.clone(),
    };
    std::thread::spawn(move || {
        // The player goes before the word that it is over.
        let waits = SmartHdr::new(here).run(&heard);
        drop(waits);
    });
    Keeper { words, held }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A computer with one screen, that writes down what happens to it.
    struct Desk {
        screen: Mutex<Screen>,
        refuses: AtomicBool,
        paused: bool,
        noted: Mutex<Vec<String>>,
        did: Mutex<Vec<String>>,
        told: Mutex<Vec<Option<Told>>>,
    }

    impl Desk {
        fn with(nits: f64) -> Self {
            Self {
                screen: Mutex::new(Screen::new("TV".into(), true, false, Some(nits))),
                refuses: AtomicBool::new(false),
                paused: false,
                noted: Mutex::default(),
                did: Mutex::default(),
                told: Mutex::default(),
            }
        }
        fn did(&self, what: impl Into<String>) {
            self.did.lock().unwrap().push(what.into());
        }
        /// In Windows, or at the plug.
        fn turns(&self, on: bool) {
            self.screen.lock().unwrap().on = on;
        }
        fn refuses(&self, refuses: bool) {
            self.refuses.store(refuses, Ordering::SeqCst);
        }
        fn told(&self) -> Vec<Option<Told>> {
            std::mem::take(&mut self.told.lock().unwrap())
        }
    }

    impl World for &Desk {
        fn screen(&self) -> Option<Found> {
            Some(Found {
                path: "tv".into(),
                screen: self.screen.lock().unwrap().clone(),
            })
        }
        fn set_hdr(&self, path: &str, on: bool) -> bool {
            self.did(format!("{path} {on}"));
            let does = !self.refuses.load(Ordering::SeqCst);
            if does {
                self.turns(on);
            }
            does
        }
        fn hold(&self) -> bool {
            self.did("hold");
            !self.paused
        }
        fn go_on(&self) {
            self.did("go on");
        }
        fn settle(&self, _: &str) {
            self.did("settle");
        }
        fn noted(&self) -> Vec<String> {
            self.noted.lock().unwrap().clone()
        }
        fn note(&self, paths: &[String]) {
            self.did(format!("note {}", paths.join(",")));
            *self.noted.lock().unwrap() = paths.to_vec();
        }
        fn tell(&self, told: Option<Told>) {
            self.told.lock().unwrap().push(told);
        }
    }

    /// Everything said at once, and then the player closed.
    fn after(desk: &Desk, words: impl IntoIterator<Item = Word>) -> Vec<String> {
        let (says, hears) = channel();
        words.into_iter().for_each(|w| says.send(w).unwrap());
        drop(says);
        SmartHdr::new(desk).run(&hears);
        std::mem::take(&mut desk.did.lock().unwrap())
    }

    /// The player goes on while `talk` says things to it, and looks at what came of each.
    fn meanwhile(desk: &Desk, linger: Duration, talk: impl FnOnce(&dyn Fn(Word) -> Vec<String>)) {
        let (says, hears) = channel();
        // `says` goes in: a check that fails ends the player too.
        std::thread::scope(move |s| {
            s.spawn(move || {
                let mut hdr = SmartHdr::new(desk);
                hdr.linger = linger;
                hdr.run(&hears);
            });
            talk(&|word| {
                says.send(word).unwrap();
                // Long enough for what it does by itself, and for a linger of none.
                std::thread::sleep(Duration::from_millis(150));
                std::mem::take(&mut desk.did.lock().unwrap())
            });
            drop(says);
        });
    }

    fn film(film: Option<Hdr>, shown: bool) -> Word {
        Word::Film { film, shown }
    }

    /// A person who said yes opens a film in HDR.
    fn begins() -> [Word; 3] {
        let yes = Word::Wish(Some(true));
        [yes, Word::Opening, film(Some(Hdr::Hdr10Plus), false)]
    }

    const ON: [&str; 5] = ["hold", "note tv", "tv true", "settle", "go on"];
    const OFF: [&str; 2] = ["tv false", "note "];
    const AT_ONCE: Duration = Duration::ZERO;
    const IN_A_WHILE: Duration = Duration::from_secs(60);

    #[test]
    fn a_film_turns_hdr_on_and_leaving_turns_it_off() {
        let desk = Desk::with(800.0);
        // mpv follows the screen by itself.
        let words = begins()
            .into_iter()
            .chain([film(Some(Hdr::Hdr10Plus), true), Word::Stopped]);
        assert_eq!(after(&desk, words), [&ON[..], &OFF].concat());
        let told = desk.told();
        let last = told.last().unwrap().as_ref().unwrap();
        assert!(last.shown && !last.offer && last.screen.as_ref().unwrap().on);
    }

    /// Without waiting for the player to close.
    #[test]
    fn the_screen_goes_back_by_itself_a_while_after_the_film() {
        let desk = Desk::with(800.0);
        meanwhile(&desk, AT_ONCE, |say| {
            begins().into_iter().for_each(|w| drop(say(w)));
            assert_eq!(say(Word::Stopped), OFF);
        });
        meanwhile(&desk, IN_A_WHILE, |say| {
            begins().into_iter().for_each(|w| drop(say(w)));
            assert!(say(Word::Stopped).is_empty(), "another film may be opening");
        });
    }

    #[test]
    fn it_stays_on_from_one_film_to_the_next() {
        let desk = Desk::with(800.0);
        let soon = Duration::from_millis(300);
        meanwhile(&desk, soon, |say| {
            begins().into_iter().for_each(|w| drop(say(w)));
            say(Word::Stopped);
            // One in SDR too: it shows as well, and the screen doesn't go dark twice.
            assert!(say(Word::Opening).is_empty());
            assert!(say(film(None, true)).is_empty());
            std::thread::sleep(soon);
            assert!(desk.did.lock().unwrap().is_empty(), "the linger was over");
        });
        assert_eq!(desk.told().last(), Some(&None));
    }

    #[test]
    fn nothing_changes_before_the_person_says_so() {
        let desk = Desk::with(800.0);
        let opens = || [Word::Opening, film(Some(Hdr::Hdr10), false)];
        assert!(after(&desk, opens()).is_empty());
        assert!(desk.told()[0].as_ref().unwrap().offer);
        // Asked, they said no.
        let no = [Word::Wish(Some(false))].into_iter().chain(opens());
        assert!(after(&desk, no).is_empty());
        assert!(!desk.told()[0].as_ref().unwrap().offer);
        // Said during the film, yes is for this one already.
        let yes = opens().into_iter().chain([Word::Wish(Some(true))]);
        assert_eq!(after(&desk, yes), [&ON[..], &OFF].concat());
    }

    #[test]
    fn a_dim_screen_and_a_film_without_hdr_are_left_alone() {
        let dim = Desk::with(248.4);
        assert!(after(&dim, begins()).is_empty());
        assert!(!dim.told()[0].as_ref().unwrap().offer);
        let bright = Desk::with(800.0);
        let sdr = [Word::Wish(Some(true)), Word::Opening, film(None, false)];
        assert!(after(&bright, sdr).is_empty());
        // Already on in Windows: it is the person's, and stays.
        bright.turns(true);
        let shown = film(Some(Hdr::Hdr10), true);
        let words = [Word::Wish(Some(true)), Word::Opening, shown];
        assert!(after(&bright, words).is_empty());
    }

    /// In Windows' settings or with its keys, whoever turned it on.
    #[test]
    fn hdr_the_person_turns_off_during_the_film_stays_off() {
        for theirs in [false, true] {
            let desk = Desk::with(800.0);
            desk.turns(theirs);
            meanwhile(&desk, AT_ONCE, |say| {
                say(Word::Wish(Some(true)));
                say(Word::Opening);
                say(film(Some(Hdr::Hdr10), theirs));
                say(film(Some(Hdr::Hdr10), true));
                desk.turns(false);
                let no_longer_owed: &[&str] = if theirs { &[] } else { &["note "] };
                assert_eq!(say(film(Some(Hdr::Hdr10), false)), no_longer_owed);
                // On again, it is theirs: nothing to put back.
                desk.turns(true);
                assert!(say(film(Some(Hdr::Hdr10), true)).is_empty());
                assert!(say(Word::Stopped).is_empty());
                // The next film is another matter.
                desk.turns(false);
                say(Word::Opening);
                assert_eq!(say(film(Some(Hdr::Hdr10), false)), ON);
            });
        }
    }

    #[test]
    fn a_late_word_of_a_film_that_stopped_changes_nothing() {
        let desk = Desk::with(800.0);
        let late = film(Some(Hdr::Hdr10), false);
        let words = [Word::Wish(Some(true)), Word::Opening, Word::Stopped, late];
        assert!(after(&desk, words).is_empty());
    }

    /// Closing doesn't wait for whoever still holds the player, nor for the next film.
    #[test]
    fn let_go_of_the_screen_goes_back_at_once() {
        let desk = Desk::with(800.0);
        meanwhile(&desk, IN_A_WHILE, |say| {
            begins().into_iter().for_each(|w| drop(say(w)));
            say(Word::Stopped);
            let (waits, over) = channel();
            assert_eq!(say(Word::LetGo(waits)), OFF);
            assert_eq!(
                over.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Disconnected)
            );
            // Tutio stays after all: the next film is like the first.
            say(Word::Opening);
            assert_eq!(say(film(Some(Hdr::Hdr10), false)), ON);
        });
    }

    /// Turned off at its own button, unplugged: Windows has it in HDR when it is back.
    #[test]
    fn a_screen_that_was_gone_is_put_back_later() {
        let desk = Desk::with(800.0);
        meanwhile(&desk, AT_ONCE, |say| {
            begins().into_iter().for_each(|w| drop(say(w)));
            desk.refuses(true);
            assert_eq!(say(Word::Stopped), ["tv false"]);
            assert_eq!(*desk.noted.lock().unwrap(), ["tv"]);
            // There again, and a film on it: still Tutio's to put back.
            desk.refuses(false);
            say(Word::Opening);
            assert!(say(film(Some(Hdr::Hdr10), true)).is_empty());
            assert_eq!(say(Word::Stopped), OFF);
        });
        // One left by an earlier Tutio isn't forgotten for another.
        *desk.noted.lock().unwrap() = vec!["old".into()];
        desk.turns(false);
        let did = after(&desk, begins());
        assert_eq!(did[..2], ["old false", "note "]);
    }

    #[test]
    fn a_screen_that_refuses_keeps_the_film_going() {
        let desk = Desk::with(800.0);
        desk.refuses(true);
        // Undone as well: refused for now, Windows keeps it as what the person wants, and does it
        // later. Refused that too, it stays noted, and closing tries once more.
        let did = after(&desk, begins());
        assert_eq!(
            did,
            [
                "hold", "note tv", "tv true", "tv false", "go on", "tv false"
            ]
        );
        assert_eq!(*desk.noted.lock().unwrap(), ["tv"]);
        // Nor noted once more by the next film.
        after(&desk, begins());
        assert_eq!(*desk.noted.lock().unwrap(), ["tv"]);
        // A film the person paused stays paused.
        let paused = Desk {
            paused: true,
            ..Desk::with(800.0)
        };
        assert!(!after(&paused, begins()).contains(&"go on".to_owned()));
    }

    #[test]
    fn what_a_crash_left_on_is_undone_once_the_screen_is_there() {
        let file = std::env::temp_dir().join(format!("tutio-hdr-{}", std::process::id()));
        note(&file, &["tv".into(), "desk".into()]);
        undo(&file, |path, on| {
            assert!(!on);
            path == "desk"
        });
        assert_eq!(noted(&file), ["tv"]);
        undo(&file, |_, _| true);
        assert!(!file.exists());
    }

    /// As the page reads it.
    #[test]
    fn the_page_gets_the_film_and_the_screen() {
        let desk = Desk::with(800.0);
        after(&desk, [Word::Opening, film(Some(Hdr::Hdr10Plus), false)]);
        let told = serde_json::to_value(&desk.told()[0]).unwrap();
        assert_eq!(
            told,
            serde_json::json!({
                "format": "hdr10Plus", "shown": false, "offer": true,
                "screen": {"name": "TV", "hdr": true, "on": false, "nits": 800.0, "gains": true},
            })
        );
    }
}
