package fyi.nnx.needle.m3e.settings

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Backup
import androidx.compose.material.icons.rounded.Build
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.DataSaverOn
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Face
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.PlaybackSettings
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.downloadsPath
import fyi.nnx.needle.ui.filesChangeable
import fyi.nnx.needle.ui.hasCoverAccess
import fyi.nnx.needle.ui.hasMusicAccess
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.treePath
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/** Settings › Library: the music folders, reading them, what makes an album, the tools, and online lookups. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun LibrarySettings(padding: PaddingValues) {
    val nav = LocalNav.current
    val context = LocalContext.current
    val folders by rememberLoaded { folders() }
    val scan by NeedleApp.instance.scan.collectAsState()
    val count by rememberLoaded(scan.running) { songCount() }
    val more by NeedleApp.instance.more.collectAsState()
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    var removing by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { playback = withContext(Dispatchers.IO) { runCatching { core.playbackSettings() }.getOrNull() } }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        val path = uri?.let(::treePath) ?: return@rememberLauncherForActivityResult
        saveInBackground(then = { NeedleApp.instance.libraryChanged() }) { core.addFolder(path) }
    }
    val backup = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching {
                val file = File(context.cacheDir, "needle-backup.db")
                core.backupLibrary(file.absolutePath)
                context.contentResolver.openOutputStream(uri)!!.use { out -> file.inputStream().use { it.copyTo(out) } }
                file.delete()
            }.onSuccess { showMessage("Saved a backup of your library") }.onFailure { showMessage(it.message ?: "Could not save the backup") }
        }
    }
    val music = File(Environment.getExternalStorageDirectory(), Environment.DIRECTORY_MUSIC).path
    SettingsList(padding) {
        item { MusicAccessNotice() }
        item { CoverAccessNotice() }
        item {
            SettingsGroup("Music folders") {
                folders.orEmpty().forEach { folder ->
                    val name = folder.substringAfterLast('/').ifBlank { folder }
                    infoRow(Icons.Rounded.Folder, name, folder, trailing = {
                        IconButton(onClick = { removing = folder }) { Icon(Icons.Rounded.Delete, "Stop reading $name") }
                    })
                }
                val downloadsIn = folders?.contains(downloadsPath) != false
                linkRow(Icons.Rounded.CreateNewFolder, "Add a folder", if (downloadsIn) "On the phone or an SD card" else "On the phone or an SD card; Downloads has its own row") {
                    tryOpen("file picker") { pick.launch(null) }
                }
                if (folders?.contains(music) == false) linkRow(Icons.Rounded.LibraryMusic, "Use the Music folder", "The usual place for music files") {
                    saveInBackground(then = { NeedleApp.instance.libraryChanged() }) { core.addFolder(music) }
                }
                // Android's picker cannot choose the Downloads folder itself (since Android 11).
                if (!downloadsIn) linkRow(Icons.Rounded.Download, "Use the Downloads folder", "Music you downloaded") {
                    saveInBackground(then = { NeedleApp.instance.libraryChanged() }) { core.addFolder(downloadsPath) }
                }
            }
            GroupNote("Needle reads them again each time it starts.")
        }
        item {
            SettingsGroup("Reading") {
                row { shapes ->
                    androidx.compose.material3.SegmentedListItem(
                        shapes = shapes,
                        leadingContent = { fyi.nnx.needle.m3e.kit.SettingsIcon(Icons.Rounded.Sync) },
                        trailingContent = {
                            if (!scan.running && folders?.isNotEmpty() == true) TextButton(onClick = { core.rescan() }) { Text("Read again") }
                        },
                        supportingContent = {
                            androidx.compose.foundation.layout.Column {
                                val line = if (scan.running) "${scan.scanned} files, ${scan.imported} new" else scan.error
                                if (line != null) Text(line)
                                if (scan.running) LinearWavyProgressIndicator(Modifier.fillMaxWidth().padding(top = 6.dp))
                            }
                        },
                        colors = rowColors(),
                    ) { Text(if (scan.running) "Reading your music" else "${count(count?.toInt() ?: 0, "song")} in your library") }
                }
                switchRow(Icons.Rounded.DeleteSweep, "Forget songs that are gone", "Reading forgets songs whose file is gone or broken", more.forgetMissing) { on ->
                    NeedleApp.instance.updateMore { it.copy(forgetMissing = on) }
                }
            }
        }
        item {
            // Which songs make one album (the core's grouping): the files never change.
            SettingsGroup("Albums") {
                choiceRow(
                    Icons.Rounded.Album, "What makes an album",
                    if (more.albumGrouping == "folder") "Songs in one folder with one album name, when they have no album artist." else "Songs with the same album artist and album name.",
                    listOf("Tags", "Folder"), if (more.albumGrouping == "folder") 1 else 0,
                ) { i -> NeedleApp.instance.updateMore { it.copy(albumGrouping = if (i == 1) "folder" else "tags") } }
                switchRow(Icons.Rounded.Groups, "Compilations as one album", "Compilation songs with no album artist are one album by Various Artists", more.compilationsVarious) { on ->
                    NeedleApp.instance.updateMore { it.copy(compilationsVarious = on) }
                }
            }
            GroupNote("Your files never change.")
        }
        item {
            SettingsGroup("Tools") {
                linkRow(Icons.Rounded.Build, "Fix my library", if (!fyi.nnx.needle.BuildConfig.PLAY) "Duplicates, covers, tags, tidy files" else if (filesChangeable) "Duplicates, covers, tags" else "Duplicates and covers") { nav.open(Route.FixLibrary) }
                linkRow(Icons.Rounded.Download, "Import", "Plays, stars, and playlists from elsewhere") { nav.open(Route.Import) }
                linkRow(Icons.Rounded.Backup, "Back up the library", "Plays, stars, playlists, settings, in one file") {
                    tryOpen("file picker") { backup.launch("needle-library-${java.time.LocalDate.now()}.db") }
                }
            }
        }
        playback?.let { p ->
            item {
                var own by remember { mutableStateOf<Boolean?>(null) }
                LaunchedEffect(Unit) { own = withContext(Dispatchers.IO) { runCatching { core.hasOwnFanartKey() }.getOrDefault(false) } }
                var progress by remember { mutableStateOf<fyi.nnx.needle.core.PictureSweepProgress?>(null) }
                LaunchedEffect(p.onlineMedia, more.artistPictures) {
                    while (p.onlineMedia) {
                        progress = withContext(Dispatchers.IO) { runCatching { core.pictureSweepProgress() }.getOrNull() }
                        delay(2000)
                    }
                }
                SettingsGroup("Online") {
                    switchRow(Icons.Rounded.Language, "Look up lyrics and artists", "LRCLIB for lyrics, fanart.tv for artists", p.onlineMedia) {
                        val next = p.copy(onlineMedia = it)
                        playback = next
                        saveInBackground { core.setPlaybackSettings(next); NeedleApp.instance.artistPicturesAllowed() }
                    }
                    expandRow(Icons.Rounded.Info, "What is sent", "Only what a lookup needs") {
                        Text("When a song has no lyrics of its own, Needle asks LRCLIB for them with the song's title, artist, album, and length. For an artist's page, Needle asks MusicBrainz for the artist's ID by name, and sends fanart.tv only that ID. Nothing else is sent.")
                    }
                    if (p.onlineMedia) {
                        artistPictureRows(more, progress)
                        fanartKeyRow(own) { own = it }
                    }
                }
            }
        }
    }
    removing?.let { folder ->
        Confirm("Stop reading this folder?", "Its songs leave your library. The files stay on your phone.", "Stop reading", onDismiss = { removing = null }) {
            saveInBackground { core.removeFolder(folder); NeedleApp.instance.libraryChanged() }
        }
    }
}

/** Artist pictures and its dependent row (only with lookups on): how far the slow search is, Check all now, and Wi-Fi only. */
private fun fyi.nnx.needle.m3e.kit.SettingsGroupScope.artistPictureRows(more: fyi.nnx.needle.core.LibraryChoices, progress: fyi.nnx.needle.core.PictureSweepProgress?) {
    row { shapes ->
        val p = progress
        val line = when {
            !more.artistPictures || p == null || p.total == 0u -> "Finds every artist's picture, slowly, on Wi-Fi"
            p.done >= p.total -> "All ${p.total} artists looked for"
            !p.allowed && more.fewerLookupsOnMetered -> "${p.done} of ${p.total} artists · waiting for Wi-Fi"
            !p.allowed -> "${p.done} of ${p.total} artists · waiting"
            else -> "${p.done} of ${p.total} artists"
        }
        val haptic = fyi.nnx.needle.m3e.kit.rememberHaptic()
        androidx.compose.material3.SegmentedListItem(
            onClick = {
                val on = !more.artistPictures
                fyi.nnx.needle.m3e.kit.Haptics.toggle(haptic, on)
                NeedleApp.instance.updateMore { it.copy(artistPictures = on) }
                NeedleApp.instance.artistPicturesAllowed()
            },
            shapes = shapes,
            leadingContent = { fyi.nnx.needle.m3e.kit.SettingsIcon(Icons.Rounded.Face) },
            trailingContent = { fyi.nnx.needle.m3e.kit.CheckSwitch(more.artistPictures, null) },
            supportingContent = {
                androidx.compose.foundation.layout.Column {
                    Text(line)
                    if (more.artistPictures && (p == null || p.done < p.total)) {
                        TextButton(onClick = {
                            saveInBackground { core.checkAllArtistPictures() }
                            showMessage("Looking for every artist's pictures")
                        }) { Text("Check all now") }
                    }
                }
            },
            colors = rowColors(),
        ) { Text("Artist pictures") }
    }
    if (more.artistPictures) {
        dependentSwitchRow("Fewer lookups on mobile data", "The search for pictures waits for Wi-Fi", more.fewerLookupsOnMetered) { on ->
            NeedleApp.instance.updateMore { it.copy(fewerLookupsOnMetered = on) }
            NeedleApp.instance.artistPicturesAllowed()
        }
    }
}

