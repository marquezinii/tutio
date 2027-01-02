//! The engine against a real swarm of one: a librqbit session on 127.0.0.1 that has the whole
//! file. No DHT, no tracker and no local discovery, so nothing leaves this machine.

use std::collections::BTreeMap;
use std::io::IoSlice;
use std::net::Ipv4Addr;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use librqbit::spawn_utils::BlockingSpawner;
use librqbit::storage::{BoxStorageFactory, StorageFactory, TorrentStorage};
use librqbit::{
    CreateTorrentOptions, ListenerOptions, ManagedTorrentShared, TorrentMetadata, create_torrent,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::time::{Instant, timeout};

use super::*;

/// The film every test shares, and the slow seeder's speed: the film lasts long past any test.
const FILM: usize = 8 << 20;
const SLOW: NonZeroU32 = NonZeroU32::new(64 << 10).unwrap();

struct Swarm {
    root: PathBuf,
    /// The torrent file, as librqbit hands it over.
    torrent: Vec<u8>,
    hash: String,
    /// Where in the seeder's folder its files are ("" for a film alone).
    folder: String,
}

impl Swarm {
    async fn new(what: &str) -> Self {
        Self::of(what, "movie.mkv", &["movie.mkv"]).await
    }

    /// A torrent of `shared`, a file or a folder of the seeder's, with these `files` in it.
    async fn of(what: &str, shared: &str, files: &[&str]) -> Self {
        Self::sized(what, shared, files, FILM).await
    }

    async fn sized(what: &str, shared: &str, files: &[&str], len: usize) -> Self {
        let root = std::env::temp_dir().join(format!(
            "tutio-swarm-{what}-{}-{:x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir_all(root.join("torrents")).unwrap();
        for file in files {
            let path = root.join("seed").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, film(0..len)).unwrap();
        }
        let made = create_torrent(
            &root.join("seed").join(shared),
            CreateTorrentOptions {
                piece_length: Some(32 << 10),
                ..Default::default()
            },
            &BlockingSpawner::new(1),
        )
        .await
        .unwrap();
        Self {
            root,
            torrent: made.as_bytes().unwrap().to_vec(),
            hash: made.info_hash().as_string(),
            folder: if files == [shared] { "" } else { shared }.to_owned(),
        }
    }

    /// Somebody with the whole file, on this port (0: any).
    async fn seeder(&self, port: u16, upload: Option<NonZeroU32>) -> Arc<Session> {
        let seed = self.root.join("seed").join(&self.folder);
        let start = || {
            Session::new_with_opts(
                seed.clone(),
                SessionOptions {
                    listen: Some(ListenerOptions {
                        listen_addr: (Ipv4Addr::LOCALHOST, port).into(),
                        ..Default::default()
                    }),
                    ratelimits: LimitsConfig {
                        upload_bps: upload,
                        download_bps: None,
                    },
                    ..alone()
                },
            )
        };
        // The port of a seeder just stopped may take a moment to come free.
        let session = timeout(Duration::from_secs(10), async {
            loop {
                match start().await {
                    Ok(session) => return session,
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        })
        .await
        .expect("the seeder's port stayed taken");
        let handle = session
            .add_torrent(
                AddTorrent::from_bytes(self.torrent.clone()),
                Some(AddTorrentOptions {
                    overwrite: true,
                    output_folder: Some(seed.to_string_lossy().into_owned()),
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        timeout(Duration::from_secs(10), handle.wait_until_completed())
            .await
            .unwrap()
            .unwrap();
        session
    }

    async fn engine(&self) -> StreamEngine {
        self.engine_on(SafeStorageFactory.boxed()).await
    }

    async fn engine_on(&self, storage: BoxStorageFactory) -> StreamEngine {
        let cache = self.root.join("torrents");
        let session = Session::new_with_opts(
            cache.clone(),
            SessionOptions {
                default_storage_factory: Some(storage),
                ..alone()
            },
        )
        .await
        .unwrap();
        StreamEngine::serve(session, cache).await.unwrap()
    }

    fn source(&self) -> TorrentSource {
        TorrentSource::InfoHash {
            info_hash: self.hash.clone(),
            file_idx: None,
            sources: Vec::new(),
        }
    }

    /// The film opened as `play` opens it, once its metadata came from this seeder.
    async fn open(&self, engine: &StreamEngine, seeder: &Session) -> OpenedStream {
        self.meet(engine, seeder).await;
        engine
            .open(&self.source(), &FileHint::default())
            .await
            .unwrap()
    }

    /// How much of each file is here, by name: a torrent made from a folder has its files as the disk
    /// lists them, and Linux lists them by a hash that differs from one machine to another.
    fn here(&self, engine: &StreamEngine) -> Vec<u64> {
        let torrent = engine.torrent(&self.hash).unwrap();
        let progress = torrent.stats().file_progress;
        let by_name: BTreeMap<_, _> = torrent
            .with_metadata(|m| {
                let names = m.file_infos.iter().map(|f| f.relative_filename.clone());
                names.zip(progress.clone()).collect()
            })
            .unwrap();
        by_name.into_values().collect()
    }

    /// Waits for `bytes` of a file, and then as a film goes on once it is all here: librqbit lets go
    /// of whoever has it all at that very moment, and a file asked for right then is asked of nobody.
    async fn came(&self, engine: &StreamEngine, file: usize, bytes: usize) {
        timeout(SOON * 4, async {
            while self.here(engine)[file] < bytes as u64 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("it never came");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    /// The torrent's metadata and this seeder's address, which nothing else would give here.
    async fn meet(&self, engine: &StreamEngine, seeder: &Session) {
        engine
            .state
            .session
            .add_torrent(
                AddTorrent::from_bytes(self.torrent.clone()),
                Some(AddTorrentOptions {
                    initial_peers: Some(vec![seeder.listen_addr().unwrap()]),
                    ..add_options(self.hash.clone())
                }),
            )
            .await
            .unwrap();
    }

    /// Waits until the engine says it has this many peers on the film.
    async fn peers(&self, engine: &StreamEngine, wanted: u32, limit: Duration) -> bool {
        timeout(limit, async {
            while engine.stats(&self.hash).map(|s| s.peers) != Some(wanted) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .is_ok()
    }

    fn downloaded(&self, engine: &StreamEngine) -> u64 {
        engine.torrent(&self.hash).unwrap().stats().progress_bytes
    }
}

impl Drop for Swarm {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

/// The film's bytes in this range.
fn film(range: std::ops::Range<usize>) -> Vec<u8> {
    range.map(|i| (i % 251) as u8).collect()
}

/// Asks the engine for the film as a player does, and leaves the answer's headers read.
async fn watch(opened: &OpenedStream) -> TcpStream {
    let (host, path) = opened
        .url
        .strip_prefix("http://")
        .unwrap()
        .split_once('/')
        .unwrap();
    let mut conn = TcpStream::connect(host).await.unwrap();
    conn.write_all(format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut headers = Vec::new();
    while !headers.ends_with(b"\r\n\r\n") {
        headers.push(timeout(SOON, conn.read_u8()).await.unwrap().unwrap());
    }
    assert!(headers.starts_with(b"HTTP/1.1 200"));
    conn
}

/// The engine's storage, except that the first piece to arrive whole stays in its check (read
/// back from the disk to be hashed) until the test lets it go.
#[derive(Clone)]
struct HeldCheck {
    written: Arc<AtomicBool>,
    checking: Arc<Semaphore>,
    release: Arc<Semaphore>,
}

impl HeldCheck {
    fn new() -> Self {
        Self {
            written: Arc::default(),
            checking: Arc::new(Semaphore::new(0)),
            release: Arc::new(Semaphore::new(0)),
        }
    }
}

impl StorageFactory for HeldCheck {
    type Storage = HeldStorage;

    fn create(
        &self,
        shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<HeldStorage> {
        Ok(HeldStorage {
            inner: Box::new(SafeStorageFactory.create(shared, metadata)?),
            check: self.clone(),
        })
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

struct HeldStorage {
    inner: Box<dyn TorrentStorage>,
    check: HeldCheck,
}

impl TorrentStorage for HeldStorage {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        self.inner.init(shared, metadata)
    }

    fn pread_exact(&self, file_id: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.inner.pread_exact(file_id, offset, buf)?;
        // Nobody reads a piece before its check: the first read after a write is one.
        if self.check.written.swap(false, Ordering::SeqCst) {
            self.check.checking.add_permits(1);
            let since = Instant::now();
            while self.check.release.available_permits() == 0 && since.elapsed() < SOON {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
    }

    fn pwrite_all(&self, file_id: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.check.written.store(true, Ordering::SeqCst);
        self.inner.pwrite_all(file_id, offset, buf)
    }

    fn pwrite_all_vectored(
        &self,
        file_id: usize,
        offset: u64,
        bufs: [IoSlice<'_>; 2],
    ) -> Result<usize> {
        self.check.written.store(true, Ordering::SeqCst);
        self.inner.pwrite_all_vectored(file_id, offset, bufs)
    }

    fn remove_file(&self, file_id: usize, filename: &Path) -> Result<()> {
        self.inner.remove_file(file_id, filename)
    }

    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        self.inner.remove_directory_if_empty(path)
    }

    fn ensure_file_length(&self, file_id: usize, length: u64) -> Result<()> {
        self.inner.ensure_file_length(file_id, length)
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Self {
            inner: self.inner.take()?,
            check: self.check.clone(),
        }))
    }
}

fn alone() -> SessionOptions {
    SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ..Default::default()
    }
}

const SOON: Duration = Duration::from_secs(5);

/// The network goes away and comes back: librqbit puts every lost peer to sleep, for longer at
/// each try (10 s at the least), and ignores their addresses meanwhile. Told that the network is
/// back, the engine looks for them at once, and what was downloaded stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_torrent_finds_its_peers_again_when_the_network_comes_back() {
    let swarm = Swarm::new("network").await;
    let seeder = swarm.seeder(0, Some(SLOW)).await;
    let port = seeder.listen_addr().unwrap().port();
    let engine = swarm.engine().await;
    swarm.open(&engine, &seeder).await;
    assert!(swarm.peers(&engine, 1, SOON).await);
    timeout(SOON, async {
        while swarm.downloaded(&engine) == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("nothing came");

    // With a peer at hand there is nothing to look for: the one it has is kept.
    engine.resume(&swarm.hash).await.unwrap();
    assert_eq!(engine.stats(&swarm.hash).unwrap().peers, 1);

    seeder.stop().await;
    assert!(swarm.peers(&engine, 0, SOON).await);
    let had = swarm.downloaded(&engine);
    let seeder = swarm.seeder(port, Some(SLOW)).await;
    engine.resume(&swarm.hash).await.unwrap();
    assert!(swarm.peers(&engine, 1, SOON).await, "the peer sleeps on");
    assert!(swarm.downloaded(&engine) >= had, "what was there is kept");

    engine.shutdown().await;
    seeder.stop().await;
}

/// The app left the screen with the film paused: nothing comes and nothing goes until it is
/// back. The player's open connection then carries on from where it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resting_torrent_moves_nothing_until_it_is_resumed() {
    let swarm = Swarm::new("rest").await;
    let seeder = swarm.seeder(0, Some(SLOW)).await;
    let engine = swarm.engine().await;
    let opened = swarm.open(&engine, &seeder).await;
    let mut player = watch(&opened).await;
    let mut start = vec![0; 32 << 10];
    timeout(SOON, player.read_exact(&mut start))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(start, film(0..32 << 10));

    engine.rest(&swarm.hash).await.unwrap();
    engine.rest(&swarm.hash).await.unwrap(); // already resting: nothing to do
    assert_eq!(engine.stats(&swarm.hash), None, "nobody is connected");
    let had = swarm.downloaded(&engine);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(swarm.downloaded(&engine), had);
    // Android's player gives up a silent read and asks again, for as long as this lasts.
    let mut asked_again = watch(&opened).await;

    engine.resume(&swarm.hash).await.unwrap();
    let mut more = vec![0; 256 << 10];
    timeout(SOON * 2, player.read_exact(&mut more))
        .await
        .expect("the stream never went on")
        .unwrap();
    assert_eq!(more, film(32 << 10..288 << 10));
    let mut all = vec![0; 288 << 10];
    timeout(SOON, asked_again.read_exact(&mut all))
        .await
        .expect("asked while resting, never answered")
        .unwrap();
    assert_eq!(all, film(0..288 << 10));

    // Closed while resting, it goes with its data as any other.
    engine.rest(&swarm.hash).await.unwrap();
    engine.close(&swarm.hash).await.unwrap();
    assert!(engine.torrent(&swarm.hash).is_none());
    assert!(!swarm.root.join("torrents").join(&swarm.hash).exists());
    engine.shutdown().await;
    seeder.stop().await;
}

/// A piece that came whole is checked before it counts, and the torrent may be paused meanwhile:
/// librqbit then forgets it and takes the copy that comes later for one it has. The film stopped
/// there for good, whoever had it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_piece_in_its_check_when_the_torrent_rests_is_not_lost() {
    let swarm = Swarm::new("check").await;
    let seeder = swarm.seeder(0, None).await;
    let check = HeldCheck::new();
    let engine = swarm.engine_on(check.clone().boxed()).await;
    let opened = swarm.open(&engine, &seeder).await;
    let mut player = watch(&opened).await;
    timeout(SOON, check.checking.acquire())
        .await
        .expect("no piece came")
        .unwrap()
        .forget();

    engine.rest(&swarm.hash).await.unwrap();
    check.release.add_permits(1);
    engine.resume(&swarm.hash).await.unwrap();
    let mut film_start = vec![0; 256 << 10];
    timeout(SOON, player.read_exact(&mut film_start))
        .await
        .expect("the stream never went on")
        .unwrap();
    assert_eq!(film_start, film(0..256 << 10));

    engine.shutdown().await;
    seeder.stop().await;
}

/// Back and Watch again: the torrent file and the peers are at hand, so the film opens without
/// asking anybody for its metadata. (Here nobody could even be asked: no DHT, no tracker.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_torrent_just_closed_opens_again_without_asking_for_its_metadata() {
    let swarm = Swarm::new("again").await;
    let seeder = swarm.seeder(0, Some(SLOW)).await;
    let engine = swarm.engine().await;
    swarm.open(&engine, &seeder).await;
    assert!(swarm.peers(&engine, 1, SOON).await);
    engine.close(&swarm.hash).await.unwrap();
    assert!(engine.torrent(&swarm.hash).is_none(), "gone, with its data");

    let opened = engine
        .open(&swarm.source(), &FileHint::default())
        .await
        .expect("asked for the metadata again");
    assert_eq!(opened.file_name, "movie.mkv");
    assert!(
        swarm.peers(&engine, 1, SOON).await,
        "its peer was forgotten"
    );

    engine.shutdown().await;
    seeder.stop().await;
}

/// Watching a torrent shares it too, but never with the whole of the home's upload.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sharing_leaves_room_on_the_line() {
    let swarm = Swarm::new("upload").await;
    // The engine's own session, off the network, with the whole film already.
    let ours = Session::new_with_opts(
        swarm.root.clone(),
        SessionOptions {
            disable_trackers: true,
            disable_local_service_discovery: true,
            ..session_options(&swarm.root.join("dht.json"), DhtMode::Off)
        },
    )
    .await
    .unwrap();
    // Somebody who wants it.
    let other = Session::new_with_opts(
        swarm.root.join("other"),
        SessionOptions {
            listen: Some(ListenerOptions {
                listen_addr: (Ipv4Addr::LOCALHOST, 0).into(),
                ..Default::default()
            }),
            ..alone()
        },
    )
    .await
    .unwrap();
    let theirs = other
        .add_torrent(AddTorrent::from_bytes(swarm.torrent.clone()), None)
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    theirs.wait_until_initialized().await.unwrap();
    ours.add_torrent(
        AddTorrent::from_bytes(swarm.torrent.clone()),
        Some(AddTorrentOptions {
            overwrite: true,
            sub_folder: Some("seed".into()),
            initial_peers: Some(vec![other.listen_addr().unwrap()]),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    timeout(SOON, async {
        while theirs.stats().progress_bytes == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("nothing was shared");
    let started = Instant::now();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let sent = theirs.stats().progress_bytes;
    // One second's worth may go at once, on top of what the time that passed allows.
    let allowed = u64::from(UPLOAD_LIMIT.get()) * (started.elapsed().as_secs() + 2);
    assert!(sent <= allowed, "{sent} bytes sent, {allowed} allowed");
    other.stop().await;
    ours.stop().await;
}

fn episode(n: u32) -> FileHint {
    FileHint {
        name: None,
        episode: Some((Some(1), n)),
    }
}

const PACK: [&str; 2] = ["pack/Show.S01E01.mkv", "pack/Show.S01E02.mkv"];

/// Predictive Preloading (`docs/predictive-preloading.md`) in a season pack: the next episode comes
/// beside the one playing, which loses nothing, and starts from what came of it, with nobody left to
/// fetch it from again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_next_episode_of_a_pack_comes_beside_the_one_playing() {
    let swarm = Swarm::of("next", "pack", &PACK).await;
    let seeder = swarm.seeder(0, None).await;
    let engine = swarm.engine().await;
    swarm.meet(&engine, &seeder).await;
    let here = || swarm.here(&engine);
    let done = || engine.stats(&swarm.hash).unwrap().done;
    let read = async |opened: &OpenedStream| {
        let mut bytes = vec![0; FILM];
        let mut player = watch(opened).await;
        timeout(SOON, player.read_exact(&mut bytes))
            .await
            .unwrap()
            .unwrap();
        bytes == film(0..FILM)
    };

    let first = engine.open(&swarm.source(), &episode(1)).await.unwrap();
    swarm.came(&engine, 0, FILM).await;
    assert!(done());
    assert_eq!(here()[1], 0, "nothing of the next one yet");

    let ahead = engine
        .open_next(&swarm.source(), &episode(2))
        .await
        .unwrap();
    assert!(done(), "the one playing still takes no more of the network");
    swarm.came(&engine, 1, FILM).await;
    assert!(read(&first).await, "the one playing is as it was");

    seeder.stop().await;
    let second = engine.open(&swarm.source(), &episode(2)).await.unwrap();
    assert_eq!(
        second.url, ahead.url,
        "what the player loaded of it is this one's"
    );
    // The one that ended, and what was opened ahead, are let go of.
    engine.close(&swarm.hash).await.unwrap();
    engine.close_next(&swarm.hash).await.unwrap();
    assert!(read(&second).await, "fetched all over again");

    // Any other episode gets a fresh copy, as it always did: the watched ones go.
    let third = engine.open(&swarm.source(), &episode(1)).await.unwrap();
    assert_eq!(here(), [0, 0], "watched episodes stay on the disk");
    assert_ne!(
        third.url, first.url,
        "a player may hold what it read of the old"
    );
    engine.close(&swarm.hash).await.unwrap();
    engine.close(&swarm.hash).await.unwrap();
    assert!(engine.torrent(&swarm.hash).is_none());
    engine.shutdown().await;
}

/// The film may need the connection again, and the person may never get to the next episode: only its
/// beginning comes before its turn, and the rest of it once it plays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_beginning_of_the_next_episode_comes_ahead() {
    const EPISODE: usize = 40 << 20;
    const BEGINNING: usize = 32 << 20;
    let swarm = Swarm::sized("beginning", "pack", &PACK, EPISODE).await;
    let seeder = swarm.seeder(0, None).await;
    let engine = swarm.engine().await;
    swarm.meet(&engine, &seeder).await;

    let ahead = engine.open_next(&swarm.source(), &episode(2)).await;
    swarm.came(&engine, 1, BEGINNING).await;
    let here = swarm.here(&engine);
    assert_eq!(here, [0, BEGINNING as u64], "more than its beginning came");

    let second = engine.open(&swarm.source(), &episode(2)).await.unwrap();
    assert_eq!(second.url, ahead.unwrap().url);
    swarm.came(&engine, 1, EPISODE).await;
    engine.shutdown().await;
}

/// Once an episode is all here, librqbit lets go of everybody who has the whole torrent, and they are
/// who has the next one: opened at its turn, or again after a close, it comes from them, with nobody
/// to look for. (Here nobody could be found: no DHT, no tracker.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_had_an_episode_that_is_all_here_is_asked_for_the_next_one() {
    let swarm = Swarm::of("handed", "pack", &PACK).await;
    let seeder = swarm.seeder(0, None).await;
    let engine = swarm.engine().await;
    swarm.meet(&engine, &seeder).await;
    engine.open(&swarm.source(), &episode(1)).await.unwrap();
    swarm.came(&engine, 0, FILM).await;
    assert_eq!(engine.stats(&swarm.hash).unwrap().peers, 0, "let go");

    engine.open(&swarm.source(), &episode(2)).await.unwrap();
    swarm.came(&engine, 1, FILM).await;
    engine.close(&swarm.hash).await.unwrap();
    engine.close(&swarm.hash).await.unwrap();
    assert!(engine.torrent(&swarm.hash).is_none());

    engine.open(&swarm.source(), &episode(1)).await.unwrap();
    swarm.came(&engine, 0, FILM).await;
    engine.shutdown().await;
    seeder.stop().await;
}

/// At its turn, an episode opened ahead needs room only for what is still to come of it; without
/// that much, the episodes watched make place first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_episode_opened_ahead_needs_room_only_for_what_is_still_to_come() {
    let swarm = Swarm::of("full", "pack", &PACK).await;
    let engine = swarm.engine().await;
    let left = |bytes: u64| *engine.free.lock().unwrap() = Some(DISK_RESERVE + bytes);

    for whole in [true, false] {
        let seeder = swarm.seeder(0, None).await;
        swarm.meet(&engine, &seeder).await;
        left(FILM as u64);
        engine.open(&swarm.source(), &episode(1)).await.unwrap();
        swarm.came(&engine, 0, FILM).await;
        left(FILM as u64 - 1);
        let refused = engine.open_next(&swarm.source(), &episode(2)).await;
        assert_eq!(refused.unwrap_err().to_string(), "no_space");
        if !whole {
            seeder.stop().await;
        }
        left(FILM as u64);
        engine
            .open_next(&swarm.source(), &episode(2))
            .await
            .unwrap();
        if whole {
            swarm.came(&engine, 1, FILM).await;
        }

        left(0);
        let second = engine.open(&swarm.source(), &episode(2)).await;
        if whole {
            second.unwrap();
            assert_eq!(swarm.here(&engine), [FILM as u64; 2]);
            engine.close(&swarm.hash).await.unwrap();
            seeder.stop().await;
        } else {
            assert_eq!(second.unwrap_err().to_string(), "no_space");
            let left: u64 = swarm.here(&engine).iter().sum();
            assert_eq!(left, 0, "what was watched had to make place");
        }
        engine.close_next(&swarm.hash).await.unwrap();
        engine.close(&swarm.hash).await.unwrap();
        assert!(engine.torrent(&swarm.hash).is_none());
    }
    engine.shutdown().await;
}
