//! Only the commands Tutio registers may be called, and only by windows whose capability
//! allows them (capabilities/default.json, checked by scripts/commands.test.mjs).

fn main() {
    // Only the Android build is a Tauri app; on other machines this crate is just the
    // `translate` and `update` modules, so their tests run anywhere.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    println!("cargo:rerun-if-changed=../../../crates/tutio-shell/src/lib.rs");
    println!("cargo:rerun-if-changed=src/lib.rs");
    let commands = tutio_commands(&["../../../crates/tutio-shell/src/lib.rs", "src/lib.rs"]);
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(commands)),
    )
    .expect("tauri build");
}

/// The command names in the `generate_handler![…]` lists of these files (the last path
/// segment of each entry).
fn tutio_commands(files: &[&str]) -> &'static [&'static str] {
    let mut names: Vec<&'static str> = Vec::new();
    for file in files {
        let src = std::fs::read_to_string(file).expect("read command list");
        for block in src.split("generate_handler![").skip(1) {
            let list = &block[..block.find(']').expect("closing bracket")];
            for entry in list.split(',').map(str::trim).filter(|e| !e.is_empty()) {
                let name = entry.rsplit("::").next().unwrap().to_owned();
                names.push(Box::leak(name.into_boxed_str()));
            }
        }
    }
    assert!(names.len() > 40, "only {} commands found", names.len());
    Box::leak(names.into_boxed_slice())
}
