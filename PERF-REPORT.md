# Needle Performance & Build-Time Report

- **Branch**: `perf-neon-1217` (base commit `3c1c4f7d`)
- **Host / Toolchain**: Windows 11 (`x86_64-pc-windows-msvc`), `rustc 1.98.1`, `cargo 1.98.1`, `cargo-ndk 4.1.2`, Android NDK `29.0.14206865`, Gradle `9.8.0`
- **Scope**: Runtime performance across shared Rust core, mobile/Mac UniFFI bridge, Windows/Linux GPUI, Android (Glass, Material, M3E, adaptive, TV) & Wear OS, iOS/iPadOS & Apple Watch, and macOS SwiftUI; plus clean, cached, no-op, incremental, and UI-only build times across Cargo, Gradle, UniFFI binding generation, and platform build scripts.

---

## 1. Runtime Benchmarks (10,000-Track Synthetic Library)

All runtime benchmarks run against isolated temporary directories populated with a deterministic synthetic dataset: **10,000 tracks**, **900 albums**, **350 artists**, **3,000 listening history events**, and **20 playlists** (manual + smart).

### Reproducible Commands

```powershell
# Debug profile
cargo test --locked -p needle-core --test perf_bench -- --ignored --nocapture
cargo test --locked -p needle-mobile --test perf_bench -- --ignored --nocapture

# Optimized mobile-dev profile (opt-level = 2)
cargo test --profile mobile-dev --locked -p needle-core --test perf_bench -- --ignored --nocapture
cargo test --profile mobile-dev --locked -p needle-mobile --test perf_bench -- --ignored --nocapture
```

### `needle-core` Before vs. After (`mobile-dev`, opt-level = 2)

| Operation | Baseline (`3c1c4f7d`) | After | Speedup |
|---|---:|---:|---:|
| Setup (10k tracks + 3k listens + 20 playlists) | 3072.41 ms | 627.91 ms | **4.9x** |
| `core::track(id) x 200` | 268.24 ms | 0.84 ms | **319x** |
| `core::top_tracks("Artist 010", 10)` | 23.62 ms | 1.46 ms | **16.2x** |
| `core::artist_albums("Artist 010")` | 23.73 ms | 1.66 ms | **14.3x** |
| `core::find("Artist 010", 10)` | 18.48 ms | 1.41 ms | **13.1x** |
| `core::find("love", 10)` | 26.34 ms | 2.63 ms | **10.0x** |
| `core::artists("")` | 135.27 ms | 16.68 ms | **8.1x** |
| `core::subfolders("/music")` | 26.53 ms | 4.39 ms | **6.0x** |
| `core::tracks_by_ids(500)` | 6.45 ms | 1.22 ms | **5.3x** |
| `core::home(20)` | 53.08 ms | 11.35 ms | **4.7x** |
| `core::search_page("", 0, 1000)` | 6.89 ms | 2.14 ms | **3.2x** |
| `core::search_page_all_chunks_10k` | 60.54 ms | 19.66 ms | **3.1x** |
| `core::albums("")` | 13.49 ms | 5.51 ms | **2.4x** |
| `core::albums_page(0, 50)` | 6.33 ms | 2.96 ms | **2.1x** |
| `core::available_page("", 0, 500_000)` | 45.11 ms | 39.16 ms | **1.2x** |
| **Total test wall time** | **6.72 s** | **1.23 s** | **5.5x** |

### `needle-mobile` Bridge Before vs. After (`mobile-dev`, opt-level = 2)

| Operation | Baseline (`3c1c4f7d`) | After | Speedup |
|---|---:|---:|---:|
| `mobile::album_of(trk-000500)` | 4.20 ms | 0.02 ms | **210x** |
| `mobile::genres() [20 genres]` | 75.20 ms | 0.55 ms | **137x** |
| `mobile::playlist_songs(pl-manual-00)` | 3.68 ms | 0.21 ms | **17.5x** |
| `mobile::decades()` | 35.53 ms | 2.24 ms | **15.9x** |
| `mobile::artists() [350 artists]` | 112.76 ms | 12.88 ms | **8.8x** |
| `mobile::playlists() [20 playlists]` | 99.38 ms | 15.79 ms | **6.3x** |
| `mobile::search_song_ids("") [10k]` | 35.79 ms | 7.08 ms | **5.1x** |
| `mobile::home()` | 38.60 ms | 8.23 ms | **4.7x** |
| `mobile::albums() [900 albums]` | 13.72 ms | 3.99 ms | **3.4x** |
| `mobile::songs() [10,000 tracks]` | 67.60 ms | 49.16 ms | **1.4x** |
| `mobile::playback() x 1000` | 0.09 ms | 0.09 ms | 1.0x |
| **Total test wall time** | **4.95 s** | **1.15 s** | **4.3x** |

