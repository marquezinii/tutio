//! Video playback for Tutio, backed by libmpv.
//!
//! libmpv is loaded at runtime (not linked), so the app builds on any machine and
//! shows a friendly error instead of crashing when the library is missing.
//! On Windows mpv renders straight into the main window's HWND (`wid`) and the
//! transparent WebView draws the controls on top of it.

mod ffi;
mod pace;

use std::ffi::{CStr, CString, c_char};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use serde::Serialize;
use thiserror::Error;

use ffi::{Api, MpvHandle};

#[derive(Debug, Error)]
pub enum PlayerError {
    #[error("libmpv not found (tried: {0})")]
    LibraryMissing(String),
    #[error("libmpv is missing symbol {0}")]
    Symbol(&'static str),
    #[error("mpv could not be created")]
    Create,
    #[error("mpv error {code} in {op}: {message}")]
    Mpv {
        op: String,
        code: i32,
        message: String,
    },
    #[error("argument contains a NUL byte")]
    Nul(#[from] std::ffi::NulError),
}

pub type Result<T, E = PlayerError> = std::result::Result<T, E>;

/// Library names to try, in order, next to the executable and on the system path.
pub fn default_library_candidates(extra_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll"]
    } else if cfg!(target_os = "macos") {
        &["libmpv.2.dylib", "libmpv.dylib"]
    } else {
        &["libmpv.so.2", "libmpv.so.1", "libmpv.so"]
    };
    let mut out = Vec::new();
    for dir in extra_dirs {
        out.extend(names.iter().map(|n| dir.join(n)));
    }
    out.extend(names.iter().map(PathBuf::from));
    out
}

/// Events forwarded to the UI.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlayerEvent {
    FileLoaded,
    PlaybackRestart,
    #[serde(rename_all = "camelCase")]
    EndFile {
        reason: String,
        error: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Property {
        name: String,
        value: serde_json::Value,
    },
    Shutdown,
}

/// Properties the UI cares about, observed with their natural types.
const OBSERVED: &[(&str, ffi::Format)] = &[
    ("time-pos", ffi::Format::Double),
    ("duration", ffi::Format::Double),
    ("pause", ffi::Format::Flag),
    ("paused-for-cache", ffi::Format::Flag),
    ("cache-buffering-state", ffi::Format::Int64),
    ("demuxer-cache-time", ffi::Format::Double),
    ("volume", ffi::Format::Double),
    ("mute", ffi::Format::Flag),
    ("track-list", ffi::Format::String),
    // The file's chapters (`[{"title","time"}]`), for the player page's "Skip intro" button.
    ("chapter-list", ffi::Format::String),
    ("aid", ffi::Format::String),
    ("sid", ffi::Format::String),
    ("speed", ffi::Format::Double),
    ("eof-reached", ffi::Format::Flag),
];

struct Inner {
    api: Api,
    handle: MpvHandle,
}

// SAFETY (Send and Sync): libmpv's client API is thread-safe; `mpv_wait_event` is only ever
// called from the single event thread, and destruction happens once, from the last owner.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and no other reference to it remains.
        unsafe { (self.api.terminate_destroy)(self.handle.0) }
    }
}

impl Inner {
    fn check(&self, op: &str, code: i32) -> Result<()> {
        if code >= 0 {
            return Ok(());
        }
        Err(PlayerError::Mpv {
            op: op.to_owned(),
            code,
            message: self.api.error_text(code),
        })
    }
}

/// Options for a new player.
#[derive(Debug, Clone, Default)]
pub struct PlayerOptions {
    /// Native window handle to render into (HWND on Windows, X11 window id on Linux).
    pub wid: Option<i64>,
    /// Directory for mpv's own config (`mpv.conf`, `input.conf`), for power users.
    pub config_dir: Option<PathBuf>,
}

/// A libmpv instance. Cheap to clone; the instance quits when the last clone drops.
#[derive(Clone)]
pub struct Player {
    inner: Arc<Inner>,
    _quit_on_drop: Arc<QuitGuard>,
}

struct QuitGuard(Arc<Inner>);

impl Drop for QuitGuard {
    fn drop(&mut self) {
        // Ask mpv to shut down; the event thread sees SHUTDOWN, stops polling and
        // releases its reference, which destroys the handle safely.
        let _ = command_inner(&self.0, &["quit"]);
    }
}

fn command_inner(inner: &Inner, args: &[&str]) -> Result<()> {
    let owned = args
        .iter()
        .map(|a| CString::new(*a))
        .collect::<Result<Vec<_>, _>>()?;
    let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
    ptrs.push(std::ptr::null());
    // SAFETY: `ptrs` is a NULL-terminated array of valid C strings that outlive the call.
    let code = unsafe { (inner.api.command)(inner.handle.0, ptrs.as_ptr()) };
    inner.check(args.first().copied().unwrap_or("command"), code)
}

