//! Discord's "Watching" (the integrations design, C-4): the Discord client on this computer
//! shows the title playing, over its local IPC (a named pipe). Nothing goes to the internet from
//! Tutio; only the app's public ID is built in (`TUTIO_DISCORD_APP_ID`).
//!
//! What is shown, and when, is `tutio_core::presence`; whether the switch is on and the profile
//! may (never a kids profile) is asked of the app state at every update. Here: a tiny client
//! for the IPC (an 8-byte header, opcode and length, then JSON) and one thread that owns it, so
//! a missing or slow Discord never holds up the player. Discord not running is normal: nothing
//! is logged more than once, and it is looked for again only while there is something to show.

use std::io::{self, Read, Write};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use tutio_shell::presence::{self, APP_ASSET, NowPlaying, Presence};
use tutio_shell::state::AppState;

/// How long after a failed connection Discord is looked for again.
const RETRY: Duration = Duration::from_secs(20);
/// How often what is on is told again: a Discord that restarted lost it, and only telling it
/// finds out that the connection is gone.
const REFRESH: Duration = Duration::from_secs(60);

/// The app's ID in Discord's Developer Portal, baked in at build time; the same variable at run
/// time wins (to try one without rebuilding). Missing: the feature isn't offered.
pub fn app_id() -> Option<String> {
    std::env::var("TUTIO_DISCORD_APP_ID")
        .ok()
        .or_else(|| option_env!("TUTIO_DISCORD_APP_ID").map(str::to_owned))
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether Settings offers the switch: an app ID is built in, on a system with a client to
/// talk to (Windows for now).
#[tauri::command]
pub fn discord_available() -> bool {
    cfg!(windows) && app_id().is_some()
}

/// The player page says what is on screen (`None`: nothing, it left). Returns at once: the
/// IPC runs on its own thread.
#[tauri::command]
pub fn discord_presence(app: AppHandle, now: Option<NowPlaying>) {
    let Some(id) = app_id() else {
        return;
    };
    let allowed = app
        .try_state::<AppState>()
        .is_some_and(|state| state.presence_allowed());
    let wanted = now
        .filter(|_| allowed)
        .and_then(|now| presence::presence(&now, unix_now()));
    send(id, wanted);
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

static COURIER: OnceLock<Sender<Option<Presence>>> = OnceLock::new();

/// Hands `wanted` to the IPC thread, started the first time there is something to show.
fn send(id: String, wanted: Option<Presence>) {
    if wanted.is_none() && COURIER.get().is_none() {
        return;
    }
    let tx = COURIER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || run(rx, Courier::new(move || connect(&id))));
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "Discord: could not start");
        }
        tx
    });
    let _ = tx.send(wanted);
}

