//! Video playback for Tutio, backed by libmpv.
//!
//! libmpv is loaded at runtime (not linked), so the app builds on any machine and
//! shows a friendly error instead of crashing when the library is missing.
//! On Windows mpv renders straight into the main window's HWND (`wid`) and the
//! transparent WebView draws the controls on top of it.

mod buffer;
mod ffi;
mod pace;
mod sound;

use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use thiserror::Error;

pub use buffer::{Ahead, Buffer};
use ffi::{Api, MpvHandle};
use sound::{Change, Desk};
pub use sound::{Sound, Squeeze};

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
    #[error("could not start mpv event thread: {0}")]
    Thread(#[from] std::io::Error),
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
    ("demuxer-cache-time", ffi::Format::Double),
    // It loads no more: it holds all it may, or the rest of the film.
    ("demuxer-cache-idle", ffi::Format::Flag),
    ("volume", ffi::Format::Double),
    ("mute", ffi::Format::Flag),
    ("track-list", ffi::Format::String),
    // The file's chapters (`[{"title","time"}]`), for the player page's "Skip intro" button.
    ("chapter-list", ffi::Format::String),
    ("aid", ffi::Format::String),
    ("speed", ffi::Format::Double),
    ("eof-reached", ffi::Format::Flag),
];

/// What mpv sends with every request it makes, whoever it is to: often an add-on's key.
const HEADERS: &str = "http-header-fields";

/// Every file stays open at its end, the last one of a playlist or not.
const KEEP_OPEN: &str = "always";

/// An empty playlist: opening it plays nothing, fails nothing, and closes whatever mpv had opened
/// ahead, which a `stop` alone leaves as it is.
const NOTHING: &str = "memory://#EXTM3U\n";

/// What a playlist may point at. The app checks the address an add-on gives, but the HLS
/// playlist behind it names more (segments, keys, other playlists), and a `file://host/share`
/// among them makes Windows connect to that host and hand it the person's password hash. A file
/// opened by itself (a downloaded subtitle) isn't a playlist's, and still opens. This only binds
/// ffmpeg: mpv's own lists of files (EDL, CUE) are kept out of subtitles by `sub-demuxer`.
const PLAYLIST_PROTOCOLS: &str = "http,https,httpproxy,tcp,tls,crypto,data";

/// What [`Desk`] listens to besides the volume, mute and speed: the sound as decoded, as the
/// output took it, and devices coming and going. The UI never hears these.
const OBSERVED_SOUND: &[(&str, ffi::Format)] = &[
    ("audio-params", ffi::Format::String),
    ("audio-out-params", ffi::Format::String),
    ("audio-device-list", ffi::Format::String),
];

struct Inner {
    api: Api,
    handle: MpvHandle,
    /// Held while its changes go to mpv, so two threads' changes never cross.
    desk: Mutex<Desk>,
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

    fn set_property(&self, name: &str, value: &str) -> Result<()> {
        let (n, v) = (CString::new(name)?, CString::new(value)?);
        // SAFETY: valid handle and NUL-terminated strings.
        let code = unsafe { (self.api.set_property_string)(self.handle.0, n.as_ptr(), v.as_ptr()) };
        self.check(name, code)
    }

    fn get_property(&self, name: &str) -> Result<Option<String>> {
        let n = CString::new(name)?;
        // SAFETY: valid handle; the returned string is freed with mpv_free.
        unsafe {
            let ptr = (self.api.get_property_string)(self.handle.0, n.as_ptr());
            if ptr.is_null() {
                return Ok(None);
            }
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (self.api.free)(ptr.cast());
            Ok(Some(s))
        }
    }

    /// The undecoded stream that stands before an output that didn't open for it.
    fn refused_stream(&self) -> Option<String> {
        let json = |name| -> Option<serde_json::Value> {
            serde_json::from_str(&self.get_property(name).ok()??).ok()
        };
        let stream = sound::direct_stream(&json("audio-params")?)?.to_owned();
        json("audio-out-params").is_none().then_some(stream)
    }

