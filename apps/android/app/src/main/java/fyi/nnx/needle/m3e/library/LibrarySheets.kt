package fyi.nnx.needle.m3e.library

import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.History
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.SoundMatch
import fyi.nnx.needle.core.TagChange
import fyi.nnx.needle.core.TagReport
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.ui.FolderWork
import fyi.nnx.needle.ui.Sheet
import fyi.nnx.needle.ui.SourceRowPrefix
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.canChangeFiles
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.folderName
import fyi.nnx.needle.ui.libraryWrite
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.tellSaved
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.DateFormat
import java.util.Date

/*
 * The library's sheets from `Ui.sheet` (extras/Sheets.kt hosts them all in one bottom sheet):
 * Add to a playlist, New playlist, Edit playlist, Edit tags. Each: a title, then its rows or
 * fields, then its buttons at the foot (filled for the main one).
 */

private fun close() { Ui.sheet.value = null }

@Composable
private fun SheetTitle(text: String, sub: String? = null) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 12.dp)) {
        Text(text, style = MaterialTheme.typography.headlineSmall)
        if (sub != null) Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Cancel and the main button, at the sheet's foot. */
@Composable
private fun SheetButtons(main: String, enabled: Boolean, onMain: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onClick = ::close, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text("Cancel") }
        Button(onClick = onMain, enabled = enabled, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text(main) }
    }
}

// ---------- Add to a playlist

