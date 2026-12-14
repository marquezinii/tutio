fn main() {
    // Only the Android build is a Tauri app; on other machines this crate is just the
    // `translate` module, so its tests run anywhere.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        tauri_build::build()
    }
}
