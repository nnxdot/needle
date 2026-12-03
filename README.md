# Needle

A fast, private music player for the songs you own, and the ones you stream. Needle has one calm
look on **Windows, macOS, Linux, Android, iPhone, and iPad**. Each system has its own native app,
and all of them share one core written in Rust.

**Version 2.1.1** · Free, with no account · [Download](https://needle.nnx.fyi/#download) ·
[Help](https://needle.nnx.fyi/help) · [Privacy](https://needle.nnx.fyi/privacy) ·
[Changes](https://github.com/nnxdot/needle/releases)

## What's new in 2.1.1

- **Post-quantum connections.** Every HTTPS connection that Needle makes itself offers a hybrid
  key exchange (X25519 with ML-KEM-768) first. A server without it still connects with normal
  encryption. On Windows and Linux, Settings › Online services › Connections shows which kind
  each server uses.
- **Signed updates.** The list of download checksums is signed with SLH-DSA (FIPS 205), a
  post-quantum signature. Needle checks the signature before it installs an update.
- **Encrypted phone remote.** The phone remote page now encrypts what it sends. Its key stays in
  the part of the address that never goes over the network.
- **Plugin sign-in on Linux.** A plugin that needs a web sign-in now works on Linux too. It needs
  WebKitGTK 4.1, which most desktops already have.

2.1 also brought Apple Music, plugins that bring a music service, and music videos. See the
[release notes](https://github.com/nnxdot/needle/releases) for each version.

## Get Needle

| System | Needs | How to install |
| --- | --- | --- |
| Windows | Windows 10 or 11, 64-bit | Run the installer, or unzip the portable folder and open `Needle.exe`. |
| macOS | Apple silicon (M1 or newer), macOS 15 or newer | Open the disk image and drag Needle to Applications. See [first start](https://needle.nnx.fyi/help#install). |
| Linux | Ubuntu 24.04, Mint 22, Debian 13, Fedora 40, or newer; 64-bit | Install the `.deb` or the `.rpm` with your software center. |
| Android | Android 8.0 or newer: phones, tablets, foldables, TV, and Wear OS | Most devices need the ARM64 file. TV sticks and boxes often need ARMv7. Intel and AMD devices need x86_64. |
| iPhone and iPad | iOS and iPadOS 26 or newer | Add the source to [SideStore or AltStore](https://needle.nnx.fyi/#download). A free Apple ID works. |

The computer apps update themselves. All files are on the
[download page](https://needle.nnx.fyi/#download) and in the
[GitHub releases](https://github.com/nnxdot/needle/releases).

Open Needle and add a music folder. Your files stay where they are. Local music needs no
account.

## What Needle does

- **One library for all your music.** Your own files, Navidrome and other Subsonic servers,
  Apple Music (not on Linux), and music services from plugins sit in the same pages. A small mark
  shows where each song comes from. Mix them in one queue and one playlist.
- **Plugins.** Add a plugin from a link, and it keeps itself up to date. A plugin can search a
  service, open its albums and artists, and sign in with your own account.
- **Music videos.** A song with a video gets a Song | Video switch. The sound blends over and
  your place stays.
- **Lyrics.** Timed lyrics from your files or LRCLIB, word by word, with a translation under each
  line. You can also write and time lyrics yourself, and share a line as a picture.
- **Find more in your library.** Home shelves, the record crate, the genre map, On this day,
  smart playlists, your library in numbers, and your year in music.
- **Sound.** Gapless playback, crossfade, smart mixes on the beat, ReplayGain, a graphic and a
  parametric equalizer, stems, and exclusive output for your DAC. On Android, Needle's own USB
  driver plays bit-perfect to a USB DAC.
- **Formats.** FLAC, ALAC, WAV, AIFF, MP3, AAC, Ogg Vorbis, Opus, WavPack, Monkey's Audio, DSD,
  CUE sheets, and Dolby Atmos music (as stereo).
- **Speakers.** Chromecast, AirPlay, and DLNA, one at a time or several in step.
- **Make it yours.** Themes, fonts, six player looks, and the player's buttons. Discord status,
  media keys, widgets, and a phone remote.
- **AI apps.** On Windows, Linux, and Mac, you can let an AI app on your computer play music and
  make playlists. It uses MCP, and only apps on your computer can reach it. It is off by default.

The [help pages](https://needle.nnx.fyi/help) explain each part, also the search rules, the
command line, backups, and moving a library.

## Privacy and security

- Needle works without an account. Your library stays on your device.
- Online lookups stay off until you turn them on. Then Needle sends only the artist, album, and
  title.
- Needle changes a file only when you ask, and keeps a backup first.
- Apple Music and plugins talk to their own services only after you sign in or turn them on.
- Once a day, Needle asks whether a new version is out. You can turn that off.
- Connections use post-quantum encryption where the server has it. Updates are checked against a
  post-quantum signature.

Some parts are not in Needle's control and cannot be post-quantum yet: app signing by Apple,
Google, and Microsoft, Apple Music, the system's own web views, and speakers such as AirPlay and
Chromecast. Read the [privacy policy](https://needle.nnx.fyi/privacy) for details.

### Check a download

Each release has `SHA256SUMS.txt` and its signature, `SHA256SUMS.txt.sig`. To check them, build
the signing tool from this repository and run:

```bash
cargo run --release -p needle-sign -- verify path/to/SHA256SUMS.txt
```

Then compare the SHA-256 of your file with its line in `SHA256SUMS.txt`. See
[UPDATE-SIGNING.md](UPDATE-SIGNING.md) for how the signing works.

## How the code is laid out

| Folder | What it is |
| --- | --- |
| `crates/needle-core` | The shared core: library, playback, search, lyrics, servers, plugins, and network. |
| `crates/needle` | The Windows and Linux app (Rust, GPUI) and `needle-cli`. |
| `crates/needle-mobile` | The bridge from the core to the Android, iPhone, and Mac apps (UniFFI). |
| `crates/needle-am-web` | Apple Music on Windows, and the web sign-in window for plugins. |
| `crates/needle-web-sign-in` | The Linux helper for web sign-in (WebKitGTK). |
| `crates/needle-sign` | The tool that signs and checks `SHA256SUMS.txt`. |
| `apps/macos` | The Mac app (SwiftUI). |
| `apps/ios` | The iPhone and iPad app (SwiftUI), with widgets and the Watch app. |
| `apps/android` | The Android app (Jetpack Compose), with TV and Wear OS. |
| `website/site` | The website (Astro). |

## Build from source

You need Rust. `rust-toolchain.toml` picks the version. Ready-made packages do not need Rust.

**Windows and Linux app**

```bash
cargo run -p needle --bin needle-desktop
cargo test -p needle-core
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

On Windows, install the Visual Studio C++ build tools and the Windows SDK. To make the Windows
packages, run `powershell -File scripts/build-windows.ps1`. To make the Linux `.deb` and `.rpm`,
install Docker and run `bash scripts/build-linux.sh`. The packages go to `dist/linux/`.

**Mac app** (on an Apple silicon Mac with Xcode)

```bash
bash scripts/build-mac-app.sh release
bash scripts/package-mac.sh
```

**iPhone and iPad app** (on a Mac with Xcode)

```bash
bash scripts/build-ios.sh sim   # for the simulator
bash scripts/build-ios.sh ipa   # for SideStore and AltStore
```

**Android app**

```bash
bash scripts/android-build.sh release
```

This needs the Android SDK and NDK. Sign the APK with `scripts/sign-android-release.ps1`. See
[MOBILE.md](MOBILE.md) for the Discord library and other notes.

Each script explains what it needs in its first lines.

## Contribute

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. The
first time you send a pull request, you sign the [CLA](CLA.md).

## More documents

- [Help](https://needle.nnx.fyi/help), [plugin guide](https://needle.nnx.fyi/plugins), and
  [theme guide](https://needle.nnx.fyi/themes)
- [Needle on phones](MOBILE.md) and [Google Play notes](PLAY.md)
- [Update signing](UPDATE-SIGNING.md)
- [Implementation notes](IMPLEMENTATION.md) and [validation records](VALIDATION.md)
- [Original proposal](PROPOSAL.md) (old design goals, not a list of features)

## License

Needle is source-available under the PolyForm Noncommercial License 1.0.0, with extra
permissions:

- Anyone may use the official releases for any purpose, also at work.
- Anyone may use Needle to listen to and play music anywhere, also in a shop or on a stream.
- You may read, change, and fork the code, and share your fork for free, for noncommercial
  purposes. Donations are fine.
- You may not sell Needle or a fork, or make money from it in another way.
- A fork needs its own name and icon.

See [LICENSE.md](LICENSE.md) for the full terms. Third-party parts keep their own licenses. See
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and [third-party/](third-party/).
