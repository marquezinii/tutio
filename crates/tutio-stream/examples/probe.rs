//! Manual end-to-end check: `cargo run -p tutio-stream --example probe -- <magnet>`
//! Opens the torrent, then reads 1 MiB from the middle of the file through the local
//! HTTP server, exactly like mpv would after a seek.
use std::time::Instant;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tutio_stream::{FileHint, StreamEngine, TorrentSource};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let magnet = std::env::args().nth(1).expect("usage: probe <magnet>");
    let engine = StreamEngine::start(std::env::temp_dir().join("tutio-probe")).await?;
    let t = Instant::now();
    let opened = engine
        .open(&TorrentSource::Magnet(magnet), &FileHint::default())
        .await?;
    println!(
        "opened in {:?}: {} ({} bytes)",
        t.elapsed(),
        opened.file_name,
        opened.file_len
    );

    let url = opened.url.strip_prefix("http://").unwrap();
    let (host, path) = url.split_once('/').unwrap();
    let start = opened.file_len / 2;
    let end = start + 1024 * 1024 - 1;
    let mut sock = tokio::net::TcpStream::connect(host).await?;
    sock.write_all(
        format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nRange: bytes={start}-{end}\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )
    .await?;
    let mut buf = Vec::new();
    sock.read_to_end(&mut buf).await?;
    let head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    println!("{}", String::from_utf8_lossy(&buf[..head_end]));
    println!(
        "body: {} bytes, total {:?}",
        buf.len() - head_end - 4,
        t.elapsed()
    );
    engine.close(&opened.info_hash).await?;
    engine.shutdown().await;
    Ok(())
}