/// The IPC thread: waits for what to show, keeping only the newest when several came at once,
/// and looks for Discord again every [`RETRY`] while something waits to be shown, and every
/// [`REFRESH`] while it is.
fn run<S: Read + Write>(
    rx: Receiver<Option<Presence>>,
    mut courier: Courier<S, impl ConnectFn<S>>,
) {
    let mut wanted: Option<Presence> = None;
    let mut delivered = true;
    loop {
        let message = if delivered && wanted.is_none() {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        } else {
            match rx.recv_timeout(if delivered { REFRESH } else { RETRY }) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        if let Some(m) = message {
            wanted = m;
            while let Ok(m) = rx.try_recv() {
                wanted = m;
            }
        }
        delivered = courier.deliver(wanted.as_ref(), Instant::now());
    }
}

trait ConnectFn<S>: FnMut() -> io::Result<Ipc<S>> {}
impl<S, F: FnMut() -> io::Result<Ipc<S>>> ConnectFn<S> for F {}

/// Keeps Discord showing what it should, over a connection opened when needed.
struct Courier<S, C> {
    connect: C,
    link: Option<Ipc<S>>,
    /// What Discord shows from us (nothing once the connection is gone: Discord clears it).
    shown: Option<Presence>,
    /// When it was last told what to show.
    told: Option<Instant>,
    /// No connection attempt before this.
    next_try: Option<Instant>,
    /// Discord couldn't be reached and the log said so: said once until it comes back.
    unreachable: bool,
    /// Discord refused an update and the log said so.
    refused: bool,
}

impl<S: Read + Write, C: ConnectFn<S>> Courier<S, C> {
    fn new(connect: C) -> Self {
        Self {
            connect,
            link: None,
            shown: None,
            told: None,
            next_try: None,
            unreachable: false,
            refused: false,
        }
    }

    /// Brings Discord to `wanted`. False when Discord couldn't be reached: try again later.
    fn deliver(&mut self, wanted: Option<&Presence>, now: Instant) -> bool {
        if self.link.is_none() {
            // A closed connection shows nothing: nothing to clear.
            if wanted.is_none() {
                self.shown = None;
                return true;
            }
            if self.next_try.is_some_and(|t| now < t) {
                return false;
            }
            match (self.connect)() {
                Ok(link) => {
                    if self.unreachable {
                        tracing::info!("Discord: connected");
                    }
                    self.link = Some(link);
                    self.shown = None;
                    self.unreachable = false;
                }
                Err(e) => {
                    if !self.unreachable {
                        tracing::debug!(error = %e, "Discord: not reachable (not running?)");
                    }
                    self.unreachable = true;
                    self.next_try = Some(now + RETRY);
                    return false;
                }
            }
        }
        let old = self.told.is_none_or(|t| now >= t + REFRESH);
        if !presence::worth_sending(self.shown.as_ref(), wanted) && !(old && wanted.is_some()) {
            return true;
        }
        self.told = Some(now);
        let link = self.link.as_mut().expect("connected above");
        match link.set_activity(wanted.map(activity)) {
            Ok(()) => {
                self.shown = wanted.cloned();
                self.refused = false;
                true
            }
            // The connection is fine, the update isn't: sending it again would be refused again.
            Err(IpcError::Refused(why)) => {
                if !self.refused {
                    tracing::warn!(why, "Discord: update refused");
                }
                self.refused = true;
                self.shown = wanted.cloned();
                true
            }
            Err(IpcError::Io(e)) => {
                tracing::debug!(error = %e, "Discord: connection lost");
                self.link = None;
                self.shown = None;
                self.unreachable = true;
                self.next_try = Some(now + RETRY);
                false
            }
        }
    }
}

/// The activity Discord gets: "Watching", with the title (not the app's name) in the member
/// list.
fn activity(p: &Presence) -> Value {
    let mut timestamps = json!({ "start": p.start });
    if let Some(end) = p.end {
        timestamps["end"] = json!(end);
    }
    let mut assets = json!({ "large_image": p.image, "large_text": "Tutio" });
    if p.image != APP_ASSET {
        assets["small_image"] = json!(APP_ASSET);
        assets["small_text"] = json!("Tutio");
    }
    let mut activity = json!({
        "type": 3,
        "status_display_type": 2,
        "details": p.details,
        "timestamps": timestamps,
        "assets": assets,
        "instance": false,
    });
    if let Some(state) = &p.state {
        activity["state"] = json!(state);
    }
    activity
}

// ---- the IPC ------------------------------------------------------------------------------

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

/// Discord's answers are small; a bigger length means the stream is not what we think.
const MAX_FRAME: u32 = 1 << 20;

#[derive(Debug)]
enum IpcError {
    /// The connection failed or closed.
    Io(io::Error),
    /// Discord answered the command with an error (a payload it doesn't take).
    Refused(String),
}

impl From<io::Error> for IpcError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// One connection to the Discord client, handshake done.
struct Ipc<S> {
    stream: S,
    nonce: u64,
}

fn write_frame(w: &mut impl Write, op: u32, body: &Value) -> io::Result<()> {
    let body = body.to_string();
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body.as_bytes());
    w.write_all(&frame)?;
    w.flush()
}

fn read_frame(r: &mut impl Read) -> io::Result<(u32, Value)> {
    let mut header = [0u8; 8];
    r.read_exact(&mut header)?;
    let op = u32::from_le_bytes(header[..4].try_into().expect("4 bytes"));
    let len = u32::from_le_bytes(header[4..].try_into().expect("4 bytes"));
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too long"));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    let body =
        serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok((op, body))
}

/// Discord closed the connection, saying why (an unknown app ID: "Invalid Client ID").
fn closed(body: &Value) -> io::Error {
    let why = body["message"].as_str().unwrap_or("closed by Discord");
    io::Error::new(io::ErrorKind::ConnectionAborted, why.to_owned())
}

