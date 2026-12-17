# Needle performance review

The review compared branch **perf-neon-1217** with **3c1c4f7d**. All runtime figures below use a synthetic 10,000-song library on Windows, with 900 albums, 350 artists, 3,000 listens and 20 playlists. These numbers measure library and bridge calls. They do not measure rendering speed, startup time, audio quality or energy use on a device.

## Runtime measurements

The table shows the median of three timed runs per version, alternating original and candidate with separate build directories. Each run warms each operation, then averages three or five calls. Both versions used the same fixture, Rust toolchain and mobile-dev profile. The host was also running tests, so small differences and ratios from submillisecond timings are less reliable.

| Operation | Original (ms) | Reviewed (ms) | Speedup |
|---|---:|---:|---:|
| `core::albums("")` | 17.09 | 4.12 | 4.1× |
| `core::albums_page(0, 50)` | 7.64 | 3.69 | 2.1× |
| `core::artist_albums("Artist 010")` | 24.00 | 12.41 | 1.9× |
| `core::artists("")` | 155.72 | 19.60 | 7.9× |
| `core::available_page("", 0, 500_000)` | 40.56 | 30.38 | 1.3× |
| `core::find("Artist 010", 10)` | 19.06 | 1.50 | 12.7× |
| `core::find("love", 10)` | 29.07 | 3.24 | 9.0× |
| `core::home(20)` | 61.00 | 33.00 | 1.8× |
| `core::search_page("", 0, 1000)` | 7.09 | 1.88 | 3.8× |
| `core::search_page_all_chunks_10k` | 49.32 | 29.62 | 1.7× |
| `core::subfolders("/music")` | 22.38 | 1.44 | 15.5× |
| `core::top_tracks("Artist 010", 10)` | 21.60 | 11.45 | 1.9× |
| `core::track(id) x 200` | 355.66 | 0.85 | 418.4× |
| `core::tracks_by_ids(500)` | 5.83 | 1.24 | 4.7× |
| `mobile::album_of(trk-000500)` | 4.91 | 0.02 | 245.5× |
| `mobile::albums() [900 albums]` | 16.27 | 5.40 | 3.0× |
| `mobile::artists() [350 artists]` | 164.63 | 19.53 | 8.4× |
| `mobile::decades()` | 38.45 | 2.85 | 13.5× |
| `mobile::genres() [20 genres]` | 84.08 | 0.81 | 103.8× |
| `mobile::home()` | 51.53 | 26.03 | 2.0× |
| `mobile::playback() x 1000` | 0.17 | 0.10 | 1.7× |
| `mobile::playlist_songs(pl-manual-00)` | 4.67 | 0.37 | 12.6× |
| `mobile::playlists() [20 playlists]` | 108.04 | 15.13 | 7.1× |
| `mobile::search_song_ids("") [10k]` | 51.11 | 12.82 | 4.0× |
| `mobile::songs() [10,000 tracks]` | 91.08 | 48.38 | 1.9× |

### Reproduction

For the reference checkout, copy just the two perf_bench.rs fixtures and the mobile-dev profile into a clean archive of 3c1c4f7d. Alternatively supply the profile settings through Cargo's --config option. Use a separate target directory for each checkout. A shared directory reused a newer compiled library during an initial reference trial, which was discarded. Repeat the following tests three times, alternating checkouts. Exclude compile time.

    cargo test --locked --profile mobile-dev -p needle-core --test perf_bench core_large_library_benchmark -- --ignored --nocapture
    cargo test --locked --profile mobile-dev -p needle-mobile --test perf_bench mobile_bridge_large_library_benchmark -- --ignored --nocapture

Set NEEDLE_QA_VIEW to a different temporary output file in each checkout, then compare the files after running the following test.

    cargo test --locked --profile mobile-dev -p needle-mobile --test perf_bench compare_views -- --ignored

Both exports contained 21,437 lines and matched byte for byte. They cover song IDs and artwork, artist names, counts and artwork, album details, three Home shelves, playlists and mosaics, genres, decades and the ordered results of three searches. The SHA-256 digest was 50721D4130CF257D210FF39D18DEAEA9695D06E0CB0F2EB1F8C5877DBCA69EE4.