### Debug Profile Summary (`needle-core` & `needle-mobile`)

| Suite | Baseline (`3c1c4f7d`) | After | Speedup |
|---|---:|---:|---:|
| `needle-core` debug wall time | 10.12 s | 3.18 s | **3.2x** |
| `needle-core` `artists("")` (debug) | 408.99 ms | 60.22 ms | **6.8x** |
| `needle-core` `track(id) x 200` (debug) | 326.33 ms | 4.22 ms | **77.3x** |
| `needle-mobile` debug wall time | 10.11 s | 2.94 s | **3.4x** |
| `needle-mobile` `artists()` (debug) | 420.43 ms | 58.06 ms | **7.2x** |
| `needle-mobile` `genres()` (debug) | 103.06 ms | 1.24 ms | **83.1x** |
| `needle-mobile` `decades()` (debug) | 49.25 ms | 6.08 ms | **8.1x** |
| `needle-mobile` `playlists()` (debug) | 208.19 ms | 32.16 ms | **6.5x** |

---

## 2. Build-Time Measurements

### Gradle `:app:assembleDebug` (Isolated Timing Trials)

UI-only incremental trials appended a comment line to `apps/android/app/src/main/java/fyi/nnx/needle/ui/Docs.kt` and restored the exact original bytes in a `finally` block.

```powershell
Set-Location apps\android
.\gradlew.bat clean :app:assembleDebug --console=plain
.\gradlew.bat :app:assembleDebug --console=plain
```

| Scenario | Baseline (`3c1c4f7d`) | After (`gradle.properties` + `Sync`) | Delta |
|---|---:|---:|---:|
| Clean `:app:assembleDebug` (cold build cache) | 92.39 s | 62.55 s | **-32.3%** |
| Clean `:app:assembleDebug` (warm build cache) | 92.39 s | 11.02 s | **-88.1%** |
| No-op `:app:assembleDebug` | 2.97 s | 2.12 s | **-28.6%** |
| UI-only incremental `:app:assembleDebug` | 6.80 s | 6.87 s | ~0% (config cache reused) |

### End-to-End `scripts/android-build.sh debug` (`NEEDLE_ABIS=x86_64`)

```powershell
$env:NEEDLE_ABIS = 'x86_64'
bash scripts/android-build.sh debug
```

| Scenario | Wall Time | Notes |
|---|---:|---|
| 1st cold cross-compile (`mobile-dev`, `x86_64`) | **156.46 s** | Full Cargo cross-compile (101 s, no ThinLTO, 1 ABI vs. 4) + `uniffi-bindgen` + Gradle APK |
| No-op rebuild | **3.79 s** | `cargo-ndk` 0.62 s + UniFFI skipped via per-checkout stamp + Gradle config cache |
| UI-only incremental rebuild (`Docs.kt` touch) | **17.30 s** | `cargo-ndk` 0.58 s + UniFFI skipped + Gradle incremental Kotlin compile + APK package |

### UniFFI Binding Identity Verification

Separating host-only `uniffi-bindgen` CLI into `crates/uniffi-bindgen` removes the `cli` feature from `crates/needle-mobile` (faster cross-compilation, smaller dependency graph on mobile/Mac targets) while keeping `--locked` builds working with a minimal +7-line `Cargo.lock` addition.

- **Kotlin output identity** (tested on both Windows `needle_mobile.dll` and Android `x86_64` `libneedle_mobile.so`):
  - Committed `apps/android/app/src/main/java/fyi/nnx/needle/core/needle_mobile.kt`:
    `SHA256 = EA008DD8063620F2C750D5F67106D76AFA76394190DECB68BD8735DDDE3B77F6`
  - Generated via `cargo run -q --locked -p uniffi-bindgen -- generate --library ... --language kotlin --no-format`:
    `SHA256 = EA008DD8063620F2C750D5F67106D76AFA76394190DECB68BD8735DDDE3B77F6` (**byte-for-byte identical**)
- **Swift output generation** (verified against built `libneedle_mobile.so`):
  - Exited `0`, producing `needle_mobile.swift` (854,184 B), `needle_mobileFFI.h` (249,657 B), and `needle_mobileFFI.modulemap` (142 B).

---

## 3. Summary of Optimizations by Area