impl<S: Read + Write> Ipc<S> {
    /// Introduces Tutio's app; Discord answers READY, or closes.
    fn handshake(mut stream: S, app_id: &str) -> io::Result<Self> {
        write_frame(
            &mut stream,
            OP_HANDSHAKE,
            &json!({ "v": 1, "client_id": app_id }),
        )?;
        match read_frame(&mut stream)? {
            (OP_FRAME, body) if body["evt"] == "READY" => Ok(Self { stream, nonce: 0 }),
            (OP_CLOSE, body) => Err(closed(&body)),
            (op, _) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unexpected handshake answer (op {op})"),
            )),
        }
    }

    /// Shows `activity`, or clears it (`None`), and reads Discord's answer: a refusal is told,
    /// and the pipe never fills with answers nobody read.
    fn set_activity(&mut self, activity: Option<Value>) -> Result<(), IpcError> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        write_frame(
            &mut self.stream,
            OP_FRAME,
            &json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": std::process::id(), "activity": activity },
                "nonce": nonce,
            }),
        )?;
        // Other frames (an event, a ping) may come first; ours comes within a few.
        for _ in 0..16 {
            match read_frame(&mut self.stream)? {
                (OP_FRAME, body) if body["nonce"] == nonce.as_str() => {
                    if body["evt"] == "ERROR" {
                        let why = body["data"]["message"].as_str().unwrap_or("unknown error");
                        return Err(IpcError::Refused(why.to_owned()));
                    }
                    return Ok(());
                }
                (OP_CLOSE, body) => return Err(closed(&body).into()),
                (OP_PING, body) => write_frame(&mut self.stream, OP_PONG, &body)?,
                _ => {}
            }
        }
        Err(io::Error::new(io::ErrorKind::InvalidData, "no answer to SET_ACTIVITY").into())
    }
}

