buildscript {
    repositories {
        google()
        mavenCentral()
    }
    dependencies {
        classpath("com.android.tools.build:gradle:9.5.2")
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.2.10")
    }
}

allprojects {
    repositories {
        google()
        mavenCentral()
        // rustls-platform-verifier's Android component (published as a Maven repo on GitHub).
        maven { url = uri("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/") }
    }
}

// Tauri's Android library and its plugins' come from Cargo's copy of their crates
// (~/.cargo/registry/src/...). Built where they lie, their `build/` folder landed inside that
// copy, which their build scripts watch file by file: the list changed, so every build ran them
// again and recompiled tauri, wry and everything above them (in CI the APK's Rust was built
// twice, about two minutes). Modules from outside this project build in its own build folder.
subprojects {
    if (!projectDir.toPath().normalize().startsWith(rootDir.toPath().normalize())) {
        layout.buildDirectory.set(rootProject.layout.buildDirectory.dir("external/$name"))
    }
}

tasks.register("clean").configure {
    delete("build")
}

