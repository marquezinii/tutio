//! The engine against another librqbit session on 127.0.0.1. No DHT, no tracker and no local
//! discovery, so nothing leaves this machine.

use std::net::Ipv4Addr;
use std::time::Duration;

use librqbit::spawn_utils::BlockingSpawner;
use librqbit::{CreateTorrentOptions, ListenerOptions, create_torrent};
use tokio::time::{Instant, timeout};

use super::*;

/// The film every test shares.
const FILM: usize = 8 << 20;

struct Swarm {
    root: PathBuf,
    /// The torrent file, as librqbit hands it over.
    torrent: Vec<u8>,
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
        }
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