    /// The sound as decoded and as the output took it, asked for: mpv reports them only when they
    /// change, and a film whose sound is like the last one's changes nothing.
    fn sound_now(&self) {
        for name in ["audio-params", "audio-out-params"] {
            let now = self.get_property(name).ok().flatten();
            if let Some(now) = now.and_then(|json| serde_json::from_str(&json).ok()) {
                self.desk(|d| d.hear(name, &now));
            }
        }
    }

    /// Asks the desk something and carries out what it answers. A filter mpv refuses is logged:
    /// the film goes on with the sound it had.
    fn desk(&self, ask: impl FnOnce(&mut Desk) -> Vec<Change>) {
        let mut desk = self.desk.lock().unwrap_or_else(PoisonError::into_inner);
        for change in ask(&mut desk) {
            let done = match &change {
                Change::Filters(af) => self.set_property("af", af),
                Change::Passthrough(codecs) => self.set_property("audio-spdif", codecs),
                Change::Dial((filter, option, value)) => {
                    command_inner(self, &["af-command", "sound", option, value, filter])
                        // No filters yet (nothing plays): they get their values as they go in.
                        .or_else(|_| self.set_property("af", &desk.filters()))
                }
            };
            if let Err(e) = done {
                tracing::warn!(?change, error = %e, "mpv refused a change to the sound");
            }
        }
        if desk.listening() {
            // The event thread counts how long the new filters listen.
            // SAFETY: valid handle; callable from any thread.
            unsafe { (self.api.wakeup)(self.handle.0) };
        }
    }
}

/// Options for a new player.
#[derive(Debug, Clone, Default)]
pub struct PlayerOptions {
    /// Native window handle to render into (HWND on Windows, X11 window id on Linux).
    pub wid: Option<i64>,
    /// Directory for mpv's own config (`mpv.conf`, `input.conf`), for power users.
    pub config_dir: Option<PathBuf>,
    /// Leave the sound to mpv alone: no limiter, no modes, no volume watched. Only for the
    /// measurements in `tests/sound` to compare with.
    pub plain_sound: bool,
}

/// A libmpv instance. Cheap to clone; the instance quits when the last clone drops.
#[derive(Clone)]
pub struct Player {
    inner: Arc<Inner>,
    /// What of the buffer Smart Buffer may change.
    ours: buffer::Ours,
    loading: Arc<Loading>,
    _quit_on_drop: Arc<QuitGuard>,
}

/// What the files opened one after the other have to agree on.
#[derive(Default)]
struct Loading {
    /// The option that opens a playlist at its first piece is on ([`Player::load`]).
    from_first: Mutex<bool>,
    /// mpv was given a file to open ahead, and nothing has opened since.
    next: AtomicBool,
    /// It may still have that file open: only opening another one closes it.
    held: AtomicBool,
    /// What Smart Buffer asked for last.
    buffer: Mutex<Option<Buffer>>,
}

struct QuitGuard(Arc<Inner>);

