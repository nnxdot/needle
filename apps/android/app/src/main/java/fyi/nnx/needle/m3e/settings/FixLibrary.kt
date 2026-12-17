package fyi.nnx.needle.m3e.settings

import androidx.compose.material3.RadioButton
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.layout.imePadding
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.PlaylistPlay
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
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
import fyi.nnx.needle.core.AlbumProblem
import fyi.nnx.needle.core.DuplicateSet
import fyi.nnx.needle.core.FileFailure
import fyi.nnx.needle.core.ReleaseChoice
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.core.SureMatch
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.CoverImage
import fyi.nnx.needle.m3e.kit.FadingChipRow
import fyi.nnx.needle.m3e.kit.M3FilterChip
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsGroupScope
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.filesChangeable
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.shownCover
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.tryOpen
import fyi.nnx.needle.ui.withPickedFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * Fix my library (today's ui/Tools.kt, drawn in M3E groups): how much is in good shape, a row
 * for each thing wrong, then the tools: Duplicates, Covers, Albums (MusicBrainz), Tidy. And
 * Import: plays, stars and playlists from other players.
 */

// ---------- Writing music files

/** Reads the library again; files Needle wrote are shown again to every app (a media scan). */
private fun refresh() {
    NeedleApp.instance.libraryChanged()
    val written = WrittenFiles.take()
    if (written.isNotEmpty()) android.media.MediaScannerConnection.scanFile(NeedleApp.instance, written.toTypedArray(), null, null)
}

/** The song files a write is about to change, or the folders Tidy moves files in: scanned after it. */
private object WrittenFiles {
    private var paths = emptyList<String>()

    @Synchronized fun set(files: List<String>) { paths = files }

    @Synchronized fun take(): List<String> = paths.also { paths = emptyList() }
}

/** Runs `work` off the main thread, then `done` with its result (or says what went wrong). */
private fun <T> work(work: suspend () -> T, finished: () -> Unit = {}, done: (T) -> Unit) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        withContext(Dispatchers.IO) { runCatching { work() } }
            .onSuccess(done)
            .onFailure { showMessage(it.message ?: "It did not work") }
        finished()
    }
}

/** The Play build on Android 12 and newer: Android's own question before each write. */
private val askAndroid: Boolean get() = fyi.nnx.needle.BuildConfig.PLAY && Build.VERSION.SDK_INT >= 31

private sealed interface Ask {
    data object None : Ask
    data class Question(val request: android.app.PendingIntent, val paths: List<String>) : Ask
    data object NotListed : Ask
    data object Failed : Ask
}

/** The songs' entries in Android's media list, by their paths (some may not be in it yet). */
private fun mediaUris(context: Context, paths: List<String>): List<Uri> {
    val uris = mutableListOf<Uri>()
    paths.chunked(50).forEach { chunk ->
        val where = "${MediaStore.MediaColumns.DATA} IN (${chunk.joinToString(",") { "?" }})"
        context.contentResolver.query(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, arrayOf(MediaStore.MediaColumns._ID), where, chunk.toTypedArray(), null)?.use { c ->
            while (c.moveToNext()) uris += android.content.ContentUris.withAppendedId(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, c.getLong(0))
        }
    }
    return uris
}

private fun androidQuestion(context: Context, ids: List<String>): Ask {
    if (ids.isEmpty() || core.songsArePrivate(ids)) return Ask.None
    val paths = core.songFiles(ids).filter { it.isNotEmpty() }
    if (paths.isEmpty()) return Ask.None
    val uris = mediaUris(context, paths)
    if (uris.isEmpty()) return Ask.NotListed
    return Ask.Question(MediaStore.createWriteRequest(context.contentResolver, uris), paths)
}

private fun trashRequest(context: Context, paths: List<String>): android.app.PendingIntent? {
    if (Build.VERSION.SDK_INT < 30 || paths.isEmpty()) return null
    val uris = mediaUris(context, paths)
    return if (uris.isEmpty()) null else MediaStore.createTrashRequest(context.contentResolver, uris, true)
}

/**
 * Asks for the right to change music files when it is missing (explaining why first), then runs
 * `then`. The same rules as today's app; the dialogs are Material's.
 */