/** fanart.tv's key: Needle has its own; a key of the person's own is used instead when saved. */
private fun fyi.nnx.needle.m3e.kit.SettingsGroupScope.fanartKeyRow(own: Boolean?, setOwn: (Boolean) -> Unit) {
    expandRow(Icons.Rounded.Key, "Your own fanart.tv key", "Not needed: Needle has its own", if (own == true) "Yours" else "Needle's") {
        var key by remember { mutableStateOf("") }
        if (own == true) {
            Text("Saved. Needle uses it for artists' pictures and logos.")
            TextButton(onClick = { setOwn(false); saveInBackground { core.setFanartKey("") } }) { Text("Remove your key") }
        } else if (own == false) {
            Text("A key of yours comes from fanart.tv, under your account.")
            TextField(key, { key = it }, label = { Text("fanart.tv key") }, singleLine = true, visualTransformation = PasswordVisualTransformation(), modifier = Modifier.fillMaxWidth())
            Button(enabled = key.isNotBlank(), onClick = {
                val saved = key.trim()
                key = ""
                setOwn(true)
                saveInBackground { core.setFanartKey(saved) }
            }) { Text("Save") }
        }
    }
}

/** "Needle may not read your music", with Allow: until Android allows it. Checked again on each return. */
@Composable
private fun MusicAccessNotice() {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var allowed by remember { mutableStateOf(hasMusicAccess(context)) }
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            val now = hasMusicAccess(context)
            if (now && !allowed) runCatching { core.rescan() }
            allowed = now
        }
    }
    var askedAt by remember { mutableLongStateOf(0L) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        allowed = granted
        if (granted) runCatching { core.rescan() }
        // An answer at once: Android no longer asks (asked too often), so its page opens.
        else if (android.os.SystemClock.uptimeMillis() - askedAt < 500) openAppSettings(context)
    }
    if (allowed) return
    NoticeCard("Needle may not read your music", "Android has not let Needle read the music files on this phone.", error = true) {
        Button(onClick = {
            askedAt = android.os.SystemClock.uptimeMillis()
            ask.launch(if (Build.VERSION.SDK_INT >= 33) android.Manifest.permission.READ_MEDIA_AUDIO else android.Manifest.permission.READ_EXTERNAL_STORAGE)
        }) { Text("Allow") }
    }
}