## Build measurements

Gemini recorded the Gradle trials below during implementation. The reviewed branch also completed three consecutive no-change Android builds in 4.90, 4.29 and 4.48 seconds. These included the Rust check, binding check, Gradle and APK packaging, using NEEDLE_ABIS=x86_64 with the M3E debug configuration. That timing is for one emulator architecture and a warm cache. It does not measure release builds.

On the Mac mini a repeat macOS debug build took 45 seconds and a repeat iOS simulator build took 15 seconds. No same-machine baseline was available for these Apple builds.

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
| UI-only incremental `:app:assembleDebug` | 6.80 s | 6.87 s | +1.0% |

### End-to-End `scripts/android-build.sh debug` (`NEEDLE_ABIS=x86_64`)

```powershell
$env:NEEDLE_ABIS = 'x86_64'
bash scripts/android-build.sh debug
```

| Scenario | Wall Time | Notes |
|---|---:|---|
| 1st cold cross-compile (`mobile-dev`, `x86_64`) | **156.46 s** | Full Cargo cross-compile (101 s, no ThinLTO, one ABI) + `uniffi-bindgen` + Gradle APK |
| No-op rebuild | **3.79 s** | `cargo-ndk` 0.62 s + UniFFI skipped via per-checkout stamp + Gradle config cache |
| UI-only incremental rebuild (`Docs.kt` touch) | **17.30 s** | `cargo-ndk` 0.58 s + UniFFI skipped + Gradle incremental Kotlin compile + APK package |

## What changed

- The shared library reuses SQLite connections and prepared statements, batches queue and playlist lookups, and reads summaries and artwork without decoding every song. At most four idle connections are retained, each with a 4 MB page cache target.
- Windows and Linux cache track counts, durations and thumbnail dimensions. Android avoids repeating whole-page work on playback ticks, coalesces cover loads and batches pixel reads. Wear OS updates progress in the drawing pass.
- Apple clients share artwork requests and avoid duplicate Home queries. macOS caches song table measurements and moves player reads off the main thread. The watch pauses progress updates while music is stopped.
- Cargo builds the UniFFI generator separately. Development builds use an incremental profile and can target just the needed architecture. Build scripts check generator inputs and generated files. Gradle caches configuration and outputs. Release profiles retain their original optimization settings.

## Review and verification

- Restored the first available artist cover, the top-30 decade cover rule, Unicode grouping, bounded search and playlist semantics, lyric totals and partial queue recovery when a track row cannot be read. Restored Android's original continuous header fade and preloading of a song's video counterpart.
- Rust core ran 712 tests. The first parallel run had 696 passes, 13 ignored and three failures. Two tests raced on the process-wide sync status and the video test observed a request before the answer arrived. The checks now serialize the sync tests and wait for the actual picture link. All three failing tests passed on the serial rerun, including a playback count timeout. The separate non-audio suite passed 535 tests, with 11 ignored.
- The mobile suite initially timed out at the simulated USB adapter. Some earlier tests left player workers running after testing plugin and video settings. They now shut down each test player explicitly. Both one-thread and four-thread reruns passed all 93 mobile tests, with the original timeouts and audio assertions. Workspace Clippy passed with warnings denied.
- Android passed 75 unit tests. The APK installed on an Android 36 emulator. With 32 demo songs, a muted playback session continued through a Glass to Material switch. On resize the tablet library showed all 32 songs. Lyrics and Up next kept the same floating player coordinates. Wear OS built.
- Windows desktop passed 82 tests. The macOS debug app, iOS simulator app, widgets and companion watch target built on Apple silicon with Xcode 27.2. The original Kotlin binding matched generated output in the implementation check. The Swift binding compiled in both Apple builds.

No production build, distribution, push or merge was performed. Live streaming accounts, physical audio outputs, real watches, physical foldables, Linux rendering, Apple interaction and full visual parity still need hands-on checks. No end-to-end Windows or Linux build speedup was established. The UI-only Gradle trial showed no measurable improvement.
