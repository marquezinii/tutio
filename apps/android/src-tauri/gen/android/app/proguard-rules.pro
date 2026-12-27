# rustls-platform-verifier: called from Rust through JNI, so R8 cannot see the uses.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