impl Drop for QuitGuard {
    fn drop(&mut self) {
        // Ask mpv to shut down; the event thread sees SHUTDOWN, stops polling and
        // releases its reference, which destroys the handle safely.
        let _ = command_inner(&self.0, &["quit"]);
        // SAFETY: valid handle; wakes `mpv_wait_event` promptly if blocked without a timeout.
        unsafe { (self.0.api.wakeup)(self.0.handle.0) };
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
            desk: Mutex::default(),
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
        // The text after `%n%` is n bytes long: its commas are its own.
        let web_only = format!(
            "protocol_whitelist=%{}%{PLAYLIST_PROTOCOLS}",
            PLAYLIST_PROTOCOLS.len()
        );
        let (bytes, wait) = (buffer::BYTES.to_string(), buffer::WAIT.to_string());
        for (name, value) in [
            ("vo", "gpu-next"),
            ("hwdec", "auto-safe"),
            // Also with the next episode waiting ([`Player::load_next`]): who goes on to it, and
            // when, is the page's to say.
            ("keep-open", KEEP_OPEN),
            ("prefetch-playlist", "yes"),
            ("idle", "yes"),
            ("force-window", "no"),
            ("osc", "no"),
            // Links come from add-ons: never hand them to youtube-dl/yt-dlp if one is installed.
            ("ytdl", "no"),
            ("demuxer-lavf-o", &web_only),
            // A downloaded subtitle opens as a local file, which may name any other: read only by
            // ffmpeg, never as one of mpv's lists of files (or YouTube's srv3, which no add-on
            // is known to send).
            ("sub-demuxer", "lavf"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("terminal", "no"),
            // 44.1 kHz files on a 48 kHz mixer: mpv's 16 taps lose 3 dB at 18 kHz, 32 lose 0.3
            // (`tests/sound`).
            ("audio-resample-filter-size", "32"),
            ("cache", "yes"),
            // Both change as the connection does (`set_buffer`).
            ("demuxer-max-bytes", &bytes),
            ("cache-pause-wait", &wait),
            ("cache-secs", buffer::SECS),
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

        let sound = if options.plain_sound {
            &[]
        } else {
            OBSERVED_SOUND
        };
        for (i, (name, format)) in OBSERVED.iter().chain(sound).enumerate() {
            let n = CString::new(*name)?;
            // SAFETY: valid handle and property name.
            let code = unsafe {
                (inner.api.observe_property)(inner.handle.0, i as u64, n.as_ptr(), *format as i32)
            };
            inner.check(name, code)?;
        }
        if !options.plain_sound {
            // mpv waits here for each file, its tracks chosen and nothing decoded yet.
            // SAFETY: valid handle and a NUL-terminated name.
            let code = unsafe { (inner.api.hook_add)(inner.handle.0, 0, c"on_loaded".as_ptr(), 0) };
            inner.check("on_loaded hook", code)?;
        }

        let ours = buffer::Ours::of(|name| inner.get_property(name).ok().flatten());
        let events = Arc::clone(&inner);
        thread::Builder::new()
            .name("tutio-mpv-events".into())
            .spawn(move || event_loop(events, !options.plain_sound, on_event))?;

        Ok(Self {
            _quit_on_drop: Arc::new(QuitGuard(Arc::clone(&inner))),
            inner,
            ours,
            loading: Arc::default(),
        })
    }

    /// Run an mpv command, e.g. `["seek", "10", "relative"]`.
    pub fn command(&self, args: &[&str]) -> Result<()> {
        command_inner(&self.inner, args)
    }

    /// Start playing `url` at `start_secs` (0: its beginning). `None` leaves it to the stream: a
    /// live one opens at what is on now. One given to [`Self::load_next`] before goes on from what
    /// is loaded of it.
    pub fn load(&self, url: &str, start_secs: Option<f64>) -> Result<()> {
        let start = start_secs.filter(|s| s.is_finite());
        self.open_from_first(start.is_some())?;
        match start.filter(|s| *s > 1.0) {
            Some(start) => {
                let start = format!("start={start:.3}");
                self.command(&["loadfile", url, "replace", "0", &start])?;
            }
            None => self.command(&["loadfile", url, "replace"])?,
        }
        if self.loading.next.swap(false, Ordering::SeqCst) {
            self.tell_buffer()?;
        }
        // mpv carries `pause` over from the file before, and keep-open pauses at its end: the new
        // one would open still on its first frame. Said before `loadfile`, a file standing at its
        // end pauses itself again in between.
        self.set_property("pause", "no")
    }

    /// ffmpeg opens an HLS list with no end yet near its newest part, also when it is a film being
    /// written as it is watched. Added to the player's own option, so [`PLAYLIST_PROTOCOLS`]
    /// holds. Not as an option of the file's own, and only when it changes: mpv throws away what it
    /// loaded ahead once this option is touched, and a file's own is put back as the file ends.
    fn open_from_first(&self, wanted: bool) -> Result<()> {
        let now = &self.loading.from_first;
        let mut now = now.lock().unwrap_or_else(PoisonError::into_inner);
        if *now != wanted {
            let (how, what) = if wanted {
                ("append", "live_start_index=0")
            } else {
                ("remove", "live_start_index")
            };
            self.command(&["change-list", "demuxer-lavf-o", how, what])?;
            *now = wanted;
        }
        Ok(())
    }

    /// Opens `url` behind the film playing and loads its beginning, once the film itself is loaded
    /// to its end: mpv's own rule, so the two never share the connection. It doesn't start by
    /// itself; [`Self::load`] starts it, at once. Answers whether mpv will: not where somebody's
    /// `mpv.conf` has it go on to the next file by itself, nor while the film's own request
    /// headers are still on: they would go to the next one's server.
    pub fn load_next(&self, url: &str) -> Result<bool> {
        let is = |name, value: &str| {
            Ok::<_, PlayerError>(self.get_property(name)?.as_deref() == Some(value))
        };
        if !is("keep-open", KEEP_OPEN)? || !is("prefetch-playlist", "yes")? {
            return Ok(false);
        }
        if self.get_property(HEADERS)?.is_some_and(|h| !h.is_empty()) {
            return Ok(false);
        }
        // Only one waits at a time.
        self.command(&["playlist-clear"])?;
        self.command(&["loadfile", url, "append"])?;
        self.loading.next.store(true, Ordering::SeqCst);
        self.loading.held.store(true, Ordering::SeqCst);
        self.tell_buffer()?;
        Ok(true)
    }

    /// What waits to play next won't. mpv closes what it loaded of it only as another file opens, and
    /// takes no more of it than its buffer holds. Should the same one play after all, it is opened
    /// anew: by then its connection may be gone, and it would end where that was cut.
    pub fn drop_next(&self) -> Result<()> {
        if self.loading.next.swap(false, Ordering::SeqCst) {
            self.command(&["playlist-clear"])?;
            // There and back: touching this option is what has mpv throw it away.
            let from_first = *self
                .loading
                .from_first
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            self.open_from_first(!from_first)?;
            self.open_from_first(from_first)?;
            self.tell_buffer()?;
        }
        Ok(())
    }

    /// Stops what plays, and lets go of what was loaded to play next.
    pub fn stop(&self) -> Result<()> {
        self.command(&["stop"])?;
        // Also right after a `load`, which mpv may not have got to yet.
        if self.loading.held.swap(false, Ordering::SeqCst) {
            self.command(&["loadfile", NOTHING, "replace"])?;
        }
        if self.loading.next.swap(false, Ordering::SeqCst) {
            self.tell_buffer()?;
        }
        Ok(())
    }

    pub fn set_property(&self, name: &str, value: &str) -> Result<()> {
        // They are for the film that opens now: whatever still waits must not be asked for with them.
        if name == HEADERS && !value.is_empty() && self.loading.next.load(Ordering::SeqCst) {
            self.command(&["playlist-clear"])?;
        }
        // Above 100 % the limiter must be there before the volume is, and leave after it.
        if name == "volume"
            && let Ok(volume) = value.parse::<f64>()
            && volume.is_finite()
        {
            let prev = self
                .inner
                .desk
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .volume();
            let up = |d: &mut Desk| {
                if volume > d.volume() {
                    d.set_volume(volume)
                } else {
                    Vec::new()
                }
            };
            self.inner.desk(up);
            let done = self.inner.set_property(name, value);
            if done.is_ok() {
                self.inner.desk(|d| d.set_volume(volume));
            } else if volume > prev {
                self.inner.desk(|d| d.set_volume(prev));
            }
            return done;
        }
        self.inner.set_property(name, value)
    }

    /// Shapes the sound of what plays now and of everything after it.
    pub fn set_sound(&self, sound: Sound) {
        self.inner.desk(|d| d.set_sound(sound));
    }

    /// Hands Dolby and DTS sound to the receiver as it is in the file, for as long as the volume
    /// is 100 %, the speed 1× and the sound not shaped. A device that doesn't take it gets it
    /// decoded, and the UI hears `passthrough-refused`.
    pub fn set_passthrough(&self, on: bool) {
        self.inner.desk(|d| d.set_passthrough(on));
    }

    /// How much of what plays, and of everything after it, is kept loaded, and how much a film
    /// that stopped for data waits for: at once, also in the middle of such a wait.
    pub fn set_buffer(&self, buffer: Buffer) -> Result<()> {
        let last = &self.loading.buffer;
        *last.lock().unwrap_or_else(PoisonError::into_inner) = Some(buffer);
        self.tell_buffer()
    }

    /// With another file waiting, each of the two is loaded as on a good connection at most.
    fn tell_buffer(&self) -> Result<()> {
        let last = &self.loading.buffer;
        let Some(mut buffer) = *last.lock().unwrap_or_else(PoisonError::into_inner) else {
            return Ok(());
        };
        if self.loading.next.load(Ordering::SeqCst) {
            buffer.ahead = Ahead::Normal;
        }
        self.ours
            .properties(buffer)
            .try_for_each(|(name, value)| self.inner.set_property(name, &value))
    }

    pub fn get_property(&self, name: &str) -> Result<Option<String>> {
        self.inner.get_property(name)
    }
}

/// How often to look whether the output took an undecoded stream, until it opens.
const LOOK: Duration = Duration::from_millis(150);

/// `shapes`: whether the sound is this player's to look after (`PlayerOptions::plain_sound`).
fn event_loop(inner: Arc<Inner>, shapes: bool, mut on_event: impl FnMut(PlayerEvent)) {
    // Positions arrive once per frame; the UI gets a few a second (see `pace`).
    let mut pacer = pace::Pacer::default();
    // While an undecoded stream may be on its way to the output: when to look whether it was
    // taken, and the one that wasn't at the last look.
    let mut look_at: Option<Instant> = None;
    let mut refused: Option<String> = None;
    // When the filters just put into a playing film may start to act.
    let mut act_at: Option<Instant> = None;
    loop {
        // Waits for mpv, or only until a held position or one of the two above is due (mpv's
        // timeout is in seconds, negative for none).
        let now = Instant::now();
        let (listening, offering) = {
            let desk = inner.desk.lock().unwrap_or_else(PoisonError::into_inner);
            (desk.listening(), desk.offering())
        };
        act_at = listening.then(|| act_at.unwrap_or(now + sound::LISTEN));
        look_at = offering.then(|| look_at.unwrap_or(now + LOOK));
        let left = |at: Instant| at.saturating_duration_since(now);
        let timeout = [pacer.wait(now), look_at.map(left), act_at.map(left)]
            .into_iter()
            .flatten()
            .min()
            .map_or(-1.0, |left| left.as_secs_f64());
        // SAFETY: only this thread waits on events; the returned pointer is valid
        // until the next mpv_wait_event call.
        let raw = unsafe { (inner.api.wait_event)(inner.handle.0, timeout) };
        if raw.is_null() {
            break;
        }
        let event = unsafe { &*raw };
        if let Some(id) = ffi::hook_id(event) {
            let track = inner.get_property("current-tracks/audio").ok().flatten();
            let track = track.and_then(|t| serde_json::from_str(&t).ok());
            inner.desk(|d| d.open(&track.unwrap_or_default()));
            // SAFETY: valid handle and the id mpv just gave.
            unsafe { (inner.api.hook_continue)(inner.handle.0, id) };
        }
        if ffi::is_seek(event) {
            inner.desk(Desk::rebuilt);
        }
        let mut decoded = ffi::decode_event(&inner.api, event);
        if shapes && decoded == Some(PlayerEvent::PlaybackRestart) {
            inner.sound_now();
        }
        if matches!(decoded, Some(PlayerEvent::EndFile { .. })) {
            inner.desk(Desk::close);
        }
        let shutdown = decoded == Some(PlayerEvent::Shutdown);
        let now = Instant::now();
        if let Some(PlayerEvent::Property { name, value }) = &decoded {
            inner.desk(|d| d.hear(name, value));
            if name == "aid" {
                inner.desk(Desk::rebuilt);
            }
            if OBSERVED_SOUND.iter().any(|(n, _)| n == name) {
                decoded = None;
            }
        }
        if look_at.is_some_and(|at| at <= now) {
            look_at = None;
            // Sound with a format but no output: the device refused it. mpv then falls back to
            // decoding, but stands still at that moment until something else moves it (it says
            // nothing about it either); turning the option off does. Twice, as an output about
            // to open looks the same for an instant.
            let stream = inner.refused_stream();
            if let Some(stream) = stream.as_ref().filter(|s| refused.as_ref() == Some(*s)) {
                tracing::info!(stream, "the audio device takes no undecoded sound");
                inner.desk(|d| d.refuse(stream));
                on_event(PlayerEvent::Property {
                    name: "passthrough-refused".into(),
                    value: true.into(),
                });
            }
            refused = stream;
        }
        if act_at.is_some_and(|at| at <= now) {
            act_at = None;
            inner.desk(Desk::heard);
        }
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
