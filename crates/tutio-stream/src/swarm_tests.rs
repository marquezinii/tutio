//! The engine against a real swarm of one: a librqbit session on 127.0.0.1 that has the whole
//! file. No DHT, no tracker and no local discovery, so nothing leaves this machine.

use std::net::Ipv4Addr;
use std::num::NonZeroU32;
use std::time::Duration;

use librqbit::spawn_utils::BlockingSpawner;
use librqbit::{CreateTorrentOptions, ListenerOptions, create_torrent};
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
}

impl Swarm {
    async fn new(what: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "tutio-swarm-{what}-{}-{:x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir_all(root.join("seed")).unwrap();
        std::fs::create_dir_all(root.join("torrents")).unwrap();
        std::fs::write(root.join("seed/movie.mkv"), film(0..FILM)).unwrap();
        let made = create_torrent(
            &root.join("seed/movie.mkv"),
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
        }
    }

    /// Somebody with the whole file, on this port (0: any).
    async fn seeder(&self, port: u16, upload: Option<NonZeroU32>) -> Arc<Session> {
        let seed = self.root.join("seed");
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
        let cache = self.root.join("torrents");
        let session = Session::new_with_opts(
            cache.clone(),
            SessionOptions {
                default_storage_factory: Some(SafeStorageFactory.boxed()),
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
        engine
            .open(&self.source(), &FileHint::default())
            .await
            .unwrap()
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

fn alone() -> SessionOptions {
    SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ..Default::default()
    }
}

const SOON: Duration = Duration::from_secs(5);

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