### Shared Rust Core (`crates/needle-core`) & Mobile/Mac Bridge (`crates/needle-mobile`)
- **SQLite Connection Pool & Prepared Statements** (`database.rs`): Added bounded `ConnectionPool` (up to 8 idle connections) with `PRAGMA temp_store=MEMORY; PRAGMA cache_size=-16000;`, statement cache size 64, one-time scalar function registration per connection, and `prepare_cached` across hot queries.
- **Covering / Partial Expression Indexes** (`database.rs`, `browse.rs`): Added backwards-compatible expression/partial indexes (`tracks_default_order`, `tracks_album_art`, `tracks_artist_art`, `tracks_path_art`, `tracks_genre_plays_art`, `tracks_year_plays_art`, `tracks_has_artists`) without altering table columns.
- **Query & Deserialization Paths** (`database.rs`, `browse.rs`, `artists.rs`, `find.rs`, `model.rs`, `audio.rs`, `needle-mobile/src/lib.rs`):
  - Zero-copy `row_track` (`row.get_ref(0)?.as_str()?`), batched `tracks_by_ids` via `json_each`, single-batch `Session::resolve` on startup.
  - Early-stopping `home()` cursors, SQL-side `GROUP BY` for favorites/most-played/artists, and single-scan `genres_with_artwork` / `decades_with_artwork`.
  - Pre-aggregated `artists_by()` streaming cursor with `fast_artwork` JSON fast-path + memoized `credits()`/`split()`/`album_lower` caches, and 3-branch `UNION` + partial index in `credited()`.
  - Direct `playlist_summary` / `playlist_by_id` / `available_ids` / `album_by_key` in `needle-mobile`, `sort_by_cached_key` in `songs()`/`genre_songs()`, zero-alloc `Track::quality_level()`.

### Build Pipeline (`Cargo.toml`, `crates/uniffi-bindgen`, `apps/android/`, `scripts/`)
- Added `mobile-dev` Cargo profile (`opt-level = 2`, `lto = false`, `incremental = true`) for fast dev/simulator builds while keeping `--release --locked` and all release/Play/TestFlight/distribution architectures completely intact.
- Extracted `crates/uniffi-bindgen` so mobile/Mac cross-compiles skip UniFFI CLI dependencies.
- Enabled Gradle parallel execution, build cache, configuration cache, and VFS watching (`apps/android/gradle.properties`); switched asset copy tasks from `Copy` to `Sync` (`apps/android/app/build.gradle.kts`) to avoid stale outputs.
- Updated `scripts/android-build.sh`, `scripts/build-ios.sh`, `scripts/build-mac-app.sh`, and `scripts/build-windows.ps1` to respect `CARGO_TARGET_DIR`, use per-checkout stamp files (safe with shared `CARGO_TARGET_DIR`), avoid rewriting unchanged `.so`/generated sources (`cmp -s`), stage with `mktemp -d` + `trap` cleanup, and narrow dev-only ABI sets (`arm64-v8a,x86_64` on Android debug with `NEEDLE_ABIS` override + stale ABI dir cleanup; `aarch64-apple-ios-sim` for iOS `sim`).

### Windows / Linux GPUI (`crates/needle`)
- Cached per-revision track list duration and distinct artist count (`TracksSummary`) in `AppView` (`mod.rs`, `library.rs`, `catalogue_ui.rs`, `playlist_saves.rs`, `search_page.rs`), eliminating per-frame O(N) scans + `HashSet` allocations across 10,000+ track views.
- Refactored `thumbs.rs` to O(1) `(path, edge) -> (stamp, Thumb)` lookup (removing O(N) `retain`), added header-dimension caching (`dims`), and replaced per-hit `String` allocations in `FOUND` with `HashMap<String, Vec<FoundEntry>>` (TTL 5 s).

### Android (Glass, Material, M3E, Adaptive, TV) & Wear OS (`apps/android/`)
- Added `distinctUntilChanged` `StateFlow`s (`currentSong`, `otherVersion`, `restSource`) on `NeedleApp` and migrated 16+ high-frequency `playback.collectAsState()` call sites across `Root.kt`, `Glass.kt`, `Player.kt`, `Design.kt`, `Resting.kt`, `Catalogue.kt`, `m3e/NowPlaying.kt`, `m3e/extras/Sheets.kt`, `m3e/pages/{Album,Artist,Playlist}.kt`, and `m3e/search/Search.kt` to stop 5 Hz position-tick recompositions.
- Eliminated idle 5 Hz `Dispatchers.Main` coroutine launches for `VideoShow.follow()` when no video/switch is active, and backed off `pcConnected()` polling when backgrounded & idle.
- Cached local `File.lastModified()` timestamps (`cachedFileStamp`, invalidated on `libraryChanged()` and artist/playlist picture edits) to eliminate main-thread `stat()` syscalls during scrolling; replaced per-pixel JNI `getPixel()` loops in `trimBars()` with row/column `getPixels()`, shared singleton `TrimBarsInstance`, deduplicated in-flight `coverSeed()` work, and memoized vertical gradient brushes.
- Extracted `DetailTopBar` from `DetailFrame` (`Pages.kt`) with draw-phase scroll reads and quantized button alpha steps to prevent full-screen recompositions on every scroll pixel.
- **Wear OS** (`wear/.../MainActivity.kt`): Deferred 1 Hz `tick` state read into `Canvas` draw scope, memoized `n.cover.asImageBitmap()`, and released `Asset` file descriptors in `finally`.

