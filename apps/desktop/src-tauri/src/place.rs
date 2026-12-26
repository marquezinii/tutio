//! Where the window was: Tutio opens at the size and place it was left at, maximized or not.
//! They belong to this computer and its screens, so they live in a small file in the app's local
//! folder, away from the settings, the backups and the sync.
//!
//! Noted while the window is an ordinary one (not minimized, maximized or full screen), kept when
//! another window takes over and when this one closes.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::utils::config::WindowConfig;
use tauri::{
    AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};

const FILE: &str = "window.json";
/// The page's own bar, the window's only handle (`--topbar-h`): a window is on a screen when some
/// of it is.
const BAR: f64 = 60.0;

/// The window as it was seen, in physical pixels.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Place {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    /// How far left of and above that Windows counts the window from: an invisible border.
    border: (i32, i32),
    /// The scale of the screen it was on.
    scale: f64,
    /// Maximized over the rest, which is what it goes back to.
    maximized: bool,
}

/// What a screen leaves for windows (without the taskbar), in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
}

/// A window to open: the corner Windows counts from, the size of what is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fitted {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    on: Screen,
}

impl From<&Monitor> for Screen {
    fn from(monitor: &Monitor) -> Self {
        let area = monitor.work_area();
        Self {
            x: area.position.x,
            y: area.position.y,
            width: area.size.width,
            height: area.size.height,
            scale: monitor.scale_factor(),
        }
    }
}

/// `place` on the screens there are now. `None`: none of them shows its bar any more (a screen
/// that was unplugged), and the window opens as if for the first time. `smallest`: the least the
/// window takes, at a scale of 1.
fn fit(place: &Place, screens: &[Screen], smallest: (f64, f64)) -> Option<Fitted> {
    // A file somebody damaged is no reason to divide by zero.
    if !(0.5..=10.0).contains(&place.scale) {
        return None;
    }
    let bar = (BAR * place.scale) as i64;
    let shared = |s: &Screen| {
        let along = |at: i32, size: i64, from: i32, room: u32| {
            let (at, from) = (i64::from(at), i64::from(from));
            ((at + size).min(from + i64::from(room)) - at.max(from)).max(0)
        };
        along(place.x, place.width.into(), s.x, s.width) * along(place.y, bar, s.y, s.height)
    };
    let on = *screens.iter().max_by_key(|s| shared(s))?;
    if shared(&on) == 0 {
        return None;
    }
    // The same size to the eye when the screen's scale changed.
    let ratio = on.scale / place.scale;
    let size = |size: u32, room: u32, least: f64| {
        let fits = (f64::from(size) * ratio).round().min(f64::from(room));
        fits.max((least * on.scale).round()) as u32
    };
    let width = size(place.width, on.width, smallest.0);
    let height = size(place.height, on.height, smallest.1);
    let at = |at: i32, size: u32, from: i32, room: u32| {
        let last = i64::from(from) + (i64::from(room) - i64::from(size)).max(0);
        i64::from(at).clamp(from.into(), last) as i32
    };
    let border = |b: i32| (f64::from(b) * ratio).round() as i32;
    Some(Fitted {
        x: at(place.x, width, on.x, on.width).saturating_sub(border(place.border.0)),
        // Never above the screen: Windows would put it wherever it likes.
        y: at(place.y, height, on.y, on.height)
            .saturating_sub(border(place.border.1))
            .max(on.y),
        width,
        height,
        on,
    })
}

impl Place {
    /// Maximized on another screen than the one it goes back to (Win+Shift+arrow): that one, then.
    fn maximized_on(mut self, screen: &Screen) -> Self {
        self.maximized = true;
        let on = fit(&self, std::slice::from_ref(screen), (0.0, 0.0));
        if on.is_none() {
            let middle = |from: i32, room: u32, size: u32| {
                let spare = (i64::from(room) - i64::from(size)).max(0);
                (i64::from(from) + spare / 2) as i32
            };
            self.x = middle(screen.x, screen.width, self.width);
            self.y = middle(screen.y, screen.height, self.height);
        }
        self
    }
}