/** The playlists that can take songs, with New playlist first. A whole folder goes through the core. */
@Composable
fun AddToPlaylistSheet(sheet: Sheet.AddToPlaylist) {
    val ids = sheet.ids
    val folder = sheet.folder
    val playlistsLoad = rememberLoaded { playlists() }
    val playlists by playlistsLoad
    SheetTitle("Add to a playlist", folder?.let { folderName(it) } ?: ids.size.takeIf { it > 1 }?.let { count(it, "song") })
    Row(
        Modifier
            .padding(horizontal = 16.dp)
            .fillMaxWidth()
            .clip(M3Corners.Cover)
            .background(MaterialTheme.colorScheme.secondaryContainer)
            .clickable { Ui.sheet.value = Sheet.NewPlaylist(ids, folder = folder) }
            .heightIn(min = 64.dp)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(Modifier.size(44.dp).clip(M3Corners.Thumb).background(MaterialTheme.colorScheme.primary), contentAlignment = Alignment.Center) {
            Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null, tint = MaterialTheme.colorScheme.onPrimary)
        }
        Text("New playlist", style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSecondaryContainer)
    }
    if (playlistsLoad.loading) Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
    // Not one that picks its own songs, nor one the server lets you only read, nor one on a
    // service that takes no songs from here.
    val list = playlists.orEmpty().filter { !it.smart && !it.readOnly && it.canAddSongs }
    LazyColumn(Modifier.heightIn(max = 460.dp).padding(top = 8.dp)) {
        items(list, key = { it.id }) { playlist ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable {
                        close()
                        if (folder != null) return@clickable FolderWork.addTo(folder, playlist.id, playlist.name)
                        NeedleApp.instance.scope.launch(Dispatchers.Main) {
                            // A playlist on a service holds only that service's songs: its one plain line, if it says no.
                            val refused = withContext(Dispatchers.IO) { runCatching { core.playlistRefuses(playlist.id, ids) }.getOrNull() }
                            if (refused != null) return@launch showMessage(refused)
                            libraryWrite({ core.addToPlaylist(playlist.id, ids) }, { showMessage(it.message ?: "Could not add it") }) { saved ->
                                tellSaved(playlist.id, saved, "Added to ${playlist.name}")
                            }
                        }
                    }
                    .heightIn(min = 64.dp)
                    .padding(horizontal = 28.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                PlaylistCover(playlist, Modifier.size(44.dp), M3Corners.Thumb)
                Column(Modifier.weight(1f)) {
                    Text(playlist.name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(playlistLine(playlist), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                }
            }
        }
    }
    Spacer(Modifier.size(16.dp))
}

// ---------- New and edit playlist

@Composable
fun NewPlaylistSheet(sheet: Sheet.NewPlaylist) = PlaylistForm(null, sheet.ids, sheet.smart, sheet.folder)

@Composable
fun EditPlaylistSheet(sheet: Sheet.EditPlaylist) = PlaylistForm(sheet.id, emptyList(), false, null)

/** Makes a playlist (of songs, or a smart one that follows a rule), or changes one. */
@Composable
private fun PlaylistForm(editing: String?, ids: List<String>, smartAtFirst: Boolean, folder: String?) {
    val detailLoad = rememberLoaded(editing) { editing?.let { playlistDetail(it) } }
    val detail by detailLoad
    // Filled in once the playlist has loaded, then left to the person. From a folder: its name.
    var name by remember(detail?.id) { mutableStateOf(detail?.name ?: folder?.let { folderName(it) } ?: "") }
    // From a folder: whether new files in it join by themselves.
    var follow by remember { mutableStateOf(false) }
    var description by remember(detail?.id) { mutableStateOf(detail?.description ?: "") }
    var smart by remember(detail?.id) { mutableStateOf(detail?.rule != null || (editing == null && smartAtFirst)) }
    var rule by remember(detail?.id) { mutableStateOf(detail?.rule ?: "") }
    // What the form showed at first: only what the person changes is saved.
    val before = remember(detail?.id) { (detail?.name ?: "") to (detail?.description ?: "") }
    var saving by remember { mutableStateOf(false) }
    // A new playlist may live on a signed-in source's account (YouTube Music's), not in Needle.
    val accounts = remember { if (editing == null && folder == null) Sources.list.value.filter { it.signedIn && it.canEditPlaylists } else emptyList() }
    var onAccount by remember { mutableStateOf<fyi.nnx.needle.core.CatalogueSource?>(null) }
    // Checked off the main thread as the rule is typed.
    val problem by produceState<String?>(null, smart, rule) {
        value = if (smart && rule.isNotBlank()) withContext(Dispatchers.IO) { runCatching { core.checkRule(rule) }.getOrNull() } else null
    }
    SheetTitle(if (editing == null) "New playlist" else "Edit playlist", folder?.let { "From ${folderName(it)}" } ?: ids.size.takeIf { it > 0 }?.let { "With ${count(it, "song")}" })
    Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (editing == null && ids.isEmpty() && onAccount == null && folder == null) {
            ConnectedGroup(listOf("Songs I pick", "Smart"), if (smart) 1 else 0, { smart = it == 1 })
        }
        OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true, shape = RoundedCornerShape(16.dp), modifier = Modifier.fillMaxWidth())
        if (folder != null) {
            // One switch, as Settings words one.
            Row(
                Modifier.fillMaxWidth().clip(M3Corners.Cover).background(MaterialTheme.colorScheme.surfaceContainerHigh)
                    .toggleable(follow, role = Role.Switch) { follow = it }.padding(16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Keep it up to date", style = MaterialTheme.typography.bodyLarge)
                    Text("New songs in this folder join by themselves", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Switch(
                    checked = follow, onCheckedChange = null,
                    thumbContent = if (follow) ({ Icon(Icons.Rounded.Check, null, Modifier.size(SwitchDefaults.IconSize)) }) else null,
                )
            }
        }
        if (onAccount == null && folder == null) OutlinedTextField(description, { description = it }, label = { Text("Description (if you like)") }, shape = RoundedCornerShape(16.dp), modifier = Modifier.fillMaxWidth())
        if (accounts.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(selected = onAccount == null, onClick = { onAccount = null }, label = { Text("In Needle") })
            accounts.forEach { a -> FilterChip(selected = onAccount?.id == a.id, onClick = { onAccount = a; smart = false }, label = { Text("On ${a.name}") }) }
        }
        if (smart) OutlinedTextField(
            rule, { rule = it },
            label = { Text("Rule") },
            placeholder = { Text("rating >= 4 and genre = \"Pop\"") },
            isError = problem != null,
            supportingText = { Text(problem ?: "Songs that match this rule, as you would type it in search.") },
            shape = RoundedCornerShape(16.dp),
            modifier = Modifier.fillMaxWidth(),
        )
    }
    SheetButtons(
        if (editing == null) "Make it" else "Save",
        // Once only: a second tap while it saves would make the playlist twice.
        enabled = !saving && name.isNotBlank() && (!smart || (rule.isNotBlank() && problem == null)),
    ) {
        saving = true
        if (folder != null) return@SheetButtons FolderWork.make(folder, name.trim(), follow, failed = { saving = false }) { close() }
        val account = onAccount
        libraryWrite({
            if (editing == null && account != null) core.catalogueCreatePlaylist(account.id, name, ids.map { it.removePrefix(SourceRowPrefix) })
            else if (editing == null) core.createPlaylist(name, description, ids, if (smart) rule else null)
            else core.editPlaylist(editing, name, description, if (smart) rule else null, before.first, before.second)
        }, { saving = false; showMessage(it.message ?: "Could not save it") }) { result ->
            if (editing != null && result is fyi.nnx.needle.core.PlaylistSaved) tellSaved(editing, result, "Saved")
            else showMessage(if (account != null) "Made $name on ${account.name}" else "Made $name")
            close()
        }
    }
}

// ---------- Edit tags

/**
 * Changes the tags of one song or many. With many, a field shows a value only when every song
 * has it; left as it is, each song keeps its own. One song: find it by its sound, earlier versions.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun EditTagsSheet(sheet: Sheet.EditTags) {
    val ids = sheet.ids
    var loaded by remember { mutableStateOf(false) }
    val start = remember { mutableStateMapOf<String, String>() }
    val now = remember { mutableStateMapOf<String, String>() }
    var backups by remember { mutableStateOf<List<fyi.nnx.needle.core.TagBackupInfo>>(emptyList()) }
    var identifying by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    val access = rememberChangeFiles(ids)
    LaunchedEffect(ids) {
        val tags = withContext(Dispatchers.IO) { ids.mapNotNull { runCatching { core.songTags(it) }.getOrNull() } }
        fun shared(f: (fyi.nnx.needle.core.SongTags) -> String) = tags.map(f).distinct().singleOrNull() ?: ""
        val fields = mapOf(
            "title" to shared { it.title },
            "artist" to shared { it.artist },
            "album" to shared { it.album },
            "albumArtist" to shared { it.albumArtist },
            "genre" to shared { it.genre },
            "year" to shared { if (it.year > 0u) it.year.toString() else "" },
            "track" to shared { if (it.trackNumber > 0u) it.trackNumber.toString() else "" },
        )
        start.putAll(fields)
        now.putAll(fields)
        if (ids.size == 1) backups = withContext(Dispatchers.IO) { runCatching { core.tagBackups(ids[0]) }.getOrDefault(emptyList()) }
        loaded = true
    }
    fun changed(key: String) = now[key] != start[key]
    fun text(key: String) = now[key]?.takeIf { changed(key) }
    fun number(key: String) = now[key]?.takeIf { changed(key) }?.let { it.trim().toUIntOrNull() ?: 0u }
    SheetTitle(if (ids.size == 1) "Edit tags" else "Edit ${ids.size} songs", "Needle keeps a copy of each file before changing it.")
    if (!loaded) {
        Box(Modifier.fillMaxWidth().padding(32.dp), contentAlignment = Alignment.Center) { LoadingIndicator() }
        return
    }
    Column(Modifier.heightIn(max = 520.dp).verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        val fields = buildList {
            if (ids.size == 1) add("title" to "Title")
            add("artist" to "Artist")
            add("album" to "Album")
            add("albumArtist" to "Album artist")
            add("genre" to "Genre")
            add("year" to "Year")
            if (ids.size == 1) add("track" to "Track number")
        }
        fields.forEach { (key, label) ->
            OutlinedTextField(
                value = now[key] ?: "",
                onValueChange = { now[key] = it },
                label = { Text(label) },
                placeholder = { if (ids.size > 1 && start[key].isNullOrEmpty()) Text("As each song has it") },
                singleLine = true,
                shape = RoundedCornerShape(16.dp),
                keyboardOptions = if (key == "year" || key == "track") KeyboardOptions(keyboardType = KeyboardType.Number) else KeyboardOptions.Default,
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (ids.size == 1) {
            FilledTonalButton(onClick = { identifying = true }) {
                Icon(Icons.Rounded.GraphicEq, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text("Find what it is by its sound")
            }
            if (backups.isNotEmpty()) {
                Text("Earlier versions", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = 8.dp))
                backups.take(5).forEach { b ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Rounded.History, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(18.dp))
                        Text(DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(b.createdAt * 1000)), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f).padding(start = 8.dp))
                        TextButton(onClick = {
                            access {
                                fileWork({ core.restoreTags(ids[0], b.createdAt) }) {
                                    showMessage("Put back the tags from then")
                                    close()
                                }
                            }
                        }) { Text("Put back") }
                    }
                }
            }
        }
    }
    SheetButtons(if (saving) "Saving…" else "Save", enabled = !saving && now.keys.any(::changed)) {
        access {
            val change = TagChange(
                title = text("title").takeIf { ids.size == 1 },
                artist = text("artist"),
                album = text("album"),
                albumArtist = text("albumArtist"),
                genre = text("genre"),
                year = number("year"),
                trackNumber = number("track").takeIf { ids.size == 1 },
            )
            saving = true
            fileWork({ core.editTags(ids, change) }, finished = { saving = false }) { r: TagReport ->
                showMessage(if (r.failed.isEmpty()) "Saved the tags of ${count(r.saved.toInt(), "song")}" else "Saved ${r.saved}; ${r.failed.size} could not be changed")
                close()
            }
        }
    }
    if (identifying) IdentifyDialog(ids[0], access) { identifying = false; if (it) close() }
}

/** The files a write is about to change, scanned after it so other apps see the new tags. */
private var writtenFiles = emptyList<String>()

/** Runs a file change off the main thread, then `done` with its result (or says what went wrong); then the library is read again. */
private fun <T> fileWork(work: () -> T, finished: () -> Unit = {}, done: (T) -> Unit) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        withContext(Dispatchers.IO) { runCatching(work) }
            .onSuccess(done)
            .onFailure { showMessage(it.message ?: "It did not work") }
        finished()
        NeedleApp.instance.libraryChanged()
        val written = writtenFiles.also { writtenFiles = emptyList() }
        if (written.isNotEmpty()) android.media.MediaScannerConnection.scanFile(NeedleApp.instance, written.toTypedArray(), null, null)
    }
}

