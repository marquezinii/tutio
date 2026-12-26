//! Windows' own controls over the film: the keyboard's media keys, a headset's buttons, and the
//! panel in the volume flyout, the quick settings and the lock screen, with the title, the
//! episode and the poster. Only this computer shows it, and only while the player is open.
//!
//! The page says what plays (`media_controls`), and a button pressed goes back to it as a
//! `media-control` event under the name the browser's Media Session gives it, so both versions
//! run the same handlers of the player page. The next episode is therefore the one the page
//! offers to this profile, a kids one included.

use serde::Deserialize;
use tauri::AppHandle;

/// What the player page says is on (`None`, instead of one: nothing).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaPanel {
    /// The film's name, or the episode's.
    title: String,
    /// The series, for an episode.
    #[serde(default)]
    show: Option<String>,
    #[serde(default)]
    poster: Option<String>,
    /// There is a next episode to go to.
    next: bool,
    paused: bool,
}

/// Shows what is on, or nothing. Runs on the main thread, as the window does.
#[tauri::command]
pub fn media_controls(app: AppHandle, now: Option<MediaPanel>) {
    #[cfg(windows)]
    if let Err(e) = system::show(&app, now) {
        tracing::warn!(error = %e, "Windows' media controls: could not be changed");
    }
    #[cfg(not(windows))]
    let _ = (app, now);
}

/// The window is gone, and its controls with it: the next one gets its own.
pub fn window_closed() {
    #[cfg(windows)]
    system::forget();
}

#[cfg(windows)]
mod system {
    use std::sync::Mutex;

