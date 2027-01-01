//! Smart HDR (docs/smart-hdr.md): an HDR film on a screen that shows HDR, with HDR off in Windows.
//! Tutio turns it on for the film, if the person said it may, and back off when they leave the
//! player. What a screen is worth is `tutio_core::hdr`'s rule; the page shows what came of it.
//!
//! All of it happens on one thread: turning HDR on takes a second or more, which neither mpv nor
//! the page can wait for.

use std::path::{Path, PathBuf};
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
/// How long closing waits for the screen to be as it was.
const LETS_GO: Duration = Duration::from_secs(3);
/// The file that says which screen Tutio has in HDR, for a Tutio that closed without undoing it.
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
    /// Nothing is ever sent back: it is dropped once all is as it was.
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
    /// Notes which screen was turned on, or that none is.
    fn note(&self, path: Option<&str>);
    fn tell(&self, told: Option<Told>);
}

struct SmartHdr<W> {
    world: W,
    wish: Option<bool>,
    film: Option<(Option<Hdr>, bool)>,
    /// The screen Tutio turned HDR on for.
    turned_on: Option<String>,
}

impl<W: World> SmartHdr<W> {
    fn new(world: W) -> Self {
        Self {
            world,
            wish: None,
            film: None,
            turned_on: None,
        }
    }

    /// What can be done for the film that is open, and what the page is to know of it.
    fn look(&mut self) {
        let Some((film, shown)) = self.film else {
            return;
        };
        let Some(format) = film else {
            return self.world.tell(None);
        };
        let here = self.world.screen();
        let could = here
            .as_ref()
            .filter(|f| !shown && !f.screen.on && f.screen.gains);
        if let Some(found) = could
            && self.wish == Some(true)
        {
            self.turn_on(&found.path);
        }
        let offer = could.is_some() && self.wish.is_none();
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
        self.world.note(Some(path));
        if self.world.set_hdr(path, true) {
            self.turned_on = Some(path.to_owned());
            self.world.settle(path);
        } else {
            self.world.note(None);
        }
        if going {
            self.world.go_on();
        }
    }

