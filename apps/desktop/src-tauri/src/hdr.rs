//! What Tutio changes of the screen for a film, if the person said it may, and undoes when they
//! leave the player:
//!
//! - Smart HDR (docs/smart-hdr.md): an HDR film on a screen that shows HDR, with HDR off in Windows.
//!   What a screen is worth is `tutio_core::hdr`'s rule; the page shows what came of it.
//! - Frame Rate Matching (docs/frame-rate-matching.md): in full screen, the screen at the film's
//!   own rate. Which one that is, is `tutio_core::rate`'s rule.
//!
//! All of it happens on one thread: either takes a second or more, which neither mpv nor the page
//! can wait for.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tutio_player::{Hdr, Player, PlayerEvent};
use tutio_shell::hdr::Screen;
use tutio_shell::rate;

use crate::screen::{self, Found};

/// The screen stays as it is this long after a film stops, or leaves full screen: another one may be
/// opening, or the same one come back.
const LINGER: Duration = Duration::from_secs(3);
/// A screen that couldn't go back after the film (the computer was locked, a TV was off) is asked
/// again this often.
const AGAIN: Duration = Duration::from_secs(30);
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
        fps: Option<f64>,
    },
    /// Whether Tutio may turn HDR on; `None`: the person was never asked.
    Wish(Option<bool>),
    /// Whether the screen may go to the film's rate.
    MatchRate(bool),
    /// Whether the film fills the screen: in a window, the rest of the desktop is in use too.
    Full(bool),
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

/// What is done to the world, for the tests to stand in for.
trait World {
    /// The screen the film is on.
    fn screen(&self) -> Option<Found>;
    fn set_hdr(&self, path: &str, on: bool) -> bool;
    /// `None`: back to the person's own.
    fn set_rate(&self, path: &str, rate: Option<u32>) -> bool;
    /// Holds the film while the screen is dark; whether it was going on.
    fn hold(&self) -> bool;
    fn go_on(&self);
    /// The screen shows its picture again, and the one at `hdr` is in HDR.
    fn settle(&self, hdr: Option<&str>);
    /// The screens noted as turned on.
    fn noted(&self) -> Vec<String>;
    fn note(&self, paths: &[String]);
    fn tell(&self, told: Option<Told>);
    /// The screen went to this rate for the film.
    fn tell_rate(&self, rate: u32);
}

/// A screen Tutio has at a film's rate. Nothing is noted of it: should Tutio end without undoing it,
/// Windows does.
struct Rated {
    path: String,
    /// What the person has it at.
    usual: u32,
    rate: u32,
}

/// The film that is open.
#[derive(Default)]
struct Film {
    /// What the player said of it last: its HDR, whether that is shown, and its frames a second.
    told: Option<(Option<Hdr>, bool, Option<f64>)>,
    /// Its screen's HDR was seen to: turned on for it, or off by the person while it played. Once a
    /// film, or nobody could turn it off in Windows with one playing.
    seen_to: bool,
}

struct Screens<W> {
    world: W,
    linger: Duration,
    again: Duration,
    wish: Option<bool>,
    matches: bool,
    full: bool,
    /// None between one that stopped and the next: a late word of it changes nothing.
    film: Option<Film>,
    /// The screens Tutio turned HDR on for and has still to put back; the note says the same. One
    /// unplugged meanwhile stays here until it is back.
    owed: Vec<String>,
    rated: Option<Rated>,
}

impl<W: World> Screens<W> {
    fn new(world: W) -> Self {
        Self {
            linger: LINGER,
            again: AGAIN,
            wish: None,
            matches: false,
            full: false,
            film: None,
            owed: world.noted(),
            rated: None,
            world,
        }
    }

