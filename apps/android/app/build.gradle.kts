plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// -PneedleStore=play: the Google Play build (PLAY.md). Without it, the website's build, exactly as
// before: the same tasks, APKs, permissions, and version code. With it: no self-update
// (REQUEST_INSTALL_PACKAGES), no "All files access" (MANAGE_EXTERNAL_STORAGE), no pictures and
// videos (READ_MEDIA_IMAGES / _VIDEO), all three ABIs in one bundle (bundleRelease), and the
// version code <site code> * 1000 + -PneedlePlayBuild (1 by default).
val store = providers.gradleProperty("needleStore").orNull
require(store == null || store == "play") { "needleStore can only be play" }
val play = store == "play"
val playBuild = providers.gradleProperty("needlePlayBuild").orNull?.let {
    requireNotNull(it.toIntOrNull()?.takeIf { n -> n in 1..999 }) { "needlePlayBuild must be a number from 1 to 999" }
} ?: 1
// The website's version code; the Play build's follows from it (2.1.1: 16 and 16001).
val siteVersionCode = 18

// The optional isolated preview shares both styles with the regular app. Only its
// package, launcher and update policy differ.
val m3e = providers.gradleProperty("needleM3e").orNull?.toBooleanStrict() ?: false
require(!(m3e && play)) { "Needle M3E is a test build: it never goes to Google Play" }

val packagedAbis = providers.gradleProperty("needleAbis").orNull
    ?.split(',')?.map { it.trim() }
    ?: if (play) listOf("arm64-v8a", "armeabi-v7a", "x86_64") else listOf("arm64-v8a", "x86_64")
// armeabi-v7a (32-bit Arm, for TVs and older phones) is its own APK: -PneedleAbis=armeabi-v7a.
require(packagedAbis.isNotEmpty() && packagedAbis.all { it in listOf("arm64-v8a", "x86_64", "armeabi-v7a") }) {
    "needleAbis must contain arm64-v8a, x86_64, or armeabi-v7a, separated by commas"
}