@Composable
private fun rememberFileAccess(songIds: List<String> = emptyList()): (then: () -> Unit) -> Unit {
    val context = LocalContext.current
    var asking by remember { mutableStateOf<(() -> Unit)?>(null) }
    var pending by remember { mutableStateOf<(() -> Unit)?>(null) }
    var unchanged by remember { mutableStateOf<String?>(null) }
    val legacy = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val action = pending
        pending = null
        if (granted) action?.invoke() else showMessage("File changes were not allowed. You can grant storage access in app settings and try again.")
    }
    val allowed = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
        val action = pending
        pending = null
        if (result.resultCode == android.app.Activity.RESULT_OK) action?.invoke()
        else {
            WrittenFiles.set(emptyList())
            unchanged = "Android did not allow it, so the files stay as they were."
        }
    }
    val scope = rememberCoroutineScope()
    unchanged?.let { why ->
        AlertDialog(
            onDismissRequest = { unchanged = null },
            title = { Text("Nothing was changed") },
            text = { Text(why) },
            confirmButton = { TextButton(onClick = { unchanged = null }) { Text("OK") } },
        )
    }
    asking?.let { then ->
        AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text("Let Needle change your music files?") },
            text = { Text("To write tags and tidy files, Android needs to let Needle change files in your music folders. Needle keeps a copy of each file before it changes it, and checks the sound is the same after.") },
            confirmButton = {
                TextButton(onClick = {
                    asking = null
                    if (Build.VERSION.SDK_INT <= 28) {
                        pending = then
                        legacy.launch(android.Manifest.permission.WRITE_EXTERNAL_STORAGE)
                    } else if (Build.VERSION.SDK_INT >= 30) {
                        val opened = tryOpen("page in Settings for this") {
                            context.startActivity(
                                Intent(android.provider.Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:${context.packageName}"))
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                            )
                        }
                        if (opened) showMessage("Turn on Needle, then come back and try again")
                    } else {
                        showMessage("Android 10 does not allow editing these shared files by path. Open a copy with Needle to edit files in its own storage.")
                    }
                }) {
                    Text(
                        when {
                            Build.VERSION.SDK_INT <= 28 -> "Allow storage access"
                            Build.VERSION.SDK_INT >= 30 -> "Open settings"
                            else -> "How to edit a copy"
                        },
                    )
                }
            },
            dismissButton = { TextButton(onClick = { asking = null }) { Text("Not now") } },
        )
    }
    if (askAndroid) return { then ->
        scope.launch {
            when (val ask = withContext(Dispatchers.IO) { runCatching { androidQuestion(context, songIds) }.getOrElse { Ask.Failed } }) {
                is Ask.None -> then()
                is Ask.Question -> {
                    WrittenFiles.set(ask.paths)
                    pending = then
                    allowed.launch(IntentSenderRequest.Builder(ask.request.intentSender).build())
                }
                is Ask.NotListed -> unchanged = "Android does not list these files yet. Try again in a moment."
                is Ask.Failed -> unchanged = "Android could not ask about these files."
            }
        }
    }
    return { then ->
        val write = {
            scope.launch {
                val files = withContext(Dispatchers.IO) { runCatching { core.songFiles(songIds).filter { it.isNotEmpty() } }.getOrDefault(emptyList()) }
                WrittenFiles.set(files)
                then()
            }
            Unit
        }
        if (fyi.nnx.needle.ui.canChangeFiles(context) || (songIds.isNotEmpty() && runCatching { core.songsArePrivate(songIds) }.getOrDefault(false))) write() else asking = write
    }
}

// ---------- Small parts