impl Player {
    /// Load libmpv from the first candidate that works and start an instance.
    /// `on_event` runs on a dedicated thread for every player event.
    pub fn new(
        library_candidates: &[PathBuf],
        options: PlayerOptions,
        on_event: impl FnMut(PlayerEvent) + Send + 'static,
    ) -> Result<Self> {
        let api = Api::load(library_candidates)?;
        // SAFETY: plain constructor call; null is handled below.
        let raw = unsafe { (api.create)() };
        if raw.is_null() {
            return Err(PlayerError::Create);
        }
        let inner = Arc::new(Inner {
            api,
            handle: MpvHandle(raw),
        });

        let set = |name: &str, value: &str| -> Result<()> {
            let (n, v) = (CString::new(name)?, CString::new(value)?);
            // SAFETY: valid handle and NUL-terminated strings.
            let code =
                unsafe { (inner.api.set_option_string)(inner.handle.0, n.as_ptr(), v.as_ptr()) };
            inner.check(name, code)
        };
        if let Some(wid) = options.wid {
            set("wid", &wid.to_string())?;
        }
        if let Some(dir) = &options.config_dir {
            set("config-dir", &dir.to_string_lossy())?;
            set("config", "yes")?;
        }
        for (name, value) in [
            ("vo", "gpu-next"),
            ("hwdec", "auto-safe"),
            ("keep-open", "yes"),
            ("idle", "yes"),
            ("force-window", "no"),
            ("osc", "no"),
            // Links come from add-ons: never hand them to youtube-dl/yt-dlp if one is installed.
            ("ytdl", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("terminal", "no"),
            ("cache", "yes"),
            ("demuxer-max-bytes", "150MiB"),
            ("demuxer-max-back-bytes", "50MiB"),
            ("sub-auto", "fuzzy"),
            ("slang", "pt-BR,pt,por,en,eng"),
            ("alang", "pt-BR,pt,por,en,eng"),
            ("user-agent", concat!("Tutio/", env!("CARGO_PKG_VERSION"))),
        ] {
            set(name, value)?;
        }
        // SAFETY: valid, not yet initialized handle.
        let code = unsafe { (inner.api.initialize)(inner.handle.0) };
        inner.check("initialize", code)?;

        for (i, (name, format)) in OBSERVED.iter().enumerate() {
            let n = CString::new(*name)?;
            // SAFETY: valid handle and property name.
            let code = unsafe {
                (inner.api.observe_property)(inner.handle.0, i as u64, n.as_ptr(), *format as i32)
            };
            inner.check(name, code)?;
        }

        let events = Arc::clone(&inner);
        thread::Builder::new()
            .name("tutio-mpv-events".into())
            .spawn(move || event_loop(events, on_event))
            .expect("spawning the mpv event thread");

        Ok(Self {
            _quit_on_drop: Arc::new(QuitGuard(Arc::clone(&inner))),
            inner,
        })
    }

    /// Run an mpv command, e.g. `["seek", "10", "relative"]`.
    pub fn command(&self, args: &[&str]) -> Result<()> {
        command_inner(&self.inner, args)
    }

    /// Start playing `url`, optionally resuming at `start_secs`.
    pub fn load(&self, url: &str, start_secs: Option<f64>) -> Result<()> {
        match start_secs.filter(|s| *s > 1.0) {
            Some(start) => {
                let opt = format!("start={start:.3}");
                self.command(&["loadfile", url, "replace", "0", &opt])
            }
            None => self.command(&["loadfile", url, "replace"]),
        }
    }

    pub fn set_property(&self, name: &str, value: &str) -> Result<()> {
        let (n, v) = (CString::new(name)?, CString::new(value)?);
        // SAFETY: valid handle and NUL-terminated strings.
        let code = unsafe {
            (self.inner.api.set_property_string)(self.inner.handle.0, n.as_ptr(), v.as_ptr())
        };
        self.inner.check(name, code)
    }

    pub fn get_property(&self, name: &str) -> Result<Option<String>> {
        let n = CString::new(name)?;
        // SAFETY: valid handle; the returned string is freed with mpv_free.
        unsafe {
            let ptr = (self.inner.api.get_property_string)(self.inner.handle.0, n.as_ptr());
            if ptr.is_null() {
                return Ok(None);
            }
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (self.inner.api.free)(ptr.cast());
            Ok(Some(s))
        }
    }

    /// Path of the library that was loaded, for diagnostics.
    pub fn library_path(&self) -> &Path {
        &self.inner.api.path
    }
}

fn event_loop(inner: Arc<Inner>, mut on_event: impl FnMut(PlayerEvent)) {
    // Positions arrive once per frame; the UI gets a few a second (see `pace`).
    let mut pacer = pace::Pacer::default();
    loop {
        // Waits for mpv, or only until a held position is due (mpv's timeout is in seconds,
        // negative for none).
        let timeout = pacer
            .wait(Instant::now())
            .map_or(-1.0, |left| left.as_secs_f64());
        // SAFETY: only this thread waits on events; the returned pointer is valid
        // until the next mpv_wait_event call.
        let event = unsafe { &*(inner.api.wait_event)(inner.handle.0, timeout) };
        let decoded = ffi::decode_event(&inner.api, event);
        let shutdown = decoded == Some(PlayerEvent::Shutdown);
        let now = Instant::now();
        let out = match decoded {
            Some(e) => pacer.offer(e, now),
            None => pacer.due(now),
        };
        for e in out {
            on_event(e);
        }
        if shutdown {
            break;
        }
    }
    tracing::debug!("mpv event loop finished");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_library_is_a_clean_error() {
        let err = Player::new(
            &[PathBuf::from("/definitely/not/here/libmpv.so")],
            PlayerOptions::default(),
            |_| {},
        )
        .err()
        .expect("must fail without libmpv");
        assert!(matches!(err, PlayerError::LibraryMissing(_)));
    }

    #[test]
    fn candidates_prefer_bundled_dirs() {
        let c = default_library_candidates(&[PathBuf::from("bundle")]);
        assert!(c[0].starts_with("bundle"));
        assert!(c.iter().any(|p| !p.starts_with("bundle")));
    }

    #[test]
    fn events_serialize_for_the_ui() {
        let v = serde_json::to_value(PlayerEvent::Property {
            name: "pause".into(),
            value: true.into(),
        })
        .unwrap();
        assert_eq!(v["type"], "property");
        assert_eq!(v["name"], "pause");
    }
}