    use tauri::{AppHandle, Emitter, Manager, Url};
    use windows::Foundation::{TypedEventHandler, Uri};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
    };
    use windows::Storage::Streams::RandomAccessStreamReference;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
    use windows::core::{HSTRING, Result, factory};

    use super::MediaPanel;

    /// The main window's, made the first time there is something to show.
    static CONTROLS: Mutex<Option<Controls>> = Mutex::new(None);

    pub fn show(app: &AppHandle, now: Option<MediaPanel>) -> anyhow::Result<()> {
        let mut held = CONTROLS.lock().unwrap();
        if held.is_none() && now.is_some() {
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| anyhow::anyhow!("main window not found"))?;
            let app = app.clone();
            *held = Some(Controls::new(HWND(window.hwnd()?.0), move |action| {
                let _ = app.emit("media-control", action);
            })?);
        }
        if let Some(controls) = held.as_mut() {
            controls.show(now)?;
        }
        Ok(())
    }

    pub fn forget() {
        CONTROLS.lock().unwrap().take();
    }

    /// One window's controls.
    pub(super) struct Controls {
        system: SystemMediaTransportControls,
        pressed: i64,
        shown: Option<MediaPanel>,
    }

    impl Controls {
        /// `pressed` hears the buttons, on a thread of Windows' own.
        pub(super) fn new(
            window: HWND,
            pressed: impl Fn(&'static str) + Send + Sync + 'static,
        ) -> Result<Self> {
            let interop =
                factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
            // SAFETY: a live window of this process.
            let system: SystemMediaTransportControls = unsafe { interop.GetForWindow(window)? };
            let pressed =
                system.ButtonPressed(&TypedEventHandler::<_, Pressed>::new(move |_, args| {
                    if let Some(action) = action(args.ok()?.Button()?) {
                        pressed(action);
                    }
                    Ok(())
                }))?;
            Ok(Self {
                system,
                pressed,
                shown: None,
            })
        }

        pub(super) fn show(&mut self, now: Option<MediaPanel>) -> Result<()> {
            // Cleared every time: a film Windows took only in part isn't in `shown`.
            let Some(now) = now else {
                self.shown = None;
                return self.clear();
            };
            if self.shown.as_ref() == Some(&now) {
                return Ok(());
            }
            let system = &self.system;
            system.SetIsEnabled(true)?;
            system.SetIsPlayEnabled(true)?;
            system.SetIsPauseEnabled(true)?;
            system.SetIsRewindEnabled(true)?;
            system.SetIsFastForwardEnabled(true)?;
            system.SetIsNextEnabled(now.next)?;
            // Only what changed: the poster is fetched again with every update of the texts.
            let texts = |p: &MediaPanel| (p.title.clone(), p.show.clone(), p.poster.clone());
            if self.shown.as_ref().map(texts) != Some(texts(&now)) {
                let panel = system.DisplayUpdater()?;
                panel.ClearAll()?;
                panel.SetType(MediaPlaybackType::Video)?;
                let video = panel.VideoProperties()?;
                video.SetTitle(&HSTRING::from(&now.title))?;
                video.SetSubtitle(&HSTRING::from(now.show.as_deref().unwrap_or_default()))?;
                // An address Windows won't take costs the picture, not the keys.
                let picture = poster(now.poster.as_deref())
                    .and_then(|address| Uri::CreateUri(&HSTRING::from(address)).ok())
                    .and_then(|uri| RandomAccessStreamReference::CreateFromUri(&uri).ok());
                if let Some(picture) = picture {
                    panel.SetThumbnail(&picture)?;
                }
                panel.Update()?;
            }
            system.SetPlaybackStatus(if now.paused {
                MediaPlaybackStatus::Paused
            } else {
                MediaPlaybackStatus::Playing
            })?;
            self.shown = Some(now);
            Ok(())
        }

        /// Nothing left to read, and the keys are another app's again.
        fn clear(&self) -> Result<()> {
            let panel = self.system.DisplayUpdater()?;
            panel.ClearAll()?;
            panel.Update()?;
            self.system.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            self.system.SetIsEnabled(false)
        }
    }

    impl Drop for Controls {
        fn drop(&mut self) {
            let _ = self.system.RemoveButtonPressed(self.pressed);
            let _ = self.clear();
        }
    }

    /// A button by its Media Session name; none for those Tutio doesn't offer.
    pub(super) fn action(button: Button) -> Option<&'static str> {
        match button {
            Button::Play => Some("play"),
            Button::Pause => Some("pause"),
            Button::Next => Some("nexttrack"),
            Button::Rewind => Some("seekbackward"),
            Button::FastForward => Some("seekforward"),
            _ => None,
        }
    }

    /// The poster's address comes from an add-on, and Windows itself fetches it: only https, as
    /// anything else could reach a file or a server at home.
    pub(super) fn poster(address: Option<&str>) -> Option<String> {
        let url = Url::parse(address?).ok()?;
        (url.scheme() == "https").then(|| url.into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Sessions,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Media::SystemMediaTransportControlsButton as Button;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
        WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    use super::MediaPanel;
    use super::system::{Controls, action, poster};

    #[test]
    fn buttons_go_to_the_page_by_their_media_session_names() {
        let offered = [
            (Button::Play, "play"),
            (Button::Pause, "pause"),
            (Button::Next, "nexttrack"),
            (Button::Rewind, "seekbackward"),
            (Button::FastForward, "seekforward"),
        ];
        for (button, name) in offered {
            assert_eq!(action(button), Some(name));
        }
        for button in [Button::Stop, Button::Record, Button::Previous] {
            assert_eq!(action(button), None);
        }
    }

    #[test]
    fn windows_fetches_a_poster_over_https_only() {
        let kept = "https://images.metahub.space/poster/small/tt1254207/img";
        assert_eq!(poster(Some(kept)).as_deref(), Some(kept));
        for refused in [
            "http://images.example/p.jpg",
            "file:///C:/Users/me/p.jpg",
            r"\\server\share\p.jpg",
            "data:image/png;base64,AAAA",
            "",
        ] {
            assert_eq!(poster(Some(refused)), None, "{refused}");
        }
        assert_eq!(poster(None), None);
    }

    /// This program's own entry among what plays on this computer.
    fn ours() -> Option<Session> {
        let exe = std::env::current_exe().ok()?;
        let name = exe.file_name()?.to_string_lossy().to_lowercase();
        let all = Sessions::RequestAsync().ok()?.join().ok()?;
        all.GetSessions().ok()?.into_iter().find(|s| {
            s.SourceAppUserModelId()
                .is_ok_and(|id| id.to_string_lossy().to_lowercase().contains(&name))
        })
    }

    /// Runs the window's messages until `found` answers.
    fn soon<T>(mut found: impl FnMut() -> Option<T>) -> Option<T> {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            let mut message = MSG::default();
            // SAFETY: this thread's own message queue.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&message) };
            }
            if let Some(it) = found() {
                return Some(it);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Against Windows itself, which needs somebody signed in at the screen:
    /// `cargo test -p tutio-desktop --lib media -- --ignored`.
    #[test]
    #[ignore = "needs a Windows desktop session"]
    fn windows_shows_the_film_and_its_buttons_come_back() {
        // SAFETY: a plain window of a class Windows itself has, destroyed below.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("Tutio test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let (tx, pressed) = mpsc::channel();
        let mut controls = Controls::new(window, move |action| {
            let _ = tx.send(action);
        })
        .unwrap();
        assert!(ours().is_none(), "nothing to show yet");

        let mut now = MediaPanel {
            title: "S1 E2 · Pilot".into(),
            show: Some("A series".into()),
            poster: None,
            next: true,
            paused: false,
        };
        controls.show(Some(now.clone())).unwrap();
        let session = soon(ours).expect("a session of ours");
        let texts = soon(|| {
            let p = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
            let title = p.Title().ok()?.to_string_lossy();
            (!title.is_empty()).then(|| {
                (
                    title,
                    p.Subtitle().unwrap().to_string_lossy(),
                    p.Artist().unwrap().to_string_lossy(),
                )
            })
        })
        .expect("its title");
        println!("{texts:?} from {:?}", session.SourceAppUserModelId());
        assert_eq!(texts.0, "S1 E2 · Pilot");
        assert!(texts.1 == "A series" || texts.2 == "A series");
        let status = |wanted: Status| {
            soon(|| {
                let now = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
                (now == wanted).then_some(())
            })
        };
        status(Status::Playing).expect("playing");

        // As the media key, the headset or the panel's own button would.
        let press = |ask: &dyn Fn() -> bool, name: &str| {
            assert!(ask(), "{name} refused");
            assert_eq!(soon(|| pressed.try_recv().ok()), Some(name));
        };
        press(
            &|| session.TryPauseAsync().unwrap().join().unwrap(),
            "pause",
        );
        now.paused = true;
        controls.show(Some(now.clone())).unwrap();
        status(Status::Paused).expect("paused");
        press(&|| session.TryPlayAsync().unwrap().join().unwrap(), "play");
        press(
            &|| session.TrySkipNextAsync().unwrap().join().unwrap(),
            "nexttrack",
        );
        now.next = false;
        controls.show(Some(now)).unwrap();
        soon(|| {
            let buttons = session.GetPlaybackInfo().ok()?.Controls().ok()?;
            (!buttons.IsNextEnabled().ok()?).then_some(())
        })
        .expect("no next episode, no button");

        // The player closed: nothing of the film stays.
        controls.show(None).unwrap();
        soon(|| ours().is_none().then_some(())).expect("gone with the player");
        drop(controls);
        // SAFETY: made above, on this thread.
        unsafe { DestroyWindow(window) }.unwrap();
    }
}