@Composable
private fun Explain(text: String) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Loading(text: String) {
    Row(Modifier.padding(horizontal = 20.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        LoadingIndicator(Modifier.size(32.dp))
        Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** One block of a tool's list: a card on the corner scale. */
@Composable
private fun Card(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.padding(horizontal = 16.dp, vertical = 4.dp).fillMaxWidth().clip(M3Corners.Card).background(MaterialTheme.colorScheme.surfaceContainer).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
        content = content,
    )
}

/** A long list a hundred at a time, with a button for the next. */
@Composable
private fun <T> Paged(list: List<T>, row: @Composable (T) -> Unit) {
    var shown by remember { mutableIntStateOf(100) }
    list.take(shown).forEach { row(it) }
    if (list.size > shown) TextButton(onClick = { shown += 100 }, modifier = Modifier.padding(horizontal = 12.dp)) { Text("Show ${minOf(100, list.size - shown)} more") }
}

// ---------- Fix my library

/** Route.FixLibrary. */
@Composable
fun FixLibraryScreen() {
    // The Play build has no Tidy, and on Android 10 and 11 no Albums (as today).
    val tabs = remember {
        buildList {
            add("Duplicates")
            add("Covers")
            if (filesChangeable) add("Albums")
            if (!fyi.nnx.needle.BuildConfig.PLAY) add("Tidy")
        }
    }
    var tabName by rememberSaveable { mutableStateOf(tabs.first()) }
    val tab = tabs.indexOf(tabName).coerceAtLeast(0)
    val health by rememberLoaded { org.json.JSONObject(libraryHealthJson()) }
    var confirmForget by remember { mutableStateOf(false) }
    M3Page("Fix my library", Modifier.imePadding()) { padding ->
        LazyColumn(contentPadding = padding) {
            health?.let { h -> if (h.optInt("songs") > 0) item(key = "health") { Health(h, onTab = { tabName = it }, onForget = { confirmForget = true }) } }
            item(key = "tabs") {
                SettingsGroup("Tools") {
                    row { shapes ->
                        Column(Modifier.fillMaxWidth().clip(shapes.shape).background(MaterialTheme.colorScheme.surfaceContainer).padding(12.dp)) {
                            ConnectedGroup(tabs, tab, { tabName = tabs[it] })
                        }
                    }
                }
            }
            item(key = "tool-$tabName") {
                Column(Modifier.padding(top = 8.dp)) {
                    when (tabs[tab]) {
                        "Duplicates" -> Duplicates()
                        "Covers" -> MissingCovers()
                        "Albums" -> AlbumProblems()
                        else -> Tidy()
                    }
                }
            }
        }
    }
    if (confirmForget) {
        val gone = health?.optInt("gone") ?: 0
        Confirm("Forget ${count(gone, "song")} whose file is gone?", "They leave the library. Their plays stay in your history, and nothing on the phone changes.", "Forget them", onDismiss = { confirmForget = false }) {
            NeedleApp.instance.scope.launch(Dispatchers.IO) {
                val n = runCatching { core.forgetGone() }.getOrDefault(0u)
                NeedleApp.instance.libraryChanged()
                showMessage("Forgot ${count(n.toInt(), "song")}.")
            }
        }
    }
}

/** How much is in good shape (a wavy line), then a row for each thing wrong: its number, what, and the fix. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Health(h: org.json.JSONObject, onTab: (String) -> Unit, onForget: () -> Unit) {
    val nav = LocalNav.current
    val songs = h.optInt("songs")
    val fine = h.optInt("fine")
    Column(Modifier.padding(horizontal = 20.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(
            if (fine >= songs) "All ${count(songs, "song")} are in good shape."
            else "${fine * 100 / songs.coerceAtLeast(1)}% of your songs are in good shape. Tap a row to fix what is left.",
            style = MaterialTheme.typography.bodyLarge,
        )
        LinearWavyProgressIndicator(progress = { fine.toFloat() / songs.coerceAtLeast(1) }, modifier = Modifier.fillMaxWidth())
    }
    class Fix(val number: Int, val label: String, val action: String, val run: () -> Unit)
    val fixes = listOf(
        Fix(h.optInt("duplicate_copies"), "Extra copies of songs", "Show") { onTab("Duplicates") },
        Fix(h.optInt("albums_without_cover"), "Albums without a cover", "Find covers") { onTab("Covers") },
        Fix(if (filesChangeable) h.optInt("album_issues") else 0, "Albums missing a year, track numbers, or album artist", "Fix tags") { onTab("Albums") },
        Fix(h.optInt("no_genre"), "Songs with no genre", "Show them") { nav.open(Route.Rule("No genre", "not exists(genre)")) },
        Fix(h.optInt("no_artist"), "Songs with no artist", "Show them") { nav.open(Route.Rule("No artist", "not exists(artist)")) },
        Fix(h.optInt("no_album"), "Songs with no album", "Show them") { nav.open(Route.Rule("No album", "not exists(album)")) },
        Fix(h.optInt("gone"), "Songs whose file is gone", "Forget them", onForget),
        Fix(h.optInt("low_quality_albums"), "Albums in low quality", "Show") { nav.open(Route.Numbers) },
    ).filter { it.number > 0 }
    if (fixes.isNotEmpty()) SettingsGroup("To fix") {
        fixes.forEach { fix ->
            row { shapes ->
                SegmentedListItem(
                    onClick = fix.run,
                    shapes = shapes,
                    leadingContent = { Text("${fix.number}", style = MaterialTheme.typography.titleLarge.tabular, color = MaterialTheme.colorScheme.primary, modifier = Modifier.width(52.dp)) },
                    trailingContent = { Text(fix.action, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) },
                    colors = rowColors(),
                ) { Text(fix.label, style = MaterialTheme.typography.bodyLarge) }
            }
        }
    }
}

@Composable
private fun Duplicates() {
    var merging by remember { mutableStateOf(false) }
    val context = LocalContext.current
    var sets by remember { mutableStateOf<List<DuplicateSet>?>(null) }
    var round by remember { mutableIntStateOf(0) }
    var trash by remember { mutableStateOf<List<String>>(emptyList()) }
    val trashLauncher = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) {
        showMessage(if (it.resultCode == android.app.Activity.RESULT_OK) "Moved to the trash" else "The files stay")
        trash = emptyList()
    }
    LaunchedEffect(round) { sets = withContext(Dispatchers.IO) { runCatching { core.duplicates() }.getOrDefault(emptyList()) } }
    Explain("The same song more than once. Needle keeps the best copy; the others' plays, stars, and playlist places move to it.")
    val list = sets
    when {
        list == null -> Loading("Looking for songs that are here twice…")
        list.isEmpty() -> Explain("No duplicates. Nice and tidy.")
    }
    Paged(list.orEmpty()) { set ->
        var keep by remember(set) { mutableIntStateOf(set.keep.toInt()) }
        Card {
            set.songs.forEachIndexed { i, song ->
                Row(
                    Modifier.fillMaxWidth().clip(M3Corners.Thumb).clickable { keep = i }.padding(4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CoverImage(song.shownCover, Modifier.size(40.dp), shape = M3Corners.Thumb)
                    Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
                        Text(song.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text("${song.format} · ${set.paths[i].substringAfterLast('/')}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    if (i == keep) Text("Keep", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                }
            }
            FilledTonalButton(enabled = !merging, onClick = {
                val others = set.songs.filterIndexed { i, _ -> i != keep }
                val paths = set.paths.filterIndexed { i, _ -> i != keep }
                merging = true
                work({ core.mergeDuplicates(set.songs[keep].id, others.map { it.id }) }, { merging = false }) {
                    showMessage("Kept one")
                    sets = sets?.filterNot { it == set }
                    refresh()
                    trash = paths
                    round++
                }
            }) { Text("Keep this one") }
        }
    }
    if (trash.isNotEmpty()) {
        AlertDialog(
            onDismissRequest = { trash = emptyList() },
            title = { Text("Move the other files to the trash?") },
            text = { Text("They left your library. In the trash they stay 30 days, then go.") },
            confirmButton = {
                TextButton(onClick = {
                    val request = runCatching { trashRequest(context, trash) }.getOrNull()
                    if (request != null) trashLauncher.launch(IntentSenderRequest.Builder(request.intentSender).build())
                    else { showMessage("Android cannot move these; they stay"); trash = emptyList() }
                }) { Text("Move to trash") }
            },
            dismissButton = { TextButton(onClick = { trash = emptyList() }) { Text("Keep the files") } },
        )
    }
}

@Composable
private fun MissingCovers() {
    var albums by remember { mutableStateOf<List<Song>?>(null) }
    var busy by remember { mutableStateOf(false) }
    var round by remember { mutableIntStateOf(0) }
    LaunchedEffect(round) { albums = withContext(Dispatchers.IO) { runCatching { core.albumsWithoutCovers() }.getOrDefault(emptyList()) } }
    Explain("Albums with no cover. Needle can look for them on the Cover Art Archive, with each album's name and artist.")
    val list = albums
    when {
        list == null -> Loading("Looking…")
        list.isEmpty() -> Explain("Every album has a cover.")
        else -> Button(
            enabled = !busy,
            onClick = {
                busy = true
                work({ core.findCovers(list.map { it.id }) }, finished = { busy = false }) { found ->
                    showMessage("Found ${count(found.toInt(), "cover")}")
                    refresh()
                    round++
                }
            },
            modifier = Modifier.padding(horizontal = 16.dp),
        ) { Text(if (busy) "Looking online…" else "Find ${count(list.size, "cover")} online") }
    }
    if (!list.isNullOrEmpty()) SettingsGroup(null, Modifier.padding(top = 8.dp)) {
        list.take(100).forEach { song ->
            row { shapes ->
                SegmentedListItem(
                    shapes = shapes,
                    leadingContent = { CoverImage(null, Modifier.size(44.dp), shape = M3Corners.Thumb) },
                    supportingContent = { Text(song.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    colors = rowColors(),
                ) { Text(song.album, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
        }
    }
}

/** Look up all: the albums it goes through. */
private class LookUpAll(val albums: List<AlbumProblem>)

@Composable
private fun AlbumProblems() {
    var problems by remember { mutableStateOf<List<AlbumProblem>?>(null) }
    var looking by remember { mutableStateOf<AlbumProblem?>(null) }
    var round by remember { mutableIntStateOf(0) }
    LaunchedEffect(round) { problems = withContext(Dispatchers.IO) { runCatching { core.albumProblems() }.getOrDefault(emptyList()) } }
    // Online lookups (Settings › Library) let Needle ask MusicBrainz for them all at once.
    val online = rememberLoaded { playbackSettings().onlineMedia }.value == true
    var bulk by remember { mutableStateOf<LookUpAll?>(null) }
    bulk?.let { run ->
        BulkLookUp(run, onClose = { bulk = null }, onWritten = { bulk = null; round++ })
        return
    }
    val list = problems
    Explain(
        when {
            list.isNullOrEmpty() -> "Albums missing a year or track numbers, or with mixed artists. MusicBrainz can fill them in."
            online -> "${count(list.size, "album")} with gaps in their tags. Look one up on MusicBrainz, or look them all up: only sure matches are kept for you to check. You see every change before anything is written, and Needle keeps a backup of each file."
            else -> "${count(list.size, "album")} with gaps in their tags. Turn on online lookups in Settings › Library to match them on MusicBrainz."
        },
    )
    if (online && list != null && list.size > 1) FilledTonalButton(onClick = { bulk = LookUpAll(list) }, modifier = Modifier.padding(horizontal = 16.dp)) { Text("Look up all") }
    when {
        list == null -> Loading("Checking your albums…")
        list.isEmpty() -> Explain("Every album looks right.")
    }
    Paged(list.orEmpty()) { p ->
        Card {
            Text(p.album.ifBlank { "Unknown album" }, style = MaterialTheme.typography.titleMedium)
            Text("${p.artist} · ${count(p.songIds.size, "song")}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            p.problems.forEach { Text("• $it", style = MaterialTheme.typography.bodyMedium) }
            FilledTonalButton(enabled = online, onClick = { looking = p }) { Text("Look it up on MusicBrainz") }
        }
    }
    looking?.let { p -> ReleaseDialog(p) { changed -> looking = null; if (changed) round++ } }
}

/**
 * Look up all: every album with gaps looked up on MusicBrainz one after another, keeping only
 * sure matches; then the matches to tick, and Write. Nothing is written before the person says so.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun BulkLookUp(run: LookUpAll, onClose: () -> Unit, onWritten: () -> Unit) {
    var done by remember(run) { mutableIntStateOf(0) }
    var failed by remember(run) { mutableIntStateOf(0) }
    var finished by remember(run) { mutableStateOf(false) }
    var stopping by remember(run) { mutableStateOf(false) }
    var writing by remember(run) { mutableStateOf(false) }
    val found = remember(run) { mutableStateListOf<Pair<AlbumProblem, SureMatch>>() }
    val unticked = remember(run) { mutableStateMapOf<String, Boolean>() }
    val total = run.albums.size
    LaunchedEffect(run) {
        for ((i, album) in run.albums.withIndex()) {
            if (stopping) break
            val result = withContext(Dispatchers.IO) { runCatching { core.lookUpSureMatch(album.album, album.artist, album.songIds, i == 0) } }
            result.getOrNull()?.let { found += album to it }
            if (result.isFailure) failed++
            done = i + 1
        }
        finished = true
    }
    BackHandler { stopping = true; onClose() }
    val chosen = found.filter { unticked[it.second.release.id] != true }
    val access = rememberFileAccess(chosen.flatMap { it.second.songIds })
    val matches = if (found.size == 1) "1 sure match" else "${found.size} sure matches"
    Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        TextButton(onClick = { stopping = true; onClose() }) { Text("Back to the list") }
        if (!finished) OutlinedButton(enabled = !stopping, onClick = { stopping = true }) { Text(if (stopping) "Stopping…" else "Stop") }
        else Button(enabled = chosen.isNotEmpty() && !writing, onClick = {
            access {
                writing = true
                work({ core.applySureMatches(chosen.map { it.second.release.id }) }, { writing = false }) { report ->
                    showMessage(
                        if (report.failed.isEmpty()) "Updated ${count(report.saved.toInt(), "song")} in ${count(chosen.size, "album")}. Needle kept a backup of each file."
                        else "Updated ${report.saved}; ${report.failed.size} failed: ${report.failed.take(3).joinToString("; ")}",
                    )
                    refresh()
                    onWritten()
                }
            }
        }) { Text(if (writing) "Writing…" else "Write ${count(chosen.size, "album")}") }
    }
    if (!finished) LinearWavyProgressIndicator(progress = { done.toFloat() / total.coerceAtLeast(1) }, modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp))
    Explain(
        if (finished) "Looked up $done of $total: $matches. Untick any you do not want, then write them; Needle keeps a backup of each file."
        else "Looking up $done of $total on MusicBrainz (about a second or two each): $matches so far.",
    )
    if (failed > 0) Explain("${count(failed, "album")} could not be looked up (no connection, or MusicBrainz was busy).")
    if (found.isNotEmpty()) SettingsGroup(null) {
        found.forEach { (album, match) -> matchRow(album, match, unticked, finished && !writing) }
    }
}

private fun SettingsGroupScope.matchRow(album: AlbumProblem, match: SureMatch, unticked: MutableMap<String, Boolean>, enabled: Boolean) {
    row { shapes ->
        val release = match.release
        val ticked = unticked[release.id] != true
        val about = listOfNotNull(release.title, release.artist.ifBlank { null }, release.year.takeIf { it > 0u }?.toString(), release.country.ifBlank { null }).joinToString(" · ")
        val changes = match.changes.toInt()
        SegmentedListItem(
            shapes = shapes,
            modifier = Modifier.toggleable(ticked, enabled = enabled, role = Role.Checkbox) { unticked[release.id] = !it },
            leadingContent = { Checkbox(ticked, onCheckedChange = null, enabled = enabled) },
            supportingContent = { Text("${album.artist} · $about · $changes ${if (changes == 1) "song changes" else "songs change"}", maxLines = 2, overflow = TextOverflow.Ellipsis) },
            colors = rowColors(),
        ) { Text(album.album.ifBlank { "Unknown album" }, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }
}

@Composable
private fun ReleaseDialog(album: AlbumProblem, onDone: (Boolean) -> Unit) {
    var applying by remember { mutableStateOf(false) }
    var choices by remember { mutableStateOf<List<ReleaseChoice>?>(null) }
    val access = rememberFileAccess(album.songIds)
    LaunchedEffect(album) {
        choices = withContext(Dispatchers.IO) {
            runCatching { core.findReleases(album.songIds) }.onFailure { showMessage(it.message ?: "MusicBrainz did not answer") }.getOrDefault(emptyList())
        }
    }
    AlertDialog(
        onDismissRequest = { onDone(false) },
        title = { Text(album.album) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                val list = choices
                when {
                    list == null -> Loading("Asking MusicBrainz…")
                    list.isEmpty() -> Text("MusicBrainz knows no album by that name.")
                }
                list.orEmpty().forEach { r ->
                    Row(
                        Modifier.fillMaxWidth().clip(M3Corners.Thumb).clickable(enabled = !applying) {
                            access {
                                applying = true
                                work({ core.applyRelease(r.id) }, { applying = false }) { report ->
                                    showMessage(if (report.failed.isEmpty()) "Tagged ${count(report.saved.toInt(), "song")}" else "Tagged ${report.saved}; ${report.failed.size} could not be changed")
                                    refresh()
                                    onDone(true)
                                }
                            }
                        }.padding(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(r.title, style = MaterialTheme.typography.bodyLarge)
                            Text(
                                listOf(r.artist, r.year.takeIf { it > 0u }?.toString(), r.country, r.format).filter { !it.isNullOrBlank() }.joinToString(" · "),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Text("${r.matched}/${album.songIds.size}", style = MaterialTheme.typography.labelLarge.tabular, color = MaterialTheme.colorScheme.primary)
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = { onDone(false) }) { Text("Close") } },
    )
}

private val tidyPlanLock = Any()
private val tidyTokens = listOf("{album_artist}", "{artist}", "{album}", "{year}", "{disc}", "{disc-}", "{track}", "{title}")

internal fun validTidyPattern(pattern: String): Boolean {
    val literal = tidyTokens.fold(pattern) { text, token -> text.replace(token, "") }
    return pattern.length <= 240 && pattern.substringAfterLast('/').contains("{title}") &&
        literal.none { it in "{}\\:*?\"<>|" || it.isISOControl() } &&
        pattern.split('/').all { it.isNotBlank() && it.trim() !in listOf(".", "..") }
}

@Composable
private fun Tidy() {
    val patterns = remember { runCatching { core.tidyPatterns() }.getOrDefault(emptyList()) }
    if (patterns.isEmpty()) return
    var pattern by rememberSaveable { mutableStateOf(patterns.first()) }
    var busy by remember { mutableStateOf(false) }
    var canUndo by remember { mutableStateOf(runCatching { core.canUndoTidy() }.getOrDefault(false)) }
    var failures by remember { mutableStateOf<List<FileFailure>>(emptyList()) }
    var round by remember { mutableIntStateOf(0) }
    val access = rememberFileAccess()
    var custom by rememberSaveable { mutableStateOf(false) }
    var draft by rememberSaveable { mutableStateOf(patterns.first()) }
    val valid = validTidyPattern(draft.trim())
    val previewed = !custom || (valid && pattern == draft.trim())
    val plannedLoad = rememberLoaded(pattern, round, cache = false) { synchronized(tidyPlanLock) { planTidy(pattern) } }
    val plan by plannedLoad
    Explain("Choose how to name files inside each music folder. You can undo the move.")
    SettingsGroup("Folder and file names") {
        (patterns + "Custom").forEach { option ->
            val isCustom = option == "Custom"
            val selected = if (isCustom) custom else !custom && option == pattern
            row { shapes ->
                val scheme = MaterialTheme.colorScheme
                Row(
                    Modifier.fillMaxWidth().clip(shapes.shape)
                        .background(if (selected) scheme.secondaryContainer else scheme.surfaceContainer)
                        .selectable(selected, enabled = !busy, role = Role.RadioButton) {
                            custom = isCustom
                            if (!isCustom) pattern = option
                        }.padding(horizontal = 16.dp, vertical = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RadioButton(selected = selected, onClick = null)
                    Text(option.replace("{", "").replace("}", "").replace("album_artist", "album artist").replace("/", " / "),
                        style = MaterialTheme.typography.bodyMedium,
                        color = if (selected) scheme.onSecondaryContainer else scheme.onSurface)
                }
            }
        }
    }
    if (custom) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
            TextField(draft, { draft = it }, label = { Text("Custom pattern") }, enabled = !busy,
                isError = !valid, modifier = Modifier.fillMaxWidth(),
                supportingText = { Text(if (valid) "Use / between folders. Tags include {artist}, {album_artist}, {album}, {year}, {disc}, {disc-}, {track} and {title}."
                    else "Use known tags and include {title} in the filename. Keep folders relative.") })
            if (!previewed) Button(enabled = valid && !busy, onClick = { pattern = draft.trim() }) { Text("Preview changes") }
        }
    }
    val p = plan.takeIf { previewed }
    if (previewed && plannedLoad.loading) Loading("Working it out…") else if (p != null) Card {
        Text(if (p.moves == 0u) "Everything is where it should be." else "${count(p.moves.toInt(), "file")} to move", style = MaterialTheme.typography.titleMedium)
        Text("${p.inPlace} already in place${if (p.skipped > 0u) ", ${p.skipped} left alone" else ""}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        p.examples.forEach { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis) }
        if (p.moves > 0u) Button(enabled = !busy, onClick = {
            access {
                busy = true
                work({ WrittenFiles.set(runCatching { core.folders() }.getOrDefault(emptyList())); core.tidy() }, finished = { busy = false; canUndo = core.canUndoTidy() }) { result ->
                    failures = result.failures
                    showMessage("Moved ${count(result.moved.toInt(), "file")}${if (result.failures.isEmpty()) "" else "; ${result.failures.size} files could not be moved"}")
                    refresh()
                    round++
                }
            }
        }) { Text(if (busy) "Moving…" else "Move the files") }
    }
    failures.forEach { failure ->
        Card { Text(failure.path, style = MaterialTheme.typography.bodyMedium); Text(failure.reason, color = MaterialTheme.colorScheme.error) }
    }
    if (canUndo) TextButton(onClick = {
        access { work({ WrittenFiles.set(runCatching { core.folders() }.getOrDefault(emptyList())); core.undoTidy() }, finished = { canUndo = core.canUndoTidy(); refresh(); round++ }) { back -> showMessage("Put back ${count(back.toInt(), "file")}") } }
    }, modifier = Modifier.padding(horizontal = 12.dp)) { Text("Undo the last tidy") }
}

// ---------- Import

/** Route.Import: plays, stars and playlists from other players and services. */
@Composable
fun ImportScreen() {
    val context = LocalContext.current
    var busy by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<String?>(null) }
    var history by remember { mutableStateOf(false) }
    fun run(kind: String, uri: Uri?) {
        uri ?: return
        busy = true
        work({ withPickedFile(context, uri) { core.importFile(kind, it) } }, finished = { busy = false }) { result = it; refresh() }
    }
    val itunes = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { run("itunes", it) }
    val spotify = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { run("spotify", it) }
    val playlist = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { run("playlist", it) }
    M3Page("Import") { padding ->
        LazyColumn(contentPadding = padding) {
            item(key = "about") { Explain("Bring in your plays, stars, and playlists from another player. Songs are matched to the music you already have.") }
            item(key = "rows") {
                SettingsGroup(null) {
                    linkRow(Icons.Rounded.LibraryMusic, "iTunes, Apple Music, or MusicBee", "Their library XML file: plays, stars, and playlists", enabled = !busy) { tryOpen("file picker") { itunes.launch(arrayOf("*/*")) } }
                    linkRow(Icons.Rounded.Album, "Spotify", "Your data download from Spotify (the zip): plays and playlists", enabled = !busy) { tryOpen("file picker") { spotify.launch(arrayOf("*/*")) } }
                    linkRow(Icons.Rounded.PlaylistPlay, "A playlist file", "An .m3u or .m3u8 playlist", enabled = !busy) { tryOpen("file picker") { playlist.launch(arrayOf("*/*")) } }
                    linkRow(Icons.Rounded.History, "Last.fm or ListenBrainz", "Your listening history, by your user name", enabled = !busy) { history = true }
                }
            }
            if (busy) item(key = "busy") { Loading("Bringing it in…") }
            result?.let { item(key = "result") { Card { Text(it, style = MaterialTheme.typography.bodyLarge) } } }
        }
    }
    if (history) {
        var service by remember { mutableStateOf("listenbrainz") }
        var user by remember { mutableStateOf("") }
        var key by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { history = false },
            title = { Text("Listening history") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    ConnectedGroup(listOf("ListenBrainz", "Last.fm"), if (service == "lastfm") 1 else 0, { service = if (it == 1) "lastfm" else "listenbrainz" })
                    TextField(user, { user = it }, label = { Text("User name") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    if (service == "lastfm") TextField(
                        key, { key = it },
                        label = { Text("Last.fm API key") },
                        supportingText = { Text("From last.fm/api") },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            confirmButton = {
                TextButton(enabled = user.isNotBlank() && (service != "lastfm" || key.isNotBlank()), onClick = {
                    history = false
                    busy = true
                    work({ core.importHistory(service, user.trim(), key.trim()) }, finished = { busy = false }) { result = it; refresh() }
                }) { Text("Bring it in") }
            },
            dismissButton = { TextButton(onClick = { history = false }) { Text("Cancel") } },
        )
    }
}