    fn hear_film(&mut self, format: Option<Hdr>, shown: bool, fps: Option<f64>) {
        let Some(film) = &mut self.film else {
            return;
        };
        let was = film.told.replace((format, shown, fps));
        if was.is_some_and(|(_, was_shown, _)| was_shown) && !shown {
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
        let Some((format, shown, fps)) = film.told else {
            return;
        };
        let here = self.world.screen();
        let could = format
            .and(here.as_ref())
            .filter(|f| !shown && !film.seen_to && !f.screen.on && f.screen.gains);
        let offer = could.is_some() && self.wish.is_none();
        let turns_on = could
            .filter(|_| self.wish == Some(true))
            .map(|f| f.path.clone());
        film.seen_to |= turns_on.is_some();
        let rated = here.as_ref().and_then(|found| self.rate_for(fps?, found));
        // By the screen itself: Windows sets it up anew when it was gone, or its HDR is switched.
        let new_rate = match (&rated, &here) {
            (Some(rated), Some(here)) => rated.rate != here.rate,
            _ => self.rated.is_some(),
        };
        if turns_on.is_some() || new_rate {
            if turns_on.is_some() {
                // The film was moved to another screen, and opened again.
                self.put_back();
            }
            // Once for both.
            let going = self.world.hold();
            let in_hdr = turns_on.filter(|path| self.turn_on(path));
            // Last, and the same one again too: HDR sets the screen up anew.
            let did = self.set_rate(rated);
            if in_hdr.is_some() || did {
                self.world.settle(in_hdr.as_deref());
            }
            if going {
                self.world.go_on();
            }
            if let Some(rated) = self.rated.as_ref().filter(|_| new_rate && did) {
                self.world.tell_rate(rated.rate);
            }
        }
        let screen = here.map(|f| f.screen);
        self.world.tell(format.map(|format| Told {
            format,
            shown,
            screen,
            offer,
        }));
    }

    /// The rate the screen `here` is to be at, for a film of `fps`. `None`: the person's own.
    fn rate_for(&self, fps: f64, here: &Found) -> Option<Rated> {
        if !self.matches || !self.full {
            return None;
        }
        let ours = self.rated.as_ref().filter(|rated| rated.path == here.path);
        let usual = ours.map_or(here.rate, |rated| rated.usual);
        Some(Rated {
            path: here.path.clone(),
            usual,
            rate: rate::best(fps, usual, &here.rates)?,
        })
    }

    /// Whether the screen changed. Refused, the one it was at is still to undo.
    fn set_rate(&mut self, rated: Option<Rated>) -> bool {
        let other = |had: &Rated| rated.as_ref().is_none_or(|new| new.path != had.path);
        let mut did = false;
        if let Some(had) = self.rated.as_ref().filter(|had| other(had)) {
            did = self.world.set_rate(&had.path, None);
            if !did {
                return false;
            }
            self.rated = None;
        }
        if let Some(new) = rated
            && self.world.set_rate(&new.path, Some(new.rate))
        {
            did = true;
            self.rated = Some(new);
        }
        did
    }

    /// Whether Windows did.
    fn turn_on(&mut self, path: &str) -> bool {
        // Before the change: cut short in the middle, it is still undone at the next start.
        self.owed.retain(|p| p != path);
        self.owed.push(path.to_owned());
        self.world.note(&self.owed);
        let did = self.world.set_hdr(path, true);
        if !did {
            // Windows refuses while another desktop is in front (locked, a permission asked), and
            // still writes it down as the person's choice, for the next time it sets the screen up.
            self.put_back();
        }
        did
    }

    /// Whether a screen isn't as the person has it.
    fn changed(&self) -> bool {
        !self.owed.is_empty() || self.rated.is_some()
    }

    /// Every screen as the person has it.
    fn let_go(&mut self) {
        self.set_rate(None);
        self.put_back();
    }

    /// Every screen out of HDR that was. One that isn't there stays owed.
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
                Ok(Word::Opening) => {
                    self.film = Some(Film::default());
                    if self.full {
                        back_at = None;
                    }
                }
                Ok(Word::Film { film, shown, fps }) => self.hear_film(film, shown, fps),
                Ok(Word::Wish(wish)) => {
                    if std::mem::replace(&mut self.wish, wish) != wish {
                        self.look();
                    }
                }
                Ok(Word::MatchRate(matches)) => {
                    if std::mem::replace(&mut self.matches, matches) != matches {
                        self.look();
                    }
                }
                Ok(Word::Full(full)) => {
                    // Said at every step of a window being resized too.
                    if std::mem::replace(&mut self.full, full) != full && self.film.is_some() {
                        back_at = None;
                        if full {
                            self.look();
                        } else if self.rated.is_some() {
                            back_at = Some(Instant::now() + self.linger);
                        }
                    }
                }
                Ok(Word::Stopped) => {
                    self.film = None;
                    back_at = self.changed().then(|| Instant::now() + self.linger);
                }
                Ok(Word::LetGo(waits)) => {
                    (back_at, self.film) = (None, None);
                    self.let_go();
                    drop(waits);
                }
                Err(RecvTimeoutError::Timeout) => {
                    back_at = None;
                    match &self.film {
                        // Still on, in a window.
                        Some(film) if film.told.is_some() => self.look(),
                        // Still opening: there is no picture to hold.
                        Some(_) => drop(self.set_rate(None)),
                        None => {
                            self.let_go();
                            back_at = self.changed().then(|| Instant::now() + self.again);
                        }
                    }
                }
                Ok(Word::Closed(waits)) => break Some(waits),
                Err(RecvTimeoutError::Disconnected) => break None,
            }
        };
        self.let_go();
        waits
    }
}

