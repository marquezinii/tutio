import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// Release signing on this machine. keystore.properties (gitignored) holds storeFile, password and
// keyAlias, and points at %USERPROFILE%\.tauri\tutio-android.jks. Without it the release APK comes
// out unsigned: that is how CI builds it, and signs it in a job of its own (android-sign).
val keystoreProperties = Properties().apply {
    val propFile = rootProject.file("keystore.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

android {
    compileSdk = 37
    namespace = "app.tutio.android"
    defaultConfig {
        // Plain http stays allowed in release: torrents play from the app's own server at
        // http://127.0.0.1, and many add-on and IPTV streams are http. Media3 obeys this flag.
        // res/xml/network_security_config.xml must agree: it takes precedence on Android 7+.
        manifestPlaceholders["usesCleartextTraffic"] = "true"
        applicationId = "app.tutio.android"
        minSdk = 24
        targetSdk = 37
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    if (keystoreProperties.containsKey("storeFile")) {
        signingConfigs {
            create("release") {
                storeFile = file(keystoreProperties.getProperty("storeFile"))
                storePassword = keystoreProperties.getProperty("password")
                keyAlias = keystoreProperties.getProperty("keyAlias")
                keyPassword = keystoreProperties.getProperty("password")
            }
        }
    }
    buildTypes {
        getByName("debug") {
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfigs.findByName("release")?.let { signingConfig = it }
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.18.0")
    implementation("androidx.appcompat:appcompat:1.8.0")
    implementation("androidx.activity:activity-ktx:1.13.1")
    implementation("com.google.android.material:material:1.14.0")
    implementation("androidx.lifecycle:lifecycle-process:2.11.1")
    // Video (PlayerPlugin): Media3 with HLS, the caption view, and ffmpeg audio for the
    // AC3/EAC3/DTS/TrueHD tracks common in films that phones can't decode themselves.
    implementation("androidx.media3:media3-exoplayer:1.11.2")
    implementation("androidx.media3:media3-exoplayer-hls:1.11.2")
    implementation("androidx.media3:media3-exoplayer-dash:1.11.2")
    implementation("androidx.media3:media3-ui:1.11.2")
    // Headset buttons and media keys (SystemControls.kt).
    implementation("androidx.media3:media3-session:1.11.2")
    // Its newest release, built for Media3 1.9. Jellyfin's own apps ship it with 1.11 too: all it
    // calls is still there. Check that again (a film with AC3 sound) when Media3 moves.
    implementation("org.jellyfin.media3:media3-ffmpeg-decoder:1.9.0+1")
    // Kotlin half of rustls-platform-verifier (Android trust store for Rust's HTTPS). Must
    // match the rustls-platform-verifier-android version in Cargo.lock.
    implementation("org.rustls:rustls-platform-verifier:0.2.0")
    testImplementation("junit:junit:4.13.2")
    // Reads the sound modes' numbers and reference levels in SoundTest. The version the app
    // already gets through Tauri (pinned below); org.json is only a stub on the plain JVM.
    testImplementation("com.fasterxml.jackson.core:jackson-databind:2.13.5")
}

// SoundTest reads these two from the core: without them here, new numbers in the sound modes left
// the task "up to date" and the tests of the old ones green.
tasks.withType<Test>().configureEach {
    inputs.files(listOf("src/sound.json", "tests/sound-cases.json").map { rootProject.file("../../../../../crates/tutio-core/$it") })
        .withPathSensitivity(PathSensitivity.NONE)
}

// Jackson 2.14+ (Tauri asks for 2.15) links java.lang.BootstrapMethodError, which Android 7
// doesn't have: Tauri's plugin bridge crashed as Tutio started there. 2.13 is the last line
// that runs on Android 7, and Tauri only uses its long-standing basics (ObjectMapper, JsonNode).
configurations.all {
    resolutionStrategy.force(
        "com.fasterxml.jackson.core:jackson-databind:2.13.5",
        "com.fasterxml.jackson.core:jackson-core:2.13.5",
        "com.fasterxml.jackson.core:jackson-annotations:2.13.5",
        "com.fasterxml.jackson.datatype:jackson-datatype-json-org:2.13.5",
    )
}

apply(from = file("tauri.build.gradle.kts"))