/** What Android 13 and newer ask about for covers beside the songs: pictures and videos. */
private val coverPermissions = arrayOf(android.Manifest.permission.READ_MEDIA_IMAGES, android.Manifest.permission.READ_MEDIA_VIDEO)

/** "Covers beside your songs", with Allow (Android 13 and newer, not the Play build). */
@Composable
private fun CoverAccessNotice() {
    if (Build.VERSION.SDK_INT < 33 || fyi.nnx.needle.BuildConfig.PLAY) return
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(hasCoverAccess(context)) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            val now = hasCoverAccess(context)
            if (now && !allowed) runCatching { core.rescan() }
            allowed = now
        }
    }
    var askedAt by remember { mutableLongStateOf(0L) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        allowed = hasCoverAccess(context)
        if (allowed) runCatching { core.rescan() }
        else if (android.os.SystemClock.uptimeMillis() - askedAt < 500) openAppSettings(context)
    }
    if (allowed) return
    NoticeCard(
        "Covers beside your songs",
        "Some albums keep their cover in their folder: a picture (cover.jpg) or a short video that moves (cover.mp4). Android asks about pictures and videos apart from music. Needle reads only the covers in your music folders.",
    ) {
        FilledTonalButton(onClick = { askedAt = android.os.SystemClock.uptimeMillis(); ask.launch(coverPermissions) }) { Text("Allow") }
    }
}

/** Android's page for Needle in its Settings. */
internal fun openAppSettings(context: android.content.Context) {
    tryOpen("page in Settings for Needle") {
        context.startActivity(
            Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}