struct Here {
    app: AppHandle,
    /// Tutio's, with mpv's inside. Kept: only the main thread can be asked for it, and that one may
    /// be waiting for this.
    window: Option<i64>,
    player: Player,
    /// The film is paused for the screen, and not by somebody ([`Keeper::pause_is_theirs`]).
    held: Arc<AtomicBool>,
}

impl World for Here {
    fn screen(&self) -> Option<Found> {
        screen::all(self.window, true).into_iter().next()
    }
    fn set_hdr(&self, path: &str, on: bool) -> bool {
        screen::set_hdr(path, on)
    }
    fn set_rate(&self, path: &str, rate: Option<u32>) -> bool {
        let did = screen::set_rate(path, rate);
        if did {
            screen::tell_mpv(self.window);
        }
        did
    }
    fn hold(&self) -> bool {
        // Before asking: whoever pauses it from here on takes it back.
        self.held.store(true, Ordering::SeqCst);
        let paused = self.player.get_property("pause").ok().flatten();
        let going = paused.as_deref() == Some("no");
        if !going {
            self.held.store(false, Ordering::SeqCst);
        }
        going && self.player.set_property("pause", "yes").is_ok()
    }
    fn go_on(&self) {
        if self.held.swap(false, Ordering::SeqCst) {
            let _ = self.player.set_property("pause", "no");
        }
    }
    fn settle(&self, hdr: Option<&str>) {
        let until = Instant::now() + TURNS_ON;
        while hdr.is_some_and(|path| !screen::in_hdr(path)) && Instant::now() < until {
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
        self.tell_page("hdr", serde_json::to_value(told).unwrap_or_default());
    }
    fn tell_rate(&self, rate: u32) {
        self.tell_page("screen-rate", rate::hertz(rate).into());
    }
}

impl Here {
    fn tell_page(&self, name: &str, value: serde_json::Value) {
        let name = name.into();
        let _ = self
            .app
            .emit("player", PlayerEvent::Property { name, value });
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

/// Starts it for `player`, in `window`, whose events already go to `words`.
pub fn keep(
    app: AppHandle,
    window: Option<i64>,
    player: Player,
    (words, heard): (Sender<Word>, Receiver<Word>),
) -> Keeper {
    let held = Arc::<AtomicBool>::default();
    follow_window(&app, words.clone());
    let here = Here {
        app,
        window,
        player,
        held: held.clone(),
    };
    std::thread::spawn(move || {
        // The player goes before the word that it is over.
        let waits = Screens::new(here).run(&heard);
        drop(waits);
    });
    Keeper { words, held }
}

/// Says whether the film fills the screen, now and as that changes. Minimized, it doesn't.
fn follow_window(app: &AppHandle, words: Sender<Word>) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let app = app.clone();
    let say = move || {
        let full = app.get_webview_window("main").is_some_and(|w| {
            w.is_fullscreen().unwrap_or_default() && !w.is_minimized().unwrap_or_default()
        });
        let _ = words.send(Word::Full(full));
    };
    say();
    window.on_window_event(move |event| {
        // So do a minimize and full screen arrive.
        if matches!(event, WindowEvent::Resized(_)) {
            say();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// A computer that writes down what happens to its screens.
    struct Desk {
        /// The one the film is on.
        path: Mutex<&'static str>,
        screen: Mutex<Screen>,
        /// Of the ones that aren't at 60.
        rates: Mutex<HashMap<String, u32>>,
        refuses: AtomicBool,
        paused: bool,
        noted: Mutex<Vec<String>>,
        did: Mutex<Vec<String>>,
        told: Mutex<Vec<Option<Told>>>,
    }

    impl Desk {
        fn with(nits: f64) -> Self {
            Self {
                path: Mutex::new("tv"),
                screen: Mutex::new(Screen::new("TV".into(), true, false, Some(nits))),
                rates: Mutex::default(),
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
        /// The window is dragged to another screen.
        fn moves(&self, path: &'static str, nits: f64) {
            *self.path.lock().unwrap() = path;
            *self.screen.lock().unwrap() = Screen::new("TV".into(), true, false, Some(nits));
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
            let path = *self.path.lock().unwrap();
            Some(Found {
                path: path.into(),
                screen: self.screen.lock().unwrap().clone(),
                rate: *self.rates.lock().unwrap().get(path).unwrap_or(&60),
                rates: vec![23, 24, 25, 50, 60],
            })
        }
        fn set_rate(&self, path: &str, rate: Option<u32>) -> bool {
            self.did(rate.map_or(format!("{path} usual"), |rate| format!("{path} {rate}")));
            let does = !self.refuses.load(Ordering::SeqCst);
            if does {
                let rate = rate.unwrap_or(60);
                self.rates.lock().unwrap().insert(path.into(), rate);
            }
            does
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
        fn settle(&self, hdr: Option<&str>) {
            self.did(hdr.map_or("settle".into(), |path| format!("settle {path}")));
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
        fn tell_rate(&self, rate: u32) {
            self.did(format!("say {rate}"));
        }
    }

    /// Everything said at once, and then the player closed.
    fn after(desk: &Desk, words: impl IntoIterator<Item = Word>) -> Vec<String> {
        let (says, hears) = channel();
        words.into_iter().for_each(|w| says.send(w).unwrap());
        drop(says);
        Screens::new(desk).run(&hears);
        std::mem::take(&mut desk.did.lock().unwrap())
    }

    /// The player goes on while `talk` says things to it, and looks at what came of each.
    fn meanwhile(desk: &Desk, linger: Duration, talk: impl FnOnce(&dyn Fn(Word) -> Vec<String>)) {
        meanwhile_again(desk, linger, AGAIN, talk);
    }

    fn meanwhile_again(
        desk: &Desk,
        linger: Duration,
        again: Duration,
        talk: impl FnOnce(&dyn Fn(Word) -> Vec<String>),
    ) {
        let (says, hears) = channel();
        // `says` goes in: a check that fails ends the player too.
        std::thread::scope(move |s| {
            s.spawn(move || {
                let mut screens = Screens::new(desk);
                (screens.linger, screens.again) = (linger, again);
                screens.run(&hears);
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
        let fps = Some(30.0);
        Word::Film { film, shown, fps }
    }

    /// One with no HDR.
    fn film_at(fps: f64) -> Word {
        Word::Film {
            film: None,
            shown: false,
            fps: Some(fps),
        }
    }

    /// A person who wants the screen at the film's rate opens one, in full screen.
    fn matches(fps: f64) -> [Word; 4] {
        let wants = Word::MatchRate(true);
        [wants, Word::Full(true), Word::Opening, film_at(fps)]
    }

    /// A person who said yes opens a film in HDR.
    fn begins() -> [Word; 3] {
        let yes = Word::Wish(Some(true));
        [yes, Word::Opening, film(Some(Hdr::Hdr10Plus), false)]
    }

    const ON: [&str; 5] = ["hold", "note tv", "tv true", "settle tv", "go on"];
    const OFF: [&str; 2] = ["tv false", "note "];
    const TO_24: [&str; 5] = ["hold", "tv 23", "settle", "go on", "say 23"];
    const BACK_IN_THE_FILM: [&str; 4] = ["hold", "tv usual", "settle", "go on"];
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

    #[test]
    fn the_screen_goes_to_the_films_rate_and_leaving_gives_it_back() {
        let desk = Desk::with(248.4);
        let words = matches(23.976).into_iter().chain([Word::Stopped]);
        assert_eq!(after(&desk, words), [&TO_24[..], &["tv usual"]].concat());
        // One the screen shows well as it is.
        assert!(after(&desk, matches(30.0)).is_empty());
        // The player closes in the middle.
        assert_eq!(after(&desk, matches(25.0)).last().unwrap(), "tv usual");
        // Nor in a window, nor before the person says so.
        for without in 0..2 {
            let words = matches(23.976).into_iter().enumerate();
            let words = words.filter(|(n, _)| *n != without).map(|(_, w)| w);
            assert!(after(&desk, words).is_empty(), "{without}");
        }
    }

    #[test]
    fn out_of_full_screen_the_rate_goes_back_a_while_later() {
        let desk = Desk::with(248.4);
        meanwhile(&desk, AT_ONCE, |say| {
            matches(23.976).into_iter().for_each(|w| drop(say(w)));
            assert_eq!(say(Word::Full(false)), BACK_IN_THE_FILM);
            // Again, and with nothing to do for a window being resized.
            assert!(say(Word::Full(false)).is_empty());
            assert_eq!(say(Word::Full(true)), TO_24);
        });
        meanwhile(&desk, IN_A_WHILE, |say| {
            matches(23.976).into_iter().for_each(|w| drop(say(w)));
            assert!(say(Word::Full(false)).is_empty());
            assert!(say(Word::Full(true)).is_empty(), "it was back in time");
        });
    }

    #[test]
    fn from_one_film_to_the_next_the_rate_only_changes_if_theirs_do() {
        let desk = Desk::with(248.4);
        meanwhile(&desk, IN_A_WHILE, |say| {
            matches(23.976).into_iter().for_each(|w| drop(say(w)));
            say(Word::Stopped);
            say(Word::Opening);
            assert!(say(film_at(23.976)).is_empty());
            // Straight to the next one's, and by what the person has: 50 is nearer to 60 than 25.
            say(Word::Opening);
            let to_50 = ["hold", "tv 50", "settle", "go on", "say 50"];
            assert_eq!(say(film_at(25.0)), to_50);
            say(Word::Opening);
            assert_eq!(say(film_at(30.0)), BACK_IN_THE_FILM);
            // The next one is in a window.
            say(Word::Opening);
            assert_eq!(say(film_at(23.976)), TO_24);
            say(Word::Stopped);
            say(Word::Full(false));
            say(Word::Opening);
            assert_eq!(say(film_at(23.976)), BACK_IN_THE_FILM);
        });
    }

    #[test]
    fn hdr_and_the_rate_change_in_one_go() {
        let desk = Desk::with(800.0);
        let (film, fps) = (Some(Hdr::Hdr10), Some(23.976));
        let words = [
            Word::Wish(Some(true)),
            Word::MatchRate(true),
            Word::Full(true),
            Word::Opening,
            Word::Film {
                film,
                shown: false,
                fps,
            },
        ];
        let once = [
            "hold",
            "note tv",
            "tv true",
            "tv 23",
            "settle tv",
            "go on",
            "say 23",
        ];
        let back = ["tv usual", "tv false", "note "];
        assert_eq!(after(&desk, words), [&once[..], &back].concat());
    }

    #[test]
    fn a_screen_that_keeps_its_rate_keeps_the_film_going() {
        let desk = Desk::with(248.4);
        desk.refuses(true);
        assert_eq!(after(&desk, matches(23.976)), ["hold", "tv 23", "go on"]);
    }

    /// The computer was locked when the film stopped.
    #[test]
    fn a_rate_that_couldnt_go_back_goes_later() {
        let desk = Desk::with(248.4);
        meanwhile(&desk, AT_ONCE, |say| {
            matches(23.976).into_iter().for_each(|w| drop(say(w)));
            desk.refuses(true);
            // Nor does it go to the next film's: it stays at the one it has, still to undo.
            say(Word::Opening);
            assert_eq!(say(film_at(25.0)), ["hold", "tv 50", "go on"]);
            assert_eq!(say(Word::Stopped), ["tv usual"]);
            desk.refuses(false);
            // What the person has is still known: 30 is shown well at 60.
            say(Word::Opening);
            assert_eq!(say(film_at(30.0)), BACK_IN_THE_FILM);
        });
    }

    /// The next episode is still opening: nothing says yet what it is, and nobody waits for it.
    #[test]
    fn out_of_full_screen_while_a_film_opens_the_rate_goes_back_too() {
        let desk = Desk::with(248.4);
        meanwhile(&desk, AT_ONCE, |say| {
            matches(23.976).into_iter().for_each(|w| drop(say(w)));
            assert!(say(Word::Opening).is_empty());
            assert_eq!(say(Word::Full(false)), ["tv usual"]);
            assert!(say(film_at(23.976)).is_empty(), "it is in a window");
        });
        // The other way around: out of full screen, and the next one opens before the rate is back.
        let soon = Duration::from_millis(300);
        meanwhile(&desk, soon, |say| {
            matches(23.976).into_iter().for_each(|w| drop(say(w)));
            say(Word::Full(false));
            say(Word::Opening);
            std::thread::sleep(soon);
            assert_eq!(*desk.did.lock().unwrap(), ["tv usual"]);
        });
    }

    /// Whatever Windows did to it meanwhile: it was off at its button, or its HDR was switched.
    #[test]
    fn a_screen_that_lost_the_films_rate_goes_to_it_again() {
        let desk = Desk::with(248.4);
        meanwhile(&desk, IN_A_WHILE, |say| {
            matches(23.976).into_iter().for_each(|w| drop(say(w)));
            desk.rates.lock().unwrap().clear();
            say(Word::Opening);
            assert_eq!(say(film_at(23.976)), TO_24);
        });
    }

    #[test]
    fn a_film_taken_to_another_screen_counts_once_it_is_full() {
        // Its rate: the screen it was on goes back first.
        let desk = Desk::with(248.4);
        meanwhile(&desk, IN_A_WHILE, |say| {
            matches(23.976).into_iter().for_each(|w| drop(say(w)));
            say(Word::Full(false));
            desk.moves("desk", 248.4);
            let moved = ["hold", "tv usual", "desk 23", "settle", "go on", "say 23"];
            assert_eq!(say(Word::Full(true)), moved);
        });
        // And HDR, with the rates left alone.
        let desk = Desk::with(248.4);
        meanwhile(&desk, IN_A_WHILE, |say| {
            begins().into_iter().for_each(|w| drop(say(w)));
            desk.moves("tv", 800.0);
            assert_eq!(say(Word::Full(true)), ON);
            say(Word::Full(false));
            assert!(say(Word::Full(true)).is_empty(), "seen to");
        });
    }

    /// Nobody opens another film: the computer was locked right after the last one.
    #[test]
    fn a_screen_that_couldnt_go_back_is_asked_again_by_itself() {
        let desk = Desk::with(800.0);
        let again = Duration::from_millis(400);
        meanwhile_again(&desk, AT_ONCE, again, |say| {
            say(Word::MatchRate(true));
            say(Word::Full(true));
            begins().into_iter().for_each(|w| drop(say(w)));
            say(film_at(23.976));
            desk.refuses(true);
            assert_eq!(say(Word::Stopped), ["tv usual", "tv false"]);
            desk.refuses(false);
            std::thread::sleep(again);
            let did = std::mem::take(&mut *desk.did.lock().unwrap());
            assert_eq!(did, ["tv usual", "tv false", "note "]);
            std::thread::sleep(again * 2);
            assert!(desk.did.lock().unwrap().is_empty(), "once it is back");
        });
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
                "screen": {"name": "TV", "hdr": true, "on": false, "nits": 800.0, "gains": true, "adapts": false},
            })
        );
    }
}
