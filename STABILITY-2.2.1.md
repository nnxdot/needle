# Needle 2.2.1 playback checks

This is a development preview. The app version and update feeds stay unchanged.

## Active behavior

- On a temporary disconnect, the audio worker preserves playback position and the most recent seek. Recovery respects a service cooldown, changes of account, manual playback commands and the sleep timer. Ranged audio requests prioritize the missing bytes at the listening position.
- During rapid skips, Needle defers speculative work and checks that the song is still needed. Explicit playback and short transitions take priority.
- A supported plugin page can reuse its last successful result after a temporary connection or gateway failure. The in-memory fallback lasts ten minutes, with a limit of 48 pages and a 4 MiB budget measured by serialized size. Sign-in changes and cache clearing invalidate it. Authentication errors and service cooldowns still reach the caller.
- Android, iOS, macOS and Windows video readers share a wait across requests to the same origin within each app. They respect HTTP 429 and valid 503 Retry-After responses, accept seconds or HTTP dates, and cap a wait at 24 hours. A 429 without a usable delay defaults to five minutes. Delayed video can realign to the sound instead of racing through missed frames. Linux uses the shared audio engine and has no video renderer.
- Android reuses the local playback snapshot during each notification refresh and skips unchanged button updates.
- Linked plugins record up to 12 successful version changes. Rechecking an identical pending update keeps its consent token and releases the duplicate download. Changed files require fresh consent if the update needs approval. See [plugin metadata](PLUGIN-REPOSITORIES.md).

## Interfaces available to clients

The core and mobile bindings expose source and cooldown status, a playback report with a fixed set of fields, audio path details, speed-adjusted queue time, exact duplicate detection, named speed and pitch presets, and plugin history. Queue undo is opt-in, holds one replacement for 15 seconds and starts disabled. No new screens or actions are connected to these interfaces.

## Reproducing the longer checks

The queue check uses a simulated output and takes 500 passes through 24 skips, 24 seeks and 28 Previous presses. It checks the song order and release of old queue snapshots. The library check uses temporary databases with 50,000 and 100,000 tracks, 3,000 listens and 20 playlists each.

```sh
cargo test --locked -p needle-core --lib sustained_queue_and_seek_stress -- --ignored --test-threads=1
cargo test --locked -p needle-core --test perf_bench stress_50k_and_100k -- --ignored --nocapture
```

On macOS, `bash scripts/test-video-retry.sh` runs the retry and clock-correction checks against both Apple implementations with synthetic responses. Android's `PlaybackPollingTest` exercises 57,600 simulated ticks. Its read count measures work per tick, without estimating device battery life.

Before release, check sustained playback with real providers, Bluetooth handoff and power use on physical devices. The local tests cannot predict a provider's verification challenges or rate-limit frequency.
