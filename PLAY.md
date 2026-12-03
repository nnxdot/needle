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
| 12 and newer (API 31+, tested on 16) | Offered, each write behind Android's own question (`MediaStore.createWriteRequest`): one question for the whole batch, for the files the core's `songFiles` gives (a song with no file is left out of it). "Deny", or the question closed: nothing is written, and a dialog says "Nothing was changed". |

How a write goes on Android (both builds, core `replace_verified`): the new tags go into a copy
`needle-tmp-<uuid>.<the song's own extension>` beside the song, its sound is checked, then it is
renamed over the song. Android allows an app without "All files access" to make only audio
files in a music folder, so the copy wears the song's extension.

Tested on the Android 16 emulator (no Android 12 to 15 image on the PC), Play release build:

- After "Allow", the tag is in the file (read back from the file), the song is still one song in
  Needle, and no `needle-tmp-*` file is left. A batch of 3 songs: one question, all 3 written.
- During a write, no other app sees a second entry: the folder (read by the shell every 0.05 s
  over a whole write) and Android's media list (every second) showed only the song.
- After the rename, Android keeps the song in its media list but marks it "pending", owned by
  Needle: hidden from every other app (other players, Files) until it is scanned again. Needle
  asks Android to scan the written files after each write (`MediaScannerConnection.scanFile`), so
  the song shows again at once. The website build does the same (tested: on 16 the song was
  hidden after a save before; on 11 it stayed listed with its old tags). After Tidy and its
  Undo the moved files are new files to Android, pending in the same way: the music folders
  are scanned after them.
- A copy Needle left (the app stopped in the middle of a write) is pending and owned by Needle:
  hidden from other apps, never a song in Needle, and removed by Needle's next scan once it is
  older than 10 minutes (seen: removed at the next start). Android itself removes a pending
  file after some days.
- A copy made by another app (made by hand with the shell) is listed by Android as a song for
  other players; Needle never lists it, and may not remove it (the file stays; Needle writes
  beside it without trouble).
- A write took from under 3 s to about 40 s for a 10-minute FLAC on the emulator (the sound check
  reads the whole song twice).

Never offered in the Play build (they need "All files access"):

- Tidy (moving files into artist and album folders, with their `.lrc` files and folder pictures,
  making and removing folders) and its Undo.
- On Android 10 and 11: writing tags.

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
pictures from online lookups, the covers of servers and sources, and the moving covers of a
music server. `.lrc` files beside the songs are read (tested on 16). Android 8 to 12 read
pictures with `READ_EXTERNAL_STORAGE` as before.

So in the Play build on Android 13 and newer (`folderPicturesHidden`), nothing promises them:
no "Covers beside your songs" card in Settings › Library, Settings › Appearance › Player ›
Moving covers reads "From your music server, where it has them", and Help leaves out "Can
album covers move?". On Android 8 to 12 they stay as in the website's build.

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