/// Where it is now, and what the file says.
struct Known {
    now: Option<Place>,
    kept: Option<Place>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known {
    now: None,
    kept: None,
});

fn file(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_local_data_dir().ok()?.join(FILE))
}

fn read(file: &Path) -> Option<Place> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// The app's window, where it was left ([`tutio_shell::Platform::open_window`]).
pub fn open_window(app: &AppHandle, config: &WindowConfig) -> tauri::Result<WebviewWindow> {
    let kept = file(app).and_then(|f| read(&f));
    let smallest = (
        config.min_width.unwrap_or_default(),
        config.min_height.unwrap_or_default(),
    );
    let screens: Vec<Screen> = app.available_monitors()?.iter().map(Screen::from).collect();
    let fitted = kept.and_then(|place| Some((place, fit(&place, &screens, smallest)?)));
    let window = match fitted {
        Some((place, at)) => {
            let window =
                WebviewWindowBuilder::from_config(app, &placed(config, &at, place.maximized))?
                    .build()?;
            if let Err(e) = settle(&window, &at, place.maximized) {
                tracing::warn!(error = %e, "could not put the window back where it was");
            }
            window
        }
        None => WebviewWindowBuilder::from_config(app, config)?.build()?,
    };
    *KNOWN.lock().unwrap() = Known {
        now: fitted.map(|(place, _)| place),
        kept,
    };
    if let Err(e) = note(&window.as_ref().window()) {
        tracing::warn!(error = %e, "could not tell where the window is");
    }
    Ok(window)
}

/// `config` with the window at `at`: built there, it never shows anywhere else first.
fn placed(config: &WindowConfig, at: &Fitted, maximized: bool) -> WindowConfig {
    let mut config = config.clone();
    config.center = false;
    config.prevent_overflow = None;
    config.x = Some(f64::from(at.x) / at.on.scale);
    config.y = Some(f64::from(at.y) / at.on.scale);
    config.width = f64::from(at.width) / at.on.scale;
    config.height = f64::from(at.height) / at.on.scale;
    config.maximized = maximized;
    config
}

/// A window is asked for in pixels before scaling, which among screens of different scales can
/// name two places: moved, when it opened on the wrong one.
fn settle(window: &WebviewWindow, at: &Fitted, maximized: bool) -> tauri::Result<()> {
    let on = window.current_monitor()?;
    if on.is_none_or(|m| Screen::from(&m) == at.on) {
        return Ok(());
    }
    if maximized {
        window.unmaximize()?;
    }
    window.set_position(PhysicalPosition::new(at.x, at.y))?;
    window.set_size(PhysicalSize::new(at.width, at.height))?;
    if maximized {
        window.maximize()?;
    }
    Ok(())
}

/// `Builder::on_window_event`.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            // The next one tells.
            let _ = note(window);
        }
        // Windows shutting down closes no window: it only takes over.
        WindowEvent::Focused(false) | WindowEvent::Destroyed => keep(window.app_handle()),
        _ => {}
    }
}

fn note(window: &Window) -> tauri::Result<()> {
    if window.is_minimized()? || window.is_fullscreen()? {
        return Ok(());
    }
    // The window is asked before the lock is taken: the main thread answers for it, and may be
    // waiting for the lock itself.
    if is_maximized(window)? {
        let screen = window.current_monitor()?;
        let mut known = KNOWN.lock().unwrap();
        if let (Some(place), Some(screen)) = (known.now, screen) {
            known.now = Some(place.maximized_on(&Screen::from(&screen)));
        }
        return Ok(());
    }
    let (seen, corner) = (window.inner_position()?, window.outer_position()?);
    let size = window.inner_size()?;
    if size.width == 0 || size.height == 0 {
        return Ok(());
    }
    let place = Place {
        x: seen.x,
        y: seen.y,
        width: size.width,
        height: size.height,
        border: (seen.x - corner.x, seen.y - corner.y),
        scale: window.scale_factor()?,
        maximized: false,
    };
    KNOWN.lock().unwrap().now = Some(place);
    Ok(())
}

