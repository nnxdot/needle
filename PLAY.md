# Needle on Google Play (Android)

The Play build is the same app as the website's, made with one Gradle property. Without the
property, the website's build is exactly as before: the same tasks, APK names, permissions, and
version code.

## Building it

```
scripts/android-build.sh play          # the core for all three ABIs, then the bundle
# or, with the core already built:
cd apps/android && ./gradlew :app:bundleRelease -PneedleStore=play [-PneedlePlayBuild=N]
```

- Output: `apps/android/app/build/outputs/bundle/release/app-release.aab`, unsigned (Play signs
  it with the upload key and its own app signing key). One bundle holds arm64-v8a,
  armeabi-v7a, and x86_64.
- Version code: `<website code> * 1000 + N`, N from `-PneedlePlayBuild` (1 by default,
  1 to 999). Version 2.1.0: the website has 15, Play 15001. The version name is the same.
- Identity: `fyi.nnx.needle`, "Needle", release (not debuggable, `TEST_LOG` false).
  `-PneedleIdSuffix=.dev` makes it `fyi.nnx.needle.dev`, "Needle test", for a look of one's own
  (`bundletool build-apks` with the debug key, never the release key).
- `-PneedleStore=play` also works with `assembleDebug` and `assemblePreview` (an emulator test).

## What differs (`BuildConfig.PLAY`, `src/play/AndroidManifest.xml`)

- No self-update: no `REQUEST_INSTALL_PACKAGES`, no update check (no request to
  `latest-android.json` or the site), no Updates part in Settings › About, no daily check.
  What's new stays.
- No `MANAGE_EXTERNAL_STORAGE` ("All files access").
- No `READ_MEDIA_IMAGES` / `READ_MEDIA_VIDEO`.

## Without "All files access"

| Android | Writing tags (Edit tags, Albums in Fix my library, Find by its sound, Put back) |
|---|---|
| 8, 9 (API 26 to 28) | As the website's build: `WRITE_EXTERNAL_STORAGE`, by path. |
| 10 (API 29) | Not offered: scoped storage, and Android 10 has no question for other apps' files. |
| 11 (API 30) | Not offered now. Tested: after "Allow" in `MediaStore.createWriteRequest`, a write by the file's path is still refused (EACCES), and so is a rename over it; a reopen of Android's file handle by `/proc/self/fd/N` too. Only a write into the handle itself can work (not tested). |
| 12 and newer (tested on 16) | Not offered now. Tested: after "Allow", the song can be read and written by its path, and a new `.mp3` beside it can be made and renamed over it. A `.tmp` file beside it is refused (EPERM): Android allows only audio files in a music folder. |

The core writes tags through `<folder>/.needle-<uuid>.tmp`, then renames it over the song
(`replace_verified` in `crates/needle-core/src/scan.rs`). So on Android 12 and newer, Play tag
writing needs two core changes: the temporary copy named with the song's own extension
(`.needle-<uuid>.mp3`), and a call that gives the app each song's path (for the question's list
of files). Android 11 would also need the core to write into a file handle the app opens.

Never offered in the Play build (they need "All files access"):

- Tidy (moving files into artist and album folders, with their `.lrc` files and folder pictures,
  making and removing folders) and its Undo.

Kept: Duplicates (the copies' files go to the trash with Android's own question,
`MediaStore.createTrashRequest`), Covers (found online, kept in Needle's own folder), lyrics
(Needle's own store, never beside a song).

## Without pictures and videos (Android 13 and newer)

Android 13 and newer hide image and video files from an app with only `READ_MEDIA_AUDIO`:

- covers kept beside the songs (`cover.jpg`, `folder.jpg`, `front.*`, `albumart.*`, `album.*`,
  any single picture in an album folder): not seen; such an album has no cover (tested on 16:
  "albums without a cover", where the website's build shows the cover);
- moving covers beside the songs (`cover.mp4` and the like): not seen;
- artists' pictures kept in the music folders: not seen.

Still there: covers inside the song files, covers found online (Cover Art Archive), artists'
pictures from online lookups, and the covers of servers and sources. Android 8 to 12 read
pictures with `READ_EXTERNAL_STORAGE` as before.

A route for folder covers on Android 13 and newer: the folder picker's tree grant (taken as a
persistable grant), the pictures in it read in Kotlin, and handed to the core's cover cache. The
core has no call for a folder's picture yet, and a folder added before needs choosing again.

## 16 KB pages

Every 64-bit library has its LOAD segments aligned to 16 KB: the core
(`libneedle_mobile.so`), `libneedle_ffmpeg.so`, Discord's library, and the libraries of the
other dependencies (checked in the bundle). 32-bit libraries need no 16 KB alignment.
`useLegacyPackaging = true` stays right in a bundle: the libraries are unpacked on install, so
`libneedle_ffmpeg.so` can be run as a program, and an unpacked library needs only its ELF
alignment (no zip alignment).
