//! Live smoke test against the default addon: `cargo run -p tutio-core --example smoke`
use tutio_core::aggregate::{board_catalogs, first_meta, search};
use tutio_core::{AddonClient, CINEMETA_URL};

#[tokio::main(flavor = "current_thread")]
async fn main() -> tutio_core::Result<()> {
    let client = AddonClient::default();
    let addon = client.install(CINEMETA_URL).await?;
    println!(
        "installed {} v{}",
        addon.manifest.name, addon.manifest.version
    );
    let addons = vec![addon];
    let board = board_catalogs(&addons);
    println!("board rows: {}", board.len());
    let first = &board[0];
    let metas = client
        .catalog(&addons[0], &first.kind, &first.id, &[])
        .await?;
    println!(
        "{} → {} items, e.g. {:?}",
        first.name,
        metas.len(),
        metas.first().map(|m| &m.name)
    );
    let meta = first_meta(&client, &addons, "series", "tt0386676").await?;
    println!(
        "meta: {} ({} episodes)",
        meta.preview.name,
        meta.videos.len()
    );
    let hits = search(&client, &addons, "matrix").await;
    println!("search catalogs answered: {}", hits.len());
    Ok(())
}