/// Asked of Windows: Tauri learns it only after telling that the window moved, and the place of a
/// window that has just been maximized would be noted as an ordinary one.
#[cfg(windows)]
fn is_maximized(window: &Window) -> tauri::Result<bool> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsZoomed;
    let hwnd = HWND(window.hwnd()?.0);
    // SAFETY: only asks about a window, which may even be gone.
    Ok(unsafe { IsZoomed(hwnd) }.as_bool())
}

#[cfg(not(windows))]
fn is_maximized(window: &Window) -> tauri::Result<bool> {
    window.is_maximized()
}

/// Writes down where the window is (synchronous: the process may end right after).
pub fn keep(app: &AppHandle) {
    let mut known = KNOWN.lock().unwrap();
    if known.now.is_none() || known.now == known.kept {
        return;
    }
    let Some(file) = file(app) else { return };
    match write(&file, known.now.as_ref()) {
        Ok(()) => known.kept = known.now,
        Err(e) => tracing::warn!(error = %e, "could not note where the window is"),
    }
}

fn write(file: &Path, place: Option<&Place>) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, serde_json::to_vec(&place)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALLEST: (f64, f64) = (960.0, 600.0);
    /// 1920x1080 at 100%, a taskbar of 48 at the bottom.
    const DESK: Screen = Screen {
        x: 0,
        y: 0,
        width: 1920,
        height: 1032,
        scale: 1.0,
    };
    /// A 4K television on its right, at 200%.
    const TV: Screen = Screen {
        x: 1920,
        y: 0,
        width: 3840,
        height: 2160,
        scale: 2.0,
    };

    fn at(x: i32, y: i32, width: u32, height: u32) -> Place {
        Place {
            x,
            y,
            width,
            height,
            border: (8, 1),
            scale: 1.0,
            maximized: false,
        }
    }

    /// What is seen of `f`: left, top, width, height.
    fn seen(f: Fitted, border: (i32, i32)) -> (i32, i32, u32, u32) {
        (f.x + border.0, f.y + border.1, f.width, f.height)
    }

    #[test]
    fn a_window_comes_back_exactly_where_it_was() {
        let place = at(300, 120, 1200, 700);
        let got = fit(&place, &[DESK, TV], SMALLEST).unwrap();
        assert_eq!(seen(got, place.border), (300, 120, 1200, 700));
        assert_eq!(got.on, DESK);
        // On the other screen, in its own pixels.
        let place = Place {
            scale: 2.0,
            border: (15, 2),
            ..at(2400, 300, 2400, 1400)
        };
        let got = fit(&place, &[DESK, TV], SMALLEST).unwrap();
        assert_eq!(seen(got, place.border), (2400, 300, 2400, 1400));
        assert_eq!(got.on, TV);
        // Snapped to the left half of the screen: its border is off it, as Windows does.
        let place = at(0, 1, 960, 1031);
        let got = fit(&place, &[DESK], SMALLEST).unwrap();
        assert_eq!((got.x, got.y, got.width), (-8, 0, 960));
    }

    #[test]
    fn a_screen_that_is_gone_gives_the_window_back_to_the_default_place() {
        let on_tv = at(2400, 300, 2400, 1400);
        assert_eq!(fit(&on_tv, &[DESK], SMALLEST), None);
        assert_eq!(fit(&on_tv, &[], SMALLEST), None);
        // Below the screen's edge, or its bar above it: nothing to grab it by.
        assert_eq!(fit(&at(300, 1040, 1200, 700), &[DESK], SMALLEST), None);
        assert_eq!(fit(&at(300, -60, 1200, 700), &[DESK], SMALLEST), None);
    }

    #[test]
    fn a_window_partly_outside_is_brought_in_whole() {
        let got = fit(&at(1500, 600, 1200, 700), &[DESK], SMALLEST).unwrap();
        assert_eq!(seen(got, (8, 1)), (720, 332, 1200, 700));
        let got = fit(&at(-900, -20, 1200, 700), &[DESK], SMALLEST).unwrap();
        // Its corner is never above the screen, or Windows would choose the place.
        assert_eq!((got.x, got.y), (-8, 0));
        // Half on each screen: the one with more of its bar.
        let got = fit(&at(1700, 100, 1200, 700), &[DESK, TV], SMALLEST).unwrap();
        assert_eq!(got.on, TV);
    }

    #[test]
    fn another_scale_keeps_the_size_to_the_eye() {
        // The same screen, now at 125%: 1000x640 becomes 1250x800.
        let now = Screen {
            scale: 1.25,
            ..DESK
        };
        let got = fit(&at(100, 100, 1000, 640), &[now], SMALLEST).unwrap();
        assert_eq!((got.width, got.height), (1250, 800));
        assert_eq!((got.x, got.y), (90, 99), "its border grew too");
    }

    #[test]
    fn a_window_larger_than_the_screen_shrinks_to_it() {
        // From a large screen that a small one took the place of.
        let small = Screen {
            width: 1366,
            height: 720,
            ..DESK
        };
        let got = fit(&at(200, 100, 2400, 1300), &[small], SMALLEST).unwrap();
        assert_eq!(seen(got, (8, 0)), (0, 0, 1366, 720));
        // One smaller than the least the window takes: from its corner, so the bar's left is in.
        let tiny = Screen {
            width: 800,
            height: 500,
            ..DESK
        };
        let got = fit(&at(200, 100, 1200, 700), &[tiny], SMALLEST).unwrap();
        assert_eq!(seen(got, (8, 0)), (0, 0, 960, 600));
    }

    #[test]
    fn a_damaged_note_is_no_place_at_all() {
        for scale in [0.0, -1.0, 1e300] {
            let place = Place {
                scale,
                ..at(300, 120, 1200, 700)
            };
            assert_eq!(fit(&place, &[DESK], SMALLEST), None);
        }
        // As far as the numbers go.
        for (x, y) in [(i32::MAX, i32::MAX), (i32::MIN, i32::MIN)] {
            assert_eq!(fit(&at(x, y, u32::MAX, u32::MAX), &[DESK], SMALLEST), None);
        }
        let huge = fit(&at(0, 0, u32::MAX, u32::MAX), &[DESK, TV], SMALLEST).unwrap();
        assert!(huge.width <= TV.width && huge.height <= TV.height);

        let dir = std::env::temp_dir().join(format!("tutio-desk-place-{}", std::process::id()));
        let file = dir.join("nested").join(FILE);
        assert_eq!(read(&file), None, "the first time");
        let place = Place {
            maximized: true,
            ..at(-1900, 40, 1201, 701)
        };
        write(&file, Some(&place)).unwrap();
        assert_eq!(read(&file), Some(place));
        for text in ["", "null", "{", r#"{"x":1}"#, "[1,2,3]"] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(read(&file), None, "{text}");
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn maximized_it_goes_back_to_the_screen_it_was_last_on() {
        let place = at(300, 120, 1200, 700);
        // Where it was maximized: what it goes back to stays.
        let here = place.maximized_on(&DESK);
        assert_eq!(
            here,
            Place {
                maximized: true,
                ..place
            }
        );
        // Sent to the television with Win+Shift+arrow, which moves only the maximized window.
        let there = place.maximized_on(&TV);
        assert!(there.maximized);
        assert_eq!(fit(&there, &[DESK, TV], SMALLEST).unwrap().on, TV);
    }

    #[test]
    fn the_window_is_asked_for_in_the_screens_own_scale() {
        let config = WindowConfig {
            center: true,
            ..Default::default()
        };
        let at = Fitted {
            x: 2400,
            y: 300,
            width: 2400,
            height: 1400,
            on: TV,
        };
        let got = placed(&config, &at, true);
        assert_eq!((got.x, got.y), (Some(1200.0), Some(150.0)));
        assert_eq!((got.width, got.height), (1200.0, 700.0));
        assert!(got.maximized && !got.center && got.prevent_overflow.is_none());
    }
}