/**
 * Before a change to music files: Android's "All files access" when it is missing (explained
 * first, then its page in Settings); the songs' files are noted so they are scanned after.
 * This build is never the Play build, whose per-file question is not needed here.
 */
@Composable
private fun rememberChangeFiles(songIds: List<String>): (then: () -> Unit) -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var asking by remember { mutableStateOf(false) }
    if (asking) AlertDialog(
        onDismissRequest = { asking = false },
        title = { Text("Let Needle change your music files?") },
        text = { Text("To write tags, Android needs to let Needle change files in your music folders. Needle keeps a copy of each file before it changes it.") },
        confirmButton = {
            TextButton(onClick = {
                asking = false
                if (Build.VERSION.SDK_INT >= 30) {
                    val opened = tryOpen("page in Settings for this") {
                        context.startActivity(Intent(android.provider.Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:${context.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                    if (opened) showMessage("Turn on Needle, then come back and try again")
                } else {
                    tryOpen("app settings") {
                        context.startActivity(Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                }
            }) { Text("Open settings") }
        },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Not now") } },
    )
    return { then ->
        scope.launch {
            val private = withContext(Dispatchers.IO) { songIds.isNotEmpty() && runCatching { core.songsArePrivate(songIds) }.getOrDefault(false) }
            if (canChangeFiles(context) || private) {
                writtenFiles = withContext(Dispatchers.IO) { runCatching { core.songFiles(songIds).filter { it.isNotEmpty() } }.getOrDefault(emptyList()) }
                then()
            } else asking = true
        }
    }
}

/** What a song is, from its sound (AcoustID); a match's names can be written into it. */
@Composable
private fun IdentifyDialog(id: String, access: (() -> Unit) -> Unit, onDone: (changed: Boolean) -> Unit) {
    val context = LocalContext.current
    var applying by remember { mutableStateOf(false) }
    var key by remember { mutableStateOf("") }
    var hasKey by remember { mutableStateOf(runCatching { core.hasAcoustidKey() }.getOrDefault(false)) }
    var matches by remember { mutableStateOf<List<SoundMatch>?>(null) }
    // Busy from the start when there is a key, so "No match found" never shows before the search.
    var busy by remember { mutableStateOf(hasKey) }
    LaunchedEffect(hasKey) {
        if (hasKey) {
            busy = true
            matches = withContext(Dispatchers.IO) { runCatching { core.identify(id) }.onFailure { showMessage(it.message ?: "Could not identify it") }.getOrDefault(emptyList()) }
            busy = false
        }
    }
    AlertDialog(
        onDismissRequest = { onDone(false) },
        title = { Text("Find it by its sound") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                when {
                    !hasKey -> {
                        Text("Needle asks AcoustID, which needs a free application key.")
                        TextButton(onClick = {
                            tryOpen("web browser") { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://acoustid.org/new-application")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                        }) { Text("Get a key at acoustid.org") }
                        OutlinedTextField(key, { key = it }, label = { Text("Application key") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    }
                    busy -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                        Text("Listening…")
                    }
                    matches.isNullOrEmpty() -> Text("No match found.")
                    else -> matches!!.take(6).forEach { m ->
                        Row(
                            // Once: a second tap would write the tags again.
                            Modifier.fillMaxWidth().clip(M3Corners.Thumb).clickable(enabled = !applying) {
                                access {
                                    applying = true
                                    fileWork({ core.applyMatch(id, m) }, { applying = false }) { showMessage("Saved"); onDone(true) }
                                }
                            }.padding(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(m.title, style = MaterialTheme.typography.bodyLarge)
                                Text(listOf(m.artist, m.album).filter { it.isNotBlank() }.joinToString(" · "), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Box(Modifier.clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer).padding(horizontal = 8.dp, vertical = 2.dp)) {
                                Text("${m.score}%", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSecondaryContainer)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (!hasKey) TextButton(enabled = key.isNotBlank(), onClick = { runCatching { core.setAcoustidKey(key) }; hasKey = runCatching { core.hasAcoustidKey() }.getOrDefault(false) }) { Text("Save key") }
        },
        dismissButton = { TextButton(onClick = { onDone(false) }) { Text("Close") } },
    )
}