    fn put_back(&mut self) {
        // One unplugged meanwhile stays noted, for the next start.
        if let Some(path) = self.turned_on.take()
            && self.world.set_hdr(&path, false)
        {
            self.world.note(None);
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
                Ok(Word::Opening) => (back_at, self.film) = (None, None),
                Ok(Word::Film { film, shown }) => {
                    self.film = Some((film, shown));
                    self.look();
                }
                Ok(Word::Wish(wish)) => {
                    if std::mem::replace(&mut self.wish, wish) != wish {
                        self.look();
                    }
                }
                Ok(Word::Stopped) => {
                    self.film = None;
                    back_at = self.turned_on.as_ref().map(|_| Instant::now() + LINGER);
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
        going && self.player.set_property("pause", "yes").is_ok()
    }
    fn go_on(&self) {
        let _ = self.player.set_property("pause", "no");
    }
    fn settle(&self, path: &str) {
        let until = Instant::now() + TURNS_ON;
        let on = || {
            screen::all(&self.app)
                .iter()
                .any(|f| f.path == path && f.screen.on)
        };
        while !on() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(SETTLES);
    }
    fn note(&self, path: Option<&str>) {
        let Some(file) = note_file(&self.app) else {
            return;
        };
        let done = match path {
            Some(path) => std::fs::write(&file, path),
            None => std::fs::remove_file(&file),
        };
        if let Err(e) = done {
            tracing::warn!(error = %e, "could not note the screen's HDR");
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

/// Tutio closed in the middle of a film with the screen in HDR (it crashed, the power went): back
/// to how the person had it.
pub fn undo_last(app: &AppHandle) {
    let Some(file) = note_file(app).filter(|f| f.exists()) else {
        return;
    };
    std::thread::spawn(move || undo(&file, screen::set_hdr));
}

fn undo(file: &Path, set_hdr: impl Fn(&str, bool) -> bool) {
    let path = std::fs::read_to_string(file).unwrap_or_default();
    // That screen may be back another day.
    if path.is_empty() || set_hdr(&path, false) {
        let _ = std::fs::remove_file(file);
    }
}

/// The thread, as the player holds it. Dropped with it, the screen is as it was before.
pub struct Keeper(Sender<Word>);

impl Keeper {
    pub fn tell(&self, word: Word) {
        let _ = self.0.send(word);
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        let (waits, over) = channel();
        self.tell(Word::Closed(waits));
        let _ = over.recv_timeout(LETS_GO);
    }
}

/// Starts it for `player`, whose events already go to `words`.
pub fn keep(
    app: AppHandle,
    player: Player,
    (words, heard): (Sender<Word>, Receiver<Word>),
) -> Keeper {
    std::thread::spawn(move || {
        // The player goes before the word that it is over.
        let waits = SmartHdr::new(Here { app, player }).run(&heard);
        drop(waits);
    });
    Keeper(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A computer with one screen, that writes down what happens to it.
    struct Desk {
        screen: RefCell<Screen>,
        refuses: Cell<bool>,
        paused: bool,
        did: RefCell<Vec<String>>,
        told: RefCell<Vec<Option<Told>>>,
    }

    impl Desk {
        fn with(nits: f64) -> Self {
            Self {
                screen: RefCell::new(Screen::new("TV".into(), true, false, Some(nits))),
                refuses: Cell::new(false),
                paused: false,
                did: RefCell::default(),
                told: RefCell::default(),
            }
        }
        fn did(&self, what: impl Into<String>) {
            self.did.borrow_mut().push(what.into());
        }
    }

    impl World for &Desk {
        fn screen(&self) -> Option<Found> {
            Some(Found {
                path: "tv".into(),
                screen: self.screen.borrow().clone(),
            })
        }
        fn set_hdr(&self, path: &str, on: bool) -> bool {
            self.did(format!("{path} {on}"));
            if !self.refuses.get() {
                self.screen.borrow_mut().on = on;
            }
            !self.refuses.get()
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
        fn note(&self, path: Option<&str>) {
            self.did(format!("note {path:?}"));
        }
        fn tell(&self, told: Option<Told>) {
            self.told.borrow_mut().push(told);
        }
    }

    /// Everything said at once, and then the player closed.
    fn after(desk: &Desk, words: impl IntoIterator<Item = Word>) -> Vec<String> {
        let (says, hears) = channel();
        words.into_iter().for_each(|w| says.send(w).unwrap());
        drop(says);
        SmartHdr::new(desk).run(&hears);
        desk.did.take()
    }

    fn film(film: Option<Hdr>, shown: bool) -> Word {
        Word::Film { film, shown }
    }

    const ON: [&str; 5] = ["hold", "note Some(\"tv\")", "tv true", "settle", "go on"];
    const OFF: [&str; 2] = ["tv false", "note None"];

    #[test]
    fn a_film_turns_hdr_on_and_leaving_turns_it_off() {
        let desk = Desk::with(800.0);
        let words = [
            Word::Opening,
            Word::Wish(Some(true)),
            film(Some(Hdr::Hdr10Plus), false),
            // mpv follows the screen by itself.
            film(Some(Hdr::Hdr10Plus), true),
            Word::Stopped,
        ];
        assert_eq!(after(&desk, words), [&ON[..], &OFF].concat());
        let told = desk.told.take();
        let last = told.last().unwrap().as_ref().unwrap();
        assert!(last.shown && !last.offer && last.screen.as_ref().unwrap().on);
    }

    #[test]
    fn it_stays_on_from_one_film_to_the_next() {
        let desk = Desk::with(800.0);
        let words = [
            Word::Wish(Some(true)),
            film(Some(Hdr::DolbyVision), false),
            Word::Stopped,
            Word::Opening,
            film(Some(Hdr::Hdr10), true),
            // One in SDR too: it shows as well, and the screen doesn't go dark twice.
            Word::Opening,
            film(None, true),
        ];
        assert_eq!(after(&desk, words), [&ON[..], &OFF].concat());
        assert_eq!(desk.told.take().last(), Some(&None));
    }

    #[test]
    fn nothing_changes_before_the_person_says_so() {
        let desk = Desk::with(800.0);
        assert!(after(&desk, [film(Some(Hdr::Hdr10), false)]).is_empty());
        assert!(desk.told.take()[0].as_ref().unwrap().offer);
        // Asked, they said no.
        let no = [Word::Wish(Some(false)), film(Some(Hdr::Hdr10), false)];
        assert!(after(&desk, no).is_empty());
        assert!(!desk.told.take()[0].as_ref().unwrap().offer);
        // Said during the film, yes is for this one already.
        let yes = [film(Some(Hdr::Hdr10), false), Word::Wish(Some(true))];
        assert_eq!(after(&desk, yes), [&ON[..], &OFF].concat());
    }

    #[test]
    fn a_dim_screen_and_a_film_without_hdr_are_left_alone() {
        let dim = Desk::with(248.4);
        let words = [Word::Wish(Some(true)), film(Some(Hdr::Hdr10), false)];
        assert!(after(&dim, words).is_empty());
        assert!(!dim.told.take()[0].as_ref().unwrap().offer);
        let bright = Desk::with(800.0);
        assert!(after(&bright, [Word::Wish(Some(true)), film(None, false)]).is_empty());
        // Already on in Windows: it is the person's, and stays.
        bright.screen.borrow_mut().on = true;
        let words = [Word::Wish(Some(true)), film(Some(Hdr::Hdr10), true)];
        assert!(after(&bright, words).is_empty());
    }

    #[test]
    fn a_screen_that_refuses_keeps_the_film_going() {
        let desk = Desk::with(800.0);
        desk.refuses.set(true);
        let words = [Word::Wish(Some(true)), film(Some(Hdr::Hdr10), false)];
        let did = after(&desk, words);
        assert_eq!(
            did,
            ["hold", "note Some(\"tv\")", "tv true", "note None", "go on"]
        );
        // A film the person paused stays paused.
        let paused = Desk {
            paused: true,
            ..Desk::with(800.0)
        };
        let words = [Word::Wish(Some(true)), film(Some(Hdr::Hdr10), false)];
        assert!(!after(&paused, words).contains(&"go on".to_owned()));
    }

    #[test]
    fn what_a_crash_left_on_is_undone_once_the_screen_is_there() {
        let file = std::env::temp_dir().join(format!("tutio-hdr-{}", std::process::id()));
        std::fs::write(&file, "tv").unwrap();
        undo(&file, |path, on| {
            assert_eq!((path, on), ("tv", false));
            false
        });
        assert!(file.exists());
        undo(&file, |_, _| true);
        assert!(!file.exists());
    }

    /// As the page reads it.
    #[test]
    fn the_page_gets_the_film_and_the_screen() {
        let desk = Desk::with(800.0);
        after(&desk, [film(Some(Hdr::Hdr10Plus), false)]);
        let told = serde_json::to_value(&desk.told.take()[0]).unwrap();
        assert_eq!(
            told,
            serde_json::json!({
                "format": "hdr10Plus", "shown": false, "offer": true,
                "screen": {"name": "TV", "hdr": true, "on": false, "nits": 800.0, "gains": true},
            })
        );
    }
}