android {
    namespace = "fyi.nnx.needle"
    compileSdk = 37

    defaultConfig {
        // The name on the phone: Needle; a test build with an id suffix is "Needle test".
        manifestPlaceholders["appName"] = "@string/app_name"
        applicationId = "fyi.nnx.needle"
        minSdk = 26
        targetSdk = 36
        versionCode = if (play) siteVersionCode * 1000 + playBuild else siteVersionCode
        versionName = "2.2.0"
        // The Play build: no update check, and nothing that needs "All files access".
        buildConfigField("boolean", "PLAY", play.toString())
        // Needle M3E: isolated test identity, no update check.
        buildConfigField("boolean", "M3E", m3e.toString())
        if (m3e) {
            applicationId = "fyi.nnx.needle.m3e"
            versionName = "$versionName-m3e"
            manifestPlaceholders["appName"] = "Needle M3E"
        }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            // The Rust core is built for these by scripts/android-build.sh.
            abiFilters += packagedAbis
        }
    }

    buildTypes {
        debug {
            buildConfigField("boolean", "TEST_LOG", "true")
            // -PneedleIdSuffix=.dev: a build that installs beside Needle from the website, which
            // has another signature.
            providers.gradleProperty("needleIdSuffix").orNull?.let {
                applicationIdSuffix = it
                manifestPlaceholders["appName"] = "Needle test"
            }
            // No Apple Music pass is put in any build: the app asks Needle's token service at
            // run time (applemusic/AppleMusicToken), the test screen too.
        }
        release {
            isMinifyEnabled = false
            buildConfigField("boolean", "TEST_LOG", "false")
            // The Play build, for a look of one's own: -PneedleIdSuffix=.dev installs it beside
            // Needle as "Needle test" (the website's release ignores the suffix, as before).
            if (play) providers.gradleProperty("needleIdSuffix").orNull?.let {
                applicationIdSuffix = it
                manifestPlaceholders["appName"] = "Needle test"
            }
        }
        // A test build for real phones (DESIGN part 17): as release builds it (not debuggable,
        // the same compiler settings), signed with the DEBUG key (never the release key),
        // without src/debug (the AM test screen, the demo data, the test files). With
        // -PneedleIdSuffix=.dev it installs beside Needle as "Needle test". Its only extra: the
        // NeedleVideo log lines (TEST_LOG), for the numbers.
        create("preview") {
            initWith(getByName("release"))
            signingConfig = signingConfigs.getByName("debug")
            isDebuggable = false
            matchingFallbacks += listOf("release")
            buildConfigField("boolean", "TEST_LOG", "true")
            providers.gradleProperty("needleIdSuffix").orNull?.let {
                applicationIdSuffix = it
                manifestPlaceholders["appName"] = "Needle test"
            }
        }
    }

    packaging {
        // Library files are unpacked on the phone, so Needle's Dolby decoder (a program, named
        // libneedle_ffmpeg.so) can be run from there.
        jniLibs {
            useLegacyPackaging = true
        }
    }

    buildFeatures {
        compose = true
        // BuildConfig.DEBUG and the version, for the app's own code.
        buildConfig = true
    }

    // The website's Privacy and Help pages ship inside the app, read in its own pages.
    sourceSets["main"].assets.directories.add(layout.buildDirectory.dir("generated/site-assets").get().asFile.path)
    // The Apple Music player page, from assets/apple-music-player (see copyAppleMusicPage).
    sourceSets["main"].assets.directories.add(layout.buildDirectory.dir("generated/apple-music-player").get().asFile.path)
    // Needle's fonts and their licences, from assets/fonts (see copyFonts).
    sourceSets["main"].res.directories.add(layout.buildDirectory.dir("generated/needle-fonts-res").get().asFile.path)
    sourceSets["main"].assets.directories.add(layout.buildDirectory.dir("generated/font-licences").get().asFile.path)

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// The Play build's manifest (src/play/AndroidManifest.xml) over the main one: it only takes
// permissions away. The website's build never sees it.
if (play) androidComponents {
    onVariants { variant -> variant.sources.manifests.addStaticManifestFile("src/play/AndroidManifest.xml") }
}
// Needle M3E's manifest over the main one: its own icon and labels, and no installing of updates.
if (m3e) {
    android.sourceSets["main"].res.directories.add("src/m3e/res")
    androidComponents {
        onVariants { variant -> variant.sources.manifests.addStaticManifestFile("src/m3e/AndroidManifest.xml") }
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    // The real org.json for unit tests (Android's own is only a stub there).
    testImplementation("org.json:json:20240303")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    val composeBom = platform("androidx.compose:compose-bom:2026.09.00")
    implementation(composeBom)
    // Material 3 Expressive: the first stable Material 3 with its components (Needle M3E uses them).
    implementation("androidx.compose.material3:material3:1.5.0")
    implementation("androidx.compose.material:material-icons-extended:1.7.8")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.13.0")
    // The QR scanner requests Fragment 1.0.0; result launchers require 1.3 or newer.
    implementation("androidx.fragment:fragment:1.9.1")
    implementation("androidx.core:core-ktx:1.19.1")
    // The splash screen, the same on every Android version.
    implementation("androidx.core:core-splashscreen:1.2.0")
    // A foldable's hinge and posture (half closed: tabletop or book).
    implementation("androidx.window:window:1.5.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("io.coil-kt.coil3:coil-compose:3.6.3")
    // Covers from Needle on a computer, over the home network.
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.6.3")
    implementation("androidx.media3:media3-session:1.11.1")
    // A music video's PICTURE (Apache-2.0): a picture-only player that follows Needle's clock
    // (video/PictureEngine.kt). The video's sound plays in Needle's own engine.
    implementation("androidx.media3:media3-exoplayer:1.11.1")
    // The Apple Music player's hidden web view: its page from the APK at https://needle.localhost,
    // and a message channel that only that page can use.
    implementation("androidx.webkit:webkit:1.14.0")
    // The playing cover's colour for the full player.
    implementation("androidx.palette:palette-ktx:1.0.0")
    // A full Material colour scheme from one cover colour (Material's own colour maths).
    implementation("com.materialkolor:material-color-utilities:5.0.1")
    // UniFFI's Kotlin bindings call the Rust library through JNA.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // Scans the QR code of Needle on a computer (Google's scanner: no camera permission).
    implementation("com.google.android.gms:play-services-code-scanner:16.1.0")
    // Frosted glass for the dock and the floating player: the page behind blurred (Android 12+).
    implementation("dev.chrisbanes.haze:haze:2.1.0")
    implementation("dev.chrisbanes.haze:haze-blur:2.1.0")
    // The glass trial (GLASS-TRIAL.md): Haze's glass, at the same version as haze.
    implementation("dev.chrisbanes.haze:haze-glass:2.1.0")
    // Lyrics translated on the phone (Google's ML Kit: the language found, then translated
    // on the device; each language's model downloads once, on Wi-Fi).
    implementation("com.google.mlkit:translate:17.0.3")
    implementation("com.google.mlkit:language-id:17.0.6")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-play-services:1.11.0")
    // Needle on a Wear OS watch (the wear app): what plays, to the watch; its presses, back.
    implementation("com.google.android.gms:play-services-wearable:20.0.1")
    // Home screen widgets.
    implementation("androidx.glance:glance-appwidget:1.2.0")
    implementation("androidx.glance:glance-material3:1.2.0")
    // Discord's library, for the Discord status: closed source, so not in git (see MOBILE.md).
    // Without it the app builds the same, with no Discord status.
    val discordSdk = file("libs/discord_partner_sdk.aar")
    if (discordSdk.exists()) implementation(files(discordSdk))
}

// The fonts every Needle has (assets/fonts, fetched by scripts/fetch-fonts.py), as Android
// resources (lowercase names: Inter-400.ttf is R.font.inter_400), and their licences in the
// app's assets. Poster stays Roboto Flex on Android (res/font/roboto_flex.ttf).
val copyFonts by tasks.registering(Sync::class) {
    from(rootProject.file("../../assets/fonts")) {
        include("*.ttf")
        exclude("Poster-*")
        rename { it.lowercase().replace(Regex("[^a-z0-9.]"), "_") }
    }
    into(layout.buildDirectory.dir("generated/needle-fonts-res/font"))
}
val copyFontLicences by tasks.registering(Sync::class) {
    from(rootProject.file("../../assets/fonts")) {
        include("*-OFL.txt")
        exclude("Poster-*")
    }
    into(layout.buildDirectory.dir("generated/font-licences/licenses"))
}
tasks.named("preBuild") { dependsOn(copyFonts, copyFontLicences) }

// Copies the website's Privacy and Help pages in, so the app always has the current words.
val copySitePages by tasks.registering(Sync::class) {
    from(rootProject.file("../../website/public")) { include("privacy.html", "help.html") }
    into(layout.buildDirectory.dir("generated/site-assets/site"))
}
tasks.named("preBuild") { dependsOn(copySitePages) }

// The Apple Music player page (one page for every system, assets/apple-music-player), into the
// APK's assets: served to the hidden web view at https://needle.localhost/.
val copyAppleMusicPage by tasks.registering(Sync::class) {
    from(rootProject.file("../../assets/apple-music-player")) { include("*.html", "*.js") }
    into(layout.buildDirectory.dir("generated/apple-music-player/apple-music-player"))
}
tasks.named("preBuild") { dependsOn(copyAppleMusicPage) }