### iOS / iPadOS, Apple Watch & macOS SwiftUI (`apps/ios/`, `apps/macos/`)
- **macOS `SongTable` / `SongsModel`**: Cached `SongRow` array, single-pass `emptyColumnIDs`, and CoreText `columnWidths` per `model.version`/`offset`/`albumView`/`compact`, eliminating 1,800+ `NSString.size(withAttributes:)` measurements and 10k-row scans on every SwiftUI body evaluation.
- **macOS `Artwork.swift`**: Reused a static `CIContext` for backdrop blurs, replaced blocking `Data(contentsOf:)` with async `URLSession.shared.data(from:)`, added non-blocking `knownStamp` for `cached()`/`knownPageColor()`, deduplicated in-flight cover loads, and bounded `pageColors`.
- **macOS `Store.swift`**: Moved `tick()`, `followSleep`, `queueEntries`/`queueSeconds`, and `trackJson` FFI calls off `@MainActor` with a `reading` guard (matching iOS), and early-exited `followLyrics` when `lyrics == nil`.
- **macOS `Pages.swift` & `Radio.swift`**: Replaced `favorites().count` (full track deserialization) with `searchSongsCount(query: "rating >= 4")` and parallelized Home/Radio loads with `async let`.
- **iOS `Pages.swift`, `Store.swift`, `Artwork.swift`**: Eliminated duplicate `home()` + `homeShelves(limit: 20)` query on Home, replaced `favorites().isEmpty` with `searchSongsCount(query: "rating >= 4")`, parallelized Home queries with `async let`, moved `core.sleepTimer()` off `@MainActor` into `tick()`'s background task, added in-flight deduplication to `Covers.load`, and bounded `PageColors.known`.
- **Apple Watch (`NeedleWatchApp.swift`)**: Guarded both 1 s progress and 5 s staleness `TimelineView` timers behind `if now.playing` so watchOS stops periodic wakeups while paused.

---

## 4. Verification Results

- `cargo clippy --workspace --all-targets --locked -- -D warnings`: **PASS** (0 warnings, 0 errors)
- `cargo test --locked -p needle-core`: **696 passed, 0 failed** (13 ignored; `a_video_already_here_plays_again_after_a_restart` timed out once under full-suite parallel load and passed standalone in 11.85 s)
- `cargo test --locked -p needle-mobile`: **93 passed, 0 failed** (`a_platform_output_plays_pauses_seeks_follows_the_rate_and_hands_back` timed out once under parallel load and passed standalone in 22.99 s)
- `cargo test --locked -p needle --bin needle-desktop`: **82 passed, 0 failed**
- `cargo test --locked -p uniffi-bindgen`: **PASS**
- Gradle `:app:testDebugUnitTest :app:compilePreviewKotlin :wear:assembleDebug`: **BUILD SUCCESSFUL**
- `bash -n scripts/android-build.sh scripts/build-ios.sh scripts/build-mac-app.sh`: **PASS**
- End-to-end `NEEDLE_ABIS=x86_64 bash scripts/android-build.sh debug` (1st build, no-op, UI-only incremental): **PASS**

---

## 5. Limitations

- **Apple platforms (macOS, iOS/iPadOS, Apple Watch)**: This workspace is on Windows without a Mac build host, so Xcode builds (`scripts/build-ios.sh`, `scripts/build-mac-app.sh`), Swift compilation, and Instruments/XCTest profiling on Apple hardware could not be executed locally. All Swift edits (`apps/macos/Needle/*.swift`, `apps/ios/Needle/*.swift`, `apps/ios/NeedleWatch/NeedleWatchApp.swift`) were statically verified against exact UniFFI method signatures, Swift concurrency/actor isolation rules, and all call sites; shell script syntax was verified with `bash -n`.
- **GPUI desktop live FPS / frame-time capture**: Desktop GPUI tests (`needle-desktop`, 82 tests) and clippy/compile checks passed, while interactive GPU frame-time measurements require a desktop session with a live library.
- **Pre-existing formatting outside edited lines**: `cargo fmt --all --check` reports pre-existing formatting differences in untouched files; only newly added Rust files were formatted with `rustfmt` to avoid unrelated diff noise.