/// The Discord client's pipe: `discord-ipc-0`, or the next free number when several Discords
/// (stable, PTB, Canary) run.
#[cfg(windows)]
fn connect(app_id: &str) -> io::Result<Ipc<std::fs::File>> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no Discord pipe");
    for i in 0..10 {
        let pipe = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{i}"));
        match pipe {
            Ok(pipe) => return Ipc::handshake(pipe, app_id),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Linux and macOS use a Unix socket; not wired until those builds exist.
#[cfg(not(windows))]
fn connect(_app_id: &str) -> io::Result<Ipc<std::fs::File>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "no Discord IPC here yet",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::Cursor;
    use std::rc::Rc;

    /// A Discord stand-in: answers queued in advance, what Tutio wrote kept for the test.
    #[derive(Clone, Default)]
    struct Fake {
        answers: Rc<RefCell<Cursor<Vec<u8>>>>,
        written: Rc<RefCell<Vec<u8>>>,
    }

    impl Fake {
        fn answer(&self, op: u32, body: Value) -> &Self {
            let mut buf = Vec::new();
            write_frame(&mut buf, op, &body).unwrap();
            let mut answers = self.answers.borrow_mut();
            let at = answers.position();
            answers.get_mut().extend(buf);
            answers.set_position(at);
            self
        }

        fn ready(&self) -> &Self {
            self.answer(
                OP_FRAME,
                json!({ "cmd": "DISPATCH", "evt": "READY", "data": {} }),
            )
        }

        fn ok(&self, nonce: u64) -> &Self {
            self.answer(
                OP_FRAME,
                json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": nonce.to_string(), "data": {} }),
            )
        }

        /// The frames Tutio wrote, decoded.
        fn sent(&self) -> Vec<(u32, Value)> {
            let bytes = self.written.borrow().clone();
            let mut r = Cursor::new(bytes);
            let mut out = Vec::new();
            while (r.position() as usize) < r.get_ref().len() {
                out.push(read_frame(&mut r).unwrap());
            }
            out
        }
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.answers.borrow_mut().read(buf)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.written.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn watching() -> Presence {
        presence::presence(
            &NowPlaying {
                title: "Breaking Bad".into(),
                season: Some(1),
                episode: Some(3),
                episode_title: Some("Pilot".into()),
                poster: None,
                position_secs: 60.0,
                duration_secs: Some(2700.0),
                paused: false,
            },
            10_000,
        )
        .unwrap()
    }

    #[test]
    fn frames_are_opcode_length_then_json() {
        let mut buf = Vec::new();
        write_frame(&mut buf, OP_FRAME, &json!({ "a": 1 })).unwrap();
        assert_eq!(&buf[..4], &1u32.to_le_bytes());
        assert_eq!(&buf[4..8], &7u32.to_le_bytes());
        assert_eq!(&buf[8..], br#"{"a":1}"#);
        assert_eq!(
            read_frame(&mut Cursor::new(buf)).unwrap(),
            (OP_FRAME, json!({ "a": 1 }))
        );
        // A length no answer has is refused before anything is allocated.
        let mut huge = 1u32.to_le_bytes().to_vec();
        huge.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(read_frame(&mut Cursor::new(huge)).is_err());
    }

    #[test]
    fn the_handshake_names_the_app_and_waits_for_ready() {
        let fake = Fake::default();
        fake.ready();
        Ipc::handshake(fake.clone(), "1234").unwrap();
        assert_eq!(
            fake.sent(),
            vec![(OP_HANDSHAKE, json!({ "v": 1, "client_id": "1234" }))]
        );

        let refused = Fake::default();
        refused.answer(
            OP_CLOSE,
            json!({ "code": 4000, "message": "Invalid Client ID" }),
        );
        let e = Ipc::handshake(refused, "1").err().unwrap();
        assert_eq!(e.to_string(), "Invalid Client ID");

        // Discord gone before answering.
        assert!(Ipc::handshake(Fake::default(), "1").is_err());
    }

    #[test]
    fn an_update_is_sent_and_its_answer_read() {
        let fake = Fake::default();
        fake.ready();
        let mut ipc = Ipc::handshake(fake.clone(), "1").unwrap();
        // A ping before the answer is answered in kind.
        fake.answer(OP_PING, json!({ "x": 1 })).ok(1);
        ipc.set_activity(Some(activity(&watching()))).unwrap();
        fake.ok(2);
        ipc.set_activity(None).unwrap();

        let sent = fake.sent();
        assert_eq!(sent.len(), 4);
        let (op, set) = &sent[1];
        assert_eq!(*op, OP_FRAME);
        assert_eq!(set["cmd"], "SET_ACTIVITY");
        assert_eq!(set["nonce"], "1");
        assert_eq!(set["args"]["pid"], std::process::id());
        let a = &set["args"]["activity"];
        assert_eq!(a["type"], 3, "Watching");
        assert_eq!(a["status_display_type"], 2, "the title, not the app's name");
        assert_eq!(a["details"], "Breaking Bad");
        assert_eq!(a["state"], "S1 · E3 · Pilot");
        assert_eq!(a["timestamps"]["start"], 10_000 - 60);
        assert_eq!(a["timestamps"]["end"], 10_000 - 60 + 2700);
        assert_eq!(a["assets"]["large_image"], "tutio");
        assert!(a["assets"].get("small_image").is_none());
        assert_eq!(sent[2], (OP_PONG, json!({ "x": 1 })));
        assert_eq!(sent[3].1["args"]["activity"], Value::Null, "cleared");
        assert_eq!(sent[3].1["nonce"], "2");
    }

    #[test]
    fn a_film_has_no_second_line_and_a_poster_brings_the_app_icon_along() {
        let film = Presence {
            state: None,
            end: None,
            image: "https://image.tmdb.org/t/p/w500/x.jpg".into(),
            ..watching()
        };
        let a = activity(&film);
        assert!(a.get("state").is_none());
        assert!(a["timestamps"].get("end").is_none());
        assert_eq!(
            a["assets"]["large_image"],
            "https://image.tmdb.org/t/p/w500/x.jpg"
        );
        assert_eq!(a["assets"]["small_image"], "tutio");
    }

    #[test]
    fn a_refusal_or_a_closed_pipe_is_told_apart() {
        let fake = Fake::default();
        fake.ready();
        let mut ipc = Ipc::handshake(fake.clone(), "1").unwrap();
        fake.answer(
            OP_FRAME,
            json!({ "evt": "ERROR", "nonce": "1", "data": { "code": 4000, "message": "bad field" } }),
        );
        match ipc.set_activity(None) {
            Err(IpcError::Refused(why)) => assert_eq!(why, "bad field"),
            other => panic!("{other:?}"),
        }
        // Nothing more to read: the pipe is gone.
        assert!(matches!(ipc.set_activity(None), Err(IpcError::Io(_))));
    }

    #[test]
    fn the_courier_connects_only_when_there_is_something_to_show_and_retries_slowly() {
        let attempts = Rc::new(RefCell::new(0));
        let fake = Fake::default();
        let up = Rc::new(RefCell::new(false));
        let mut courier = Courier::new({
            let (attempts, fake, up) = (attempts.clone(), fake.clone(), up.clone());
            move || {
                *attempts.borrow_mut() += 1;
                if *up.borrow() {
                    Ipc::handshake(fake.clone(), "1")
                } else {
                    Err(io::Error::new(io::ErrorKind::NotFound, "no pipe"))
                }
            }
        });
        let t0 = Instant::now();
        // Nothing to show: Discord isn't even looked for.
        assert!(courier.deliver(None, t0));
        assert_eq!(*attempts.borrow(), 0);
        // Something to show, Discord not running: one try, then quiet until RETRY.
        let p = watching();
        assert!(!courier.deliver(Some(&p), t0));
        assert!(!courier.deliver(Some(&p), t0 + Duration::from_secs(5)));
        assert_eq!(*attempts.borrow(), 1);
        // Discord started meanwhile.
        *up.borrow_mut() = true;
        fake.ready().ok(1);
        assert!(courier.deliver(Some(&p), t0 + RETRY));
        assert_eq!(*attempts.borrow(), 2);
        // The same again sends nothing.
        assert!(courier.deliver(Some(&p), t0 + RETRY));
        assert_eq!(fake.sent().len(), 2, "handshake and one update");
        // Paused: cleared.
        fake.ok(2);
        assert!(courier.deliver(None, t0 + RETRY));
        assert_eq!(fake.sent()[2].1["args"]["activity"], Value::Null);
        // Discord quit (no answer): the connection is dropped, retried later.
        assert!(!courier.deliver(Some(&p), t0 + RETRY));
        assert!(courier.link.is_none());
        assert!(
            courier.deliver(None, t0 + RETRY),
            "nothing to clear once gone"
        );
    }

    /// Discord restarted in the middle of a film: nothing new to say for an hour, and yet the
    /// film has to come back to the profile.
    #[test]
    fn what_is_on_is_told_again_so_a_restarted_discord_shows_it() {
        let old = Fake::default();
        old.ready().ok(1);
        let new = Fake::default();
        new.ready().ok(1);
        let clients = Rc::new(RefCell::new(vec![new.clone(), old.clone()]));
        let mut courier = Courier::new(move || {
            let next = clients.borrow_mut().pop();
            let next = next.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            Ipc::handshake(next, "1")
        });
        let (p, t0) = (watching(), Instant::now());
        assert!(courier.deliver(Some(&p), t0));
        assert!(courier.deliver(Some(&p), t0 + REFRESH / 2));
        assert_eq!(old.sent().len(), 2, "not at every look");
        // Discord quit: found out by telling it again, and looked for from then on.
        assert!(!courier.deliver(Some(&p), t0 + REFRESH));
        assert!(courier.deliver(Some(&p), t0 + REFRESH + RETRY));
        assert_eq!(new.sent().len(), 2, "handshake and the film");
        // Nothing on: nothing to tell again.
        new.ok(2);
        assert!(courier.deliver(None, t0 + REFRESH + RETRY));
        assert!(courier.deliver(None, t0 + 5 * REFRESH));
        assert_eq!(new.sent().len(), 3);
    }

    #[test]
    fn the_app_id_is_digits_or_nothing() {
        // The real value comes from the build; only its shape is checked here.
        if let Some(id) = app_id() {
            assert!(id.bytes().all(|b| b.is_ascii_digit()));
        }
    }

    /// Against the Discord client running on this computer, with an ID no app has: proves the
    /// pipe and the framing with nothing shown on anyone's profile.
    /// `cargo test -p tutio-desktop discord -- --ignored`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn a_running_discord_answers_the_handshake() {
        let e = connect("1").err().expect("Discord refuses an unknown app");
        assert_eq!(e.kind(), io::ErrorKind::ConnectionAborted, "{e}");
    }
}
