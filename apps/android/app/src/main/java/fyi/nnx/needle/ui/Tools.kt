package fyi.nnx.needle.ui

import androidx.compose.foundation.layout.width
import androidx.compose.runtime.collectAsState
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.Settings as AndroidSettings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.PhoneAndroid
import androidx.compose.material.icons.rounded.PlaylistPlay
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.AlbumProblem
import fyi.nnx.needle.core.DuplicateSet
import fyi.nnx.needle.core.Output
import fyi.nnx.needle.core.ReleaseChoice
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.core.SoundMatch
import fyi.nnx.needle.core.TagChange
import fyi.nnx.needle.core.TagReport
import fyi.nnx.needle.core.TidyPlan
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.text.DateFormat
import java.util.Date

/*
 * The library tools, as on desktop: the tag editor, Fix my library, importing from other
 * players, the theme editor, and choosing several speakers.
 */

private fun refresh() = refreshWrittenFiles()

internal fun refreshWrittenFiles() {
    NeedleApp.instance.libraryChanged()
    // The written files, shown again to every app (both builds): after Needle's copy replaces a
    // song, Android keeps the song in its media list as "pending" (seen by Needle only, hidden
    // from other players and Files) until it is scanned again.
    val written = WrittenFiles.take()
    if (written.isNotEmpty()) android.media.MediaScannerConnection.scanFile(NeedleApp.instance, written.toTypedArray(), null, null)
}

/**
 * The song files a write is about to change (`rememberFileAccess`), or the music folders Tidy
 * moves files in: scanned by `refresh` after it (a folder with all that is in it).
 */
private object WrittenFiles {
    private var paths = emptyList<String>()

    @Synchronized fun set(files: List<String>) { paths = files }

    @Synchronized fun take(): List<String> = paths.also { paths = emptyList() }
}

/** Runs `work` off the main thread, then `done` with its result (or says what went wrong). */
private fun <T> work(work: suspend () -> T, finished: () -> Unit = {}, done: (T) -> Unit) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        fyi.nnx.needle.performOperation(
            { withContext(Dispatchers.IO) { work() } }, done,
            { showMessage(it.message ?: "It did not work") }, finished,
        )
    }
}

// ---------- Changing music files needs "All files access"

/**
 * Whether this Needle can change music files at all. The Play build has no "All files access":
 * on Android 12 and newer it asks Android about the songs to change before each write
 * (`askAndroid`); Android 8 and 9 write as before; Android 10 and 11 offer no tag writing
 * (PLAY.md: Android 11 refuses a write by path even after "Allow").
 */
val filesChangeable: Boolean get() = !fyi.nnx.needle.BuildConfig.PLAY || Build.VERSION.SDK_INT <= 28 || Build.VERSION.SDK_INT >= 31

/** The Play build on Android 12 and newer: Android's own question before each write. */
private val askAndroid: Boolean get() = fyi.nnx.needle.BuildConfig.PLAY && Build.VERSION.SDK_INT >= 31

/** Whether Needle may change music files (tags, tidying), which Android asks about once. */
fun canChangeFiles(context: Context = NeedleApp.instance): Boolean = when {
    fyi.nnx.needle.BuildConfig.PLAY && Build.VERSION.SDK_INT >= 29 -> false
    Build.VERSION.SDK_INT >= 30 -> Environment.isExternalStorageManager()
    Build.VERSION.SDK_INT <= 28 -> androidx.core.content.ContextCompat.checkSelfPermission(context, android.Manifest.permission.WRITE_EXTERNAL_STORAGE) == android.content.pm.PackageManager.PERMISSION_GRANTED
    else -> false // API 29 uses scoped storage; a raw path does not carry a write grant.
}

/**
 * Asks for "All files access" when it is missing, explaining why first; then runs `then`.
 * Returned as a function to call from a button.
 */
@Composable
fun rememberFileAccess(songIds: List<String> = emptyList()): (then: () -> Unit) -> Unit {
    val context = LocalContext.current
    var asking by remember { mutableStateOf<(() -> Unit)?>(null) }
    var pending by remember { mutableStateOf<(() -> Unit)?>(null) }
    val legacy = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val action = pending
        pending = null
        if (granted) action?.invoke() else showMessage("File changes were not allowed. You can grant storage access in app settings and try again.")
    }
    var unchanged by remember { mutableStateOf<String?>(null) }
    // The Play build: Android's own question for exactly these songs' files, one for the whole
    // batch; "Allow" lets Needle write them until it closes. Anything else writes nothing.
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
    // Why nothing was written, over the dialog that asked for the change (a line at the foot
    // of the page would be hidden behind it).
    unchanged?.let { why ->
        GlassAlertDialog(
            onDismissRequest = { unchanged = null },
            title = { Text("Nothing was changed") },
            text = { Text(why) },
            confirmButton = { TextButton(onClick = { unchanged = null }) { Text("OK") } },
        )
    }
    asking?.let { then ->
        GlassAlertDialog(
            onDismissRequest = { asking = null },
            title = { Text("Let Needle change your music files?") },
            text = {
                Text(
                    "To write tags and tidy files, Android needs to let Needle change files in your music folders. " +
                        "Needle keeps a copy of each file before it changes it, and checks the sound is the same after.",
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    asking = null
                    if (Build.VERSION.SDK_INT <= 28) {
                        pending = then
                        legacy.launch(android.Manifest.permission.WRITE_EXTERNAL_STORAGE)
                    } else if (Build.VERSION.SDK_INT >= 30) {
                        val opened = tryOpen("page in Settings for this") {
                            context.startActivity(
                                Intent(AndroidSettings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:${context.packageName}"))
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                            )
                        }
                        // Android asks in its own settings; the person taps the button again after.
                        if (opened) showMessage("Turn on Needle, then come back and try again")
                    } else {
                        showMessage("Android 10 does not allow editing these shared files by path. Open a copy with Needle to edit files in its own storage.")
                    }
                }) { Text(when {
                    Build.VERSION.SDK_INT <= 28 -> "Allow storage access"
                    Build.VERSION.SDK_INT >= 30 -> "Open settings"
                    else -> "How to edit a copy"
                }) }
            },
            dismissButton = { TextButton(onClick = { asking = null }) { Text("Not now") } },
        )
    }
    if (askAndroid) return { then ->
        scope.launch {
            val ask = withContext(Dispatchers.IO) { runCatching { androidQuestion(context, songIds) }.getOrElse { Ask.Failed } }
            when (ask) {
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
    // The website's build: the songs' files are noted before the write, as the Play build's
    // question notes them, so `refresh` scans them after it.
    return { then ->
        val write = {
            scope.launch {
                val files = withContext(Dispatchers.IO) { runCatching { core.songFiles(songIds).filter { it.isNotEmpty() } }.getOrDefault(emptyList()) }
                WrittenFiles.set(files)
                then()
            }
            Unit
        }
        if (canChangeFiles(context) || (songIds.isNotEmpty() && runCatching { core.songsArePrivate(songIds) }.getOrDefault(false))) write() else asking = write
    }
}

// ---------- Tag editor

/**
 * Changes the tags of one song or many. With many, a field shows a value only when every
 * song has it; left as it is, each song keeps its own.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun TagEditorDialog(ids: List<String>, onDone: () -> Unit) {
    var loaded by remember { mutableStateOf(false) }
    val start = remember { mutableStateMapOf<String, String>() }
    val now = remember { mutableStateMapOf<String, String>() }
    var backups by remember { mutableStateOf<List<fyi.nnx.needle.core.TagBackupInfo>>(emptyList()) }
    var identifying by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    val access = rememberFileAccess(ids)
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
    fun save() {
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
        work({ core.editTags(ids, change) }, finished = { saving = false }) { r: TagReport ->
            showMessage(if (r.failed.isEmpty()) "Saved the tags of ${count(r.saved.toInt(), "song")}" else "Saved ${r.saved}; ${r.failed.size} could not be changed")
            refresh()
            onDone()
        }
    }
    GlassAlertDialog(
        onDismissRequest = onDone,
        title = { Text(if (ids.size == 1) "Edit tags" else "Edit ${ids.size} songs") },
        text = {
            if (!loaded) {
                androidx.compose.material3.LoadingIndicator()
                return@GlassAlertDialog
            }
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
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
                        keyboardOptions = if (key == "year" || key == "track") KeyboardOptions(keyboardType = KeyboardType.Number) else KeyboardOptions.Default,
                        modifier = Modifier.remoteEscape().fillMaxWidth(),
                    )
                }
                Text(
                    "Needle keeps a copy of each file before changing it.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (ids.size == 1) {
                    TextButton(onClick = { identifying = true }) { Text("Find what it is by its sound") }
                    if (backups.isNotEmpty()) {
                        Text("Earlier versions", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(top = 8.dp))
                        backups.take(5).forEach { b ->
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Icon(Icons.Rounded.History, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(18.dp))
                                Text(
                                    DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(b.createdAt * 1000)),
                                    style = MaterialTheme.typography.bodyMedium,
                                    modifier = Modifier.weight(1f).padding(start = 8.dp),
                                )
                                TextButton(onClick = {
                                    access {
                                        work({ core.restoreTags(ids[0], b.createdAt) }) {
                                            showMessage("Put back the tags from then")
                                            refresh()
                                            onDone()
                                        }
                                    }
                                }) { Text("Put back") }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = loaded && !saving && now.keys.any(::changed), onClick = { access { save() } }) {
                Text(if (saving) "Saving…" else "Save")
            }
        },
        dismissButton = { TextButton(onClick = onDone) { Text("Cancel") } },
    )
    if (identifying) IdentifyDialog(ids[0]) { identifying = false; if (it) onDone() }
}

/** What a song is, from its sound (AcoustID); a match's names can be written into it. */
@Composable
private fun IdentifyDialog(id: String, onDone: (changed: Boolean) -> Unit) {
    var applying by remember { mutableStateOf(false) }
    var key by remember { mutableStateOf("") }
    var hasKey by remember { mutableStateOf(core.hasAcoustidKey()) }
    var matches by remember { mutableStateOf<List<SoundMatch>?>(null) }
    // Busy from the start when there is a key, so "No match found" never shows before the search.
    var busy by remember { mutableStateOf(hasKey) }
    val access = rememberFileAccess(listOf(id))
    val context = LocalContext.current
    LaunchedEffect(hasKey) {
        if (hasKey) {
            busy = true
            matches = withContext(Dispatchers.IO) { runCatching { core.identify(id) }.onFailure { showMessage(it.message ?: "Could not identify it") }.getOrDefault(emptyList()) }
            busy = false
        }
    }
    GlassAlertDialog(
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
                        OutlinedTextField(key, { key = it }, label = { Text("Application key") }, singleLine = true, modifier = Modifier.remoteEscape().fillMaxWidth())
                    }
                    busy -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                        Text("Listening…")
                    }
                    matches.isNullOrEmpty() -> Text("No match found.")
                    else -> matches!!.take(6).forEach { m ->
                        Row(
                            // Once: a second tap would write the tags again.
                            Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(enabled = !applying) {
                                access {
                                    applying = true
                                    work({ core.applyMatch(id, m) }, { applying = false }) { showMessage("Saved"); refresh(); onDone(true) }
                                }
                            }.padding(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(m.title, style = MaterialTheme.typography.bodyLarge)
                                Text(listOf(m.artist, m.album).filter { it.isNotBlank() }.joinToString(" · "), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Text("${m.score}%", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (!hasKey) TextButton(enabled = key.isNotBlank(), onClick = { runCatching { core.setAcoustidKey(key) }; hasKey = core.hasAcoustidKey() }) { Text("Save key") }
        },
        dismissButton = { TextButton(onClick = { onDone(false) }) { Text("Close") } },
    )
}

// ---------- Fix my library

/**
 * Moves files to the phone's trash, where they stay 30 days, after Android asks the person.
 * Needs the files to be in Android's media list (music in the phone's own folders is).
 */
private fun trashRequest(context: Context, paths: List<String>): android.app.PendingIntent? {
    if (Build.VERSION.SDK_INT < 30 || paths.isEmpty()) return null
    val uris = mediaUris(context, paths)
    return if (uris.isEmpty()) null else MediaStore.createTrashRequest(context.contentResolver, uris, true)
}

/** What the Play build asks Android before a tag write. */
private sealed interface Ask {
    /** No question: Needle's own copies, or only songs with no file (the core names those). */
    data object None : Ask
    data class Question(val request: android.app.PendingIntent, val paths: List<String>) : Ask
    /** The files are not in Android's media list yet (a scan of Android's own is under way). */
    data object NotListed : Ask
    data object Failed : Ask
}

/**
 * The Play build's question before a tag write: "Allow Needle to modify these audio files?" for
 * the songs' files (the core's `songFiles`; a song with no file is left out). One question for
 * the whole batch.
 */
private fun androidQuestion(context: Context, ids: List<String>): Ask {
    if (ids.isEmpty() || core.songsArePrivate(ids)) return Ask.None
    val paths = core.songFiles(ids).filter { it.isNotEmpty() }
    if (paths.isEmpty()) return Ask.None
    val uris = mediaUris(context, paths)
    if (uris.isEmpty()) return Ask.NotListed
    return Ask.Question(MediaStore.createWriteRequest(context.contentResolver, uris), paths)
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FixLibraryScreen() {
    // The Play build has no Tidy (moving files needs "All files access"), and on Android 10 and
    // 11 no Albums (writing tags needs it there).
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
    // The overview: what is wrong, card by card; a card opens its tool, shows the songs, or
    // fixes them at once.
    // Read again as the library changes; a failure is told in the page's one message.
    val health by rememberLoaded { org.json.JSONObject(libraryHealthJson()) }
    var confirmForget by remember { mutableStateOf(false) }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
        item { LargeTitle("Fix my library") }
        health?.let { h ->
            val songs = h.optInt("songs")
            if (songs > 0) item {
                HealthCards(h, onTab = { tabName = it }, onForget = { confirmForget = true })
            }
        }
        item {
            PrimaryTabRow(selectedTabIndex = tab, containerColor = MaterialTheme.colorScheme.background) {
                tabs.forEachIndexed { i, label ->
                    Tab(selected = tab == i, onClick = { tabName = label }, text = { Text(label) })
                }
            }
        }
        item {
            Box(Modifier.padding(top = 8.dp)) {
                when (tabs[tab]) {
                    "Duplicates" -> Duplicates()
                    "Covers" -> MissingCovers()
                    "Albums" -> AlbumProblems()
                    else -> Tidy()
                }
            }
        }
    }
    if (confirmForget) {
        val gone = health?.optInt("gone") ?: 0
        GlassAlertDialog(
            onDismissRequest = { confirmForget = false },
            title = { Text("Forget ${count(gone, "song")} whose file is gone?") },
            text = { Text("They leave the library. Their plays stay in your history, and nothing on the phone changes.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmForget = false
                    NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.IO) {
                        val n = runCatching { core.forgetGone() }.getOrDefault(0u)
                        NeedleApp.instance.libraryChanged()
                        showMessage("Forgot ${count(n.toInt(), "song")}.")
                    }
                }) { Text("Forget them") }
            },
            dismissButton = { TextButton(onClick = { confirmForget = false }) { Text("Cancel") } },
        )
    }
}

/** Fix my library's overview: how much is fine, then a row for each thing wrong. */
@Composable
private fun HealthCards(h: org.json.JSONObject, onTab: (String) -> Unit, onForget: () -> Unit) {
    val songs = h.optInt("songs")
    val fine = h.optInt("fine")
    val open: (Route) -> Unit = { Ui.openRoute.tryEmit(it) }
    Column {
    Column(Modifier.padding(horizontal = Edge, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(
            if (fine >= songs) "All ${count(songs, "song")} are in good shape."
            else "${fine * 100 / songs.coerceAtLeast(1)}% of your songs are in good shape. Tap a row to fix what is left.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        androidx.compose.material3.LinearProgressIndicator(progress = { fine.toFloat() / songs.coerceAtLeast(1) }, modifier = Modifier.fillMaxWidth())
    }
    // What is wrong, one plain row each (DESIGN.md: nothing is filled), a soft line between.
    class Fix(val number: Int, val label: String, val action: String, val run: () -> Unit)
    val fixes = listOf(
        Fix(h.optInt("duplicate_copies"), "extra copies of songs", "Show") { onTab("Duplicates") },
        Fix(h.optInt("albums_without_cover"), "albums without a cover", "Find covers") { onTab("Covers") },
        Fix(if (filesChangeable) h.optInt("album_issues") else 0, "albums missing a year, track numbers, or album artist", "Fix tags") { onTab("Albums") },
        Fix(h.optInt("no_genre"), "songs with no genre", "Show them") { open(Route.Rule("No genre", "not exists(genre)")) },
        Fix(h.optInt("no_artist"), "songs with no artist", "Show them") { open(Route.Rule("No artist", "not exists(artist)")) },
        Fix(h.optInt("no_album"), "songs with no album", "Show them") { open(Route.Rule("No album", "not exists(album)")) },
        Fix(h.optInt("gone"), "songs whose file is gone", "Forget them", onForget),
        Fix(h.optInt("low_quality_albums"), "albums in low quality", "Show") { open(Route.Numbers) },
    ).filter { it.number > 0 }
    Column(Modifier.padding(top = 4.dp)) {
        fixes.forEachIndexed { i, fix ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .segment(Place(i, fixes.size), groupColor(), lineStart = 80.dp)
                    .clickable(onClickLabel = fix.action, onClick = fix.run)
                    .padding(horizontal = 12.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("${fix.number}", style = MaterialTheme.typography.titleLarge, fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold, modifier = Modifier.width(56.dp))
                Text(fix.label, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                Text(fix.action, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
            }
        }
    }
}
}

/**
 * A long list a hundred at a time, with a button for the next: a big library's page opens at
 * once instead of building thousands of rows first.
 */
@Composable
private fun <T> Paged(list: List<T>, row: @Composable (T) -> Unit) {
    // Kept as the list changes (a set merged away), so the page does not fold back to the top.
    var shown by remember { mutableIntStateOf(100) }
    list.take(shown).forEach { row(it) }
    if (list.size > shown) {
        TextButton(onClick = { shown += 100 }, modifier = Modifier.padding(horizontal = Edge)) {
            Text("Show ${minOf(100, list.size - shown)} more")
        }
    }
}

@Composable
private fun Explain(text: String) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = Edge, vertical = 8.dp))
}

@Composable
private fun Loading(text: String) {
    Row(Modifier.padding(Edge), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
        Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** One block of a tool's list: plain on the page, a soft line under it (DESIGN.md: nothing is filled). */
@Composable
private fun Card(content: @Composable () -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Edge).softLine().padding(vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) { content() }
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
    LaunchedEffect(round) { sets = withContext(Dispatchers.IO) { core.duplicates() } }
    Column {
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
                    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable { keep = i }.padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Cover(song.shownCover, Modifier.size(40.dp), SmallCoverShape, seed = song.album + song.artist)
                        Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
                            Text(song.title, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text("${song.format} · ${set.paths[i].substringAfterLast('/')}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        if (i == keep) Text("Keep", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                    }
                }
                // Once: a second tap would merge songs already merged.
                FilledTonalButton(enabled = !merging, onClick = {
                    val others = set.songs.filterIndexed { i, _ -> i != keep }
                    val paths = set.paths.filterIndexed { i, _ -> i != keep }
                    merging = true
                    work({ core.mergeDuplicates(set.songs[keep].id, others.map { it.id }) }, { merging = false }) {
                        showMessage("Kept one")
                        // Gone from the list at once: it is not offered again while the rest is read.
                        sets = sets?.filterNot { it == set }
                        refresh()
                        trash = paths
                        round++
                    }
                }) { Text("Keep this one") }
            }
        }
    }
    if (trash.isNotEmpty()) {
        GlassAlertDialog(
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
    LaunchedEffect(round) { albums = withContext(Dispatchers.IO) { core.albumsWithoutCovers() } }
    Column {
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
                modifier = Modifier.padding(horizontal = Edge),
            ) { Text(if (busy) "Looking online…" else "Find ${count(list.size, "cover")} online") }
        }
        Paged(list.orEmpty()) { song ->
            Row(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Cover(null, Modifier.size(44.dp), SmallCoverShape, seed = song.album + song.artist)
                Column {
                    Text(song.album, style = MaterialTheme.typography.bodyLarge)
                    Text(song.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

@Composable
private fun AlbumProblems() {
    var problems by remember { mutableStateOf<List<AlbumProblem>?>(null) }
    var looking by remember { mutableStateOf<AlbumProblem?>(null) }
    var round by remember { mutableIntStateOf(0) }
    LaunchedEffect(round) { problems = withContext(Dispatchers.IO) { core.albumProblems() } }
    // Online lookups (Settings › Library › Look up lyrics and artists) are what lets Needle ask
    // MusicBrainz for them all at once, as on the computer.
    val online = rememberLoaded { playbackSettings().onlineMedia }.value == true
    var bulk by remember { mutableStateOf<LookUpAll?>(null) }
    bulk?.let { run ->
        BulkLookUp(run, onChange = { bulk = it }, onWritten = { bulk = null; round++ })
        return
    }
    Column {
        val list = problems
        Explain(
            when {
                list.isNullOrEmpty() -> "Albums missing a year or track numbers, or with mixed artists. MusicBrainz can fill them in."
                online -> "${count(list.size, "album")} with gaps in their tags. Look one up to match it with a release on MusicBrainz, or look them all up: Look up all keeps only sure matches for you to check. You see every change before anything is written, and Needle keeps a backup of each file."
                else -> "${count(list.size, "album")} with gaps in their tags. Turn on online lookups in Settings to match them on MusicBrainz."
            },
        )
        if (online && list != null && list.size > 1) {
            FilledTonalButton(onClick = { bulk = LookUpAll(list) }, modifier = Modifier.padding(horizontal = Edge)) { Text("Look up all") }
        }
        when {
            list == null -> Loading("Checking your albums…")
            list.isEmpty() -> Explain("Every album looks right.")
        }
        Paged(list.orEmpty()) { p ->
            Card {
                Text(p.album.ifBlank { "Unknown album" }, style = MaterialTheme.typography.titleMedium)
                Text("${p.artist} · ${count(p.songIds.size, "song")}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                p.problems.forEach { Text("• $it", style = MaterialTheme.typography.bodyMedium) }
                FilledTonalButton(onClick = { looking = p }) { Text("Look it up on MusicBrainz") }
            }
        }
    }
    looking?.let { p -> ReleaseDialog(p) { changed -> looking = null; if (changed) round++ } }
}

/** Look up all, as on the computer: the albums it goes through. */
private class LookUpAll(val albums: List<AlbumProblem>)

/**
 * Look up all: every album with gaps looked up on MusicBrainz, one after another (it takes one
 * request a second), keeping only sure matches. Its progress and Stop while it runs; then the
 * matches to tick, and Write. Nothing is written before the person says so.
 */
@Composable
private fun BulkLookUp(run: LookUpAll, onChange: (LookUpAll?) -> Unit, onWritten: () -> Unit) {
    var done by remember(run) { mutableIntStateOf(0) }
    var failed by remember(run) { mutableIntStateOf(0) }
    var finished by remember(run) { mutableStateOf(false) }
    var stopping by remember(run) { mutableStateOf(false) }
    var writing by remember(run) { mutableStateOf(false) }
    val found = remember(run) { androidx.compose.runtime.mutableStateListOf<Pair<AlbumProblem, fyi.nnx.needle.core.SureMatch>>() }
    // The matches the person unticked, by their release.
    val unticked = remember(run) { androidx.compose.runtime.mutableStateMapOf<String, Boolean>() }
    val total = run.albums.size
    // Stop, Back, or leaving the page ends it between two albums.
    LaunchedEffect(run) {
        for ((i, album) in run.albums.withIndex()) {
            if (stopping) break
            val result = withContext(Dispatchers.IO) {
                runCatching { core.lookUpSureMatch(album.album, album.artist, album.songIds, i == 0) }
            }
            result.getOrNull()?.let { found += album to it }
            if (result.isFailure) failed++
            done = i + 1
        }
        finished = true
    }
    androidx.activity.compose.BackHandler { stopping = true; onChange(null) }
    val chosen = found.filter { unticked[it.second.release.id] != true }
    val access = rememberFileAccess(chosen.flatMap { it.second.songIds })
    val matches = if (found.size == 1) "1 sure match" else "${found.size} sure matches"
    Column {
        Row(
            Modifier.padding(horizontal = Edge, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = { stopping = true; onChange(null) }) { Text("Back to the list") }
            if (!finished) {
                androidx.compose.material3.OutlinedButton(enabled = !stopping, onClick = { stopping = true }) { Text(if (stopping) "Stopping…" else "Stop") }
            } else {
                Button(enabled = chosen.isNotEmpty() && !writing, onClick = {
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
        }
        if (!finished) {
            androidx.compose.material3.LinearProgressIndicator(
                progress = { done.toFloat() / total.coerceAtLeast(1) },
                modifier = Modifier.fillMaxWidth().padding(horizontal = Edge),
            )
        }
        Explain(
            if (finished) "Looked up $done of $total: $matches. Untick any you do not want, then write them; Needle keeps a backup of each file."
            else "Looking up $done of $total on MusicBrainz (about a second or two each): $matches so far. You can write them once it ends, or stop it.",
        )
        if (failed > 0) Explain("${count(failed, "album")} could not be looked up (no connection, or MusicBrainz was busy).")
        found.forEachIndexed { i, (album, match) ->
            val release = match.release
            val ticked = unticked[release.id] != true
            val about = listOfNotNull(
                release.title, release.artist.ifBlank { null }, release.year.takeIf { it > 0u }?.toString(), release.country.ifBlank { null },
            ).joinToString(" · ")
            val changes = match.changes.toInt()
            Row(
                Modifier
                    .fillMaxWidth()
                    .toggleable(ticked, enabled = finished && !writing, role = androidx.compose.ui.semantics.Role.Checkbox) { unticked[release.id] = !it }
                    .padding(horizontal = Edge)
                    .then(if (i < found.lastIndex) Modifier.softLine() else Modifier)
                    .padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                androidx.compose.material3.Checkbox(ticked, onCheckedChange = null, enabled = finished && !writing)
                Column(Modifier.weight(1f)) {
                    Text(album.album.ifBlank { "Unknown album" }, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        "${album.artist} · $about · $changes ${if (changes == 1) "song changes" else "songs change"}",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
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
    GlassAlertDialog(
        onDismissRequest = { onDone(false) },
        title = { Text(album.album) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                val list = choices
                when {
                    list == null -> Loading("Asking MusicBrainz…")
                    list.isEmpty() -> Text("MusicBrainz knows no album by that name.")
                }
                list.orEmpty().forEach { r ->
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(enabled = !applying) {
                            access {
                                applying = true
                                work({ core.applyRelease(r.id) }, { applying = false }) { report ->
                                    showMessage(if (report.failed.isEmpty()) "Tagged ${count(report.saved.toInt(), "song")}" else "Tagged ${report.saved}; ${report.failed.size} could not be changed")
                                    refresh()
                                    onDone(true)
                                }
                            }
                        }.padding(8.dp),
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(r.title, style = MaterialTheme.typography.bodyLarge)
                            Text(
                                listOf(r.artist, r.year.takeIf { it > 0u }?.toString(), r.country, r.format).filter { !it.isNullOrBlank() }.joinToString(" · "),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Text("${r.matched}/${album.songIds.size}", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = { onDone(false) }) { Text("Close") } },
    )
}

@Composable
private fun Tidy() {
    val patterns = remember { core.tidyPatterns() }
    var pattern by rememberSaveable { mutableStateOf(patterns.first()) }
    var busy by remember { mutableStateOf(false) }
    var canUndo by remember { mutableStateOf(core.canUndoTidy()) }
    var failures by remember { mutableStateOf<List<fyi.nnx.needle.core.FileFailure>>(emptyList()) }
    var round by remember { mutableIntStateOf(0) }
    val access = rememberFileAccess()
    val plannedLoad = rememberLoaded(pattern, round) { planTidy(pattern) }
    val planned by plannedLoad
    val plan = planned
    Column {
        Explain("Puts files in folders by artist and album, inside your music folders. It can be undone.")
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(patterns) { p -> FilterChip(selected = p == pattern, onClick = { pattern = p }, label = { Text(p.replace("{", "").replace("}", "")) }) }
        }
        val p = plan
        if (plannedLoad.loading) Loading("Working it out…") else if (p != null) Card {
            Text(if (p.moves == 0u) "Everything is where it should be." else "${count(p.moves.toInt(), "file")} to move", style = MaterialTheme.typography.titleMedium)
            Text("${p.inPlace} already in place${if (p.skipped > 0u) ", ${p.skipped} left alone" else ""}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            p.examples.forEach { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis) }
            if (p.moves > 0u) Button(enabled = !busy, onClick = {
                access {
                    busy = true
                    // Moved files are new files to Android ("pending" until scanned): the music
                    // folders are scanned after (`refresh`), as the moves' paths are the core's.
                    work({ WrittenFiles.set(runCatching { core.folders() }.getOrDefault(emptyList())); core.tidy() }, finished = { busy = false; canUndo = core.canUndoTidy() }) { result ->
                        failures = result.failures
                        showMessage("Moved ${count(result.moved.toInt(), "file")}${if (result.failures.isEmpty()) "" else "; ${result.failures.size} files could not be moved"}")
                        canUndo = core.canUndoTidy()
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
        }, modifier = Modifier.padding(horizontal = 8.dp)) { Text("Undo the last tidy") }
    }
}

// ---------- Import

/** Brings in plays, stars, and playlists from other players and services. */
@Composable
fun ImportScreen() {
    val context = LocalContext.current
    var busy by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<String?>(null) }
    var history by remember { mutableStateOf<String?>(null) }
    fun run(kind: String, uri: Uri?) {
        uri ?: return
        busy = true
        work({ withPickedFile(context, uri) { core.importFile(kind, it) } }, finished = { busy = false }) { result = it; refresh() }
    }
    val itunes = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { run("itunes", it) }
    val spotify = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { run("spotify", it) }
    val playlist = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { run("playlist", it) }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
        item { LargeTitle("Import") }
        item { Explain("Bring in your plays, stars, and playlists from another player. Songs are matched to the music you already have.") }
        item {
            ImportCard(Icons.Rounded.LibraryMusic, "iTunes, Apple Music, or MusicBee", "Their library XML file: plays, stars, and playlists") { tryOpen("file picker") { itunes.launch(arrayOf("*/*")) } }
            ImportCard(Icons.Rounded.Album, "Spotify", "Your data download from Spotify (the zip): plays and playlists") { tryOpen("file picker") { spotify.launch(arrayOf("*/*")) } }
            ImportCard(Icons.Rounded.PlaylistPlay, "A playlist file", "An .m3u or .m3u8 playlist") { tryOpen("file picker") { playlist.launch(arrayOf("*/*")) } }
            ImportCard(Icons.Rounded.History, "Last.fm or ListenBrainz", "Your listening history, by your user name") { history = "listenbrainz" }
        }
        if (busy) item { Loading("Bringing it in…") }
        result?.let { item { Card { Text(it, style = MaterialTheme.typography.bodyLarge) } } }
    }
    history?.let { first ->
        var service by remember { mutableStateOf(first) }
        var user by remember { mutableStateOf("") }
        var key by remember { mutableStateOf("") }
        GlassAlertDialog(
            onDismissRequest = { history = null },
            title = { Text("Listening history") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(service == "listenbrainz", { service = "listenbrainz" }, label = { Text("ListenBrainz") })
                        FilterChip(service == "lastfm", { service = "lastfm" }, label = { Text("Last.fm") })
                    }
                    OutlinedTextField(user, { user = it }, label = { Text("User name") }, singleLine = true, modifier = Modifier.remoteEscape().fillMaxWidth())
                    if (service == "lastfm") OutlinedTextField(key, { key = it }, label = { Text("Last.fm API key") }, supportingText = { Text("From last.fm/api") }, singleLine = true, modifier = Modifier.remoteEscape().fillMaxWidth())
                }
            },
            confirmButton = {
                TextButton(enabled = user.isNotBlank() && (service != "lastfm" || key.isNotBlank()), onClick = {
                    history = null
                    busy = true
                    work({ core.importHistory(service, user.trim(), key.trim()) }, finished = { busy = false }) { result = it; refresh() }
                }) { Text("Bring it in") }
            },
            dismissButton = { TextButton(onClick = { history = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun ImportCard(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, detail: String, onClick: () -> Unit) {
    Row(
        // A plain row with a soft line under it from where its words start (DESIGN.md › Rows).
        Modifier.fillMaxWidth().padding(horizontal = 8.dp).softLine(start = 72.dp).clip(RowShape).clickable(onClick = onClick).padding(horizontal = 12.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        ShapedIcon(icon, 44)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

// ---------- Theme editor

/** The colours a theme can change, as on desktop, with names people know. */
val ThemeSlots = listOf(
    "page" to "Page",
    "sidebar" to "Bars",
    "card" to "Cards",
    "card_hover" to "Raised cards",
    "text" to "Text",
    "text_muted" to "Quiet text",
    "accent" to "Accent",
    "accent_text" to "Text on the accent",
    "border" to "Lines",
    "border_soft" to "Soft lines",
    "danger" to "Warnings",
)

private fun hexOf(color: Color) = "#%06X".format(color.toArgb() and 0xFFFFFF)
private fun colorOf(hex: String?): Color? = hex?.removePrefix("#")?.takeIf { it.length == 6 }?.toLongOrNull(16)?.let { Color(0xFF000000 or it) }

/** Makes or changes a theme of your own; it is saved as a theme file, as on desktop. */
@Composable
fun ThemeEditorScreen(id: String?, back: () -> Unit) {
    val existing = remember(id) { id?.let { i -> core.themes().firstOrNull { it.id == i } } }
    var name by remember { mutableStateOf(existing?.name ?: "My theme") }
    var base by remember { mutableStateOf(existing?.base ?: "dark") }
    val colors = remember { mutableStateMapOf<String, String>().apply { existing?.colors?.let { putAll(it) } } }
    var picking by remember { mutableStateOf<String?>(null) }
    var saving by remember { mutableStateOf(false) }
    val scheme = MaterialTheme.colorScheme
    // Export…: the theme's file, saved where the person picks (to send to a friend, or to add on
    // another device with Add a theme file).
    val context = LocalContext.current
    var exporting by remember { mutableStateOf<fyi.nnx.needle.core.ThemeExport?>(null) }
    val saveFile = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/toml")) { uri ->
        val file = exporting
        exporting = null
        if (uri == null || file == null) return@rememberLauncherForActivityResult
        work({ context.contentResolver.openOutputStream(uri)?.use { it.write(file.text.toByteArray()) } ?: error("Could not save the theme") }) {
            showMessage("Saved ${file.fileName}. Send it to a friend, or add it on another device with Add a theme file.")
        }
    }
    val defaults = mapOf(
        "page" to scheme.background, "sidebar" to scheme.surfaceContainerLow, "card" to scheme.surfaceContainer,
        "card_hover" to scheme.surfaceContainerHigh, "text" to scheme.onSurface, "text_muted" to scheme.onSurfaceVariant,
        "accent" to scheme.primary, "accent_text" to scheme.onPrimary, "border" to scheme.outline,
        "border_soft" to scheme.outlineVariant, "danger" to scheme.error,
    )
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
        item { LargeTitle(if (existing == null) "New theme" else "Edit theme") }
        item {
            Column(Modifier.padding(horizontal = Edge), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true, modifier = Modifier.remoteEscape().fillMaxWidth())
                Text("Starts from", style = MaterialTheme.typography.titleSmall)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("dark" to "Night", "midnight" to "Midnight", "light" to "Day").forEach { (b, label) ->
                        FilterChip(base == b, { base = b }, label = { Text(label) })
                    }
                }
                Text("Colors", style = MaterialTheme.typography.titleSmall)
            }
        }
        items(ThemeSlots) { (slot, label) ->
            val color = colorOf(colors[slot])
            Row(
                Modifier.fillMaxWidth().clickable { picking = slot }.padding(horizontal = Edge, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Box(
                    Modifier.size(36.dp).clip(CircleShape).background(color ?: defaults[slot] ?: Color.Gray)
                        .border(1.dp, MaterialTheme.colorScheme.outlineVariant, CircleShape),
                )
                Column(Modifier.weight(1f)) {
                    Text(label, style = MaterialTheme.typography.bodyLarge)
                    Text(colors[slot] ?: "As the look it starts from", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (color != null) TextButton(onClick = { colors.remove(slot) }, modifier = Modifier.semantics { contentDescription = "Reset $label" }) { Text("Reset") }
            }
        }
        item {
            Row(Modifier.padding(Edge), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                // Once: a second tap would make a second theme and go back two pages.
                Button(enabled = !saving, onClick = {
                    saving = true
                    work({ core.saveTheme(id?.takeUnless { existing?.readOnly == true }, name, base, colors.toMap()) }, { saving = false }) { saved ->
                        NeedleApp.instance.themeVersion.value++
                        NeedleApp.instance.updateApp { it.copy(theme = saved) }
                        showMessage("Saved $name")
                        back()
                    }
                }) { Text("Save and use it") }
                if (existing != null && !existing.readOnly) TextButton(enabled = !saving, onClick = {
                    work({ core.exportTheme(existing.id) }) { file ->
                        exporting = file
                        tryOpen("file picker") { saveFile.launch(file.fileName) }
                    }
                }) { Text("Export…") }
                if (existing != null && !existing.readOnly) TextButton(enabled = !saving, onClick = {
                    saving = true
                    work({ core.deleteTheme(existing.id) }, { saving = false }) {
                        NeedleApp.instance.themeVersion.value++
                        NeedleApp.instance.updateApp { it.copy(theme = "night") }
                        showMessage("Deleted ${existing.name}")
                        back()
                    }
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            }
        }
    }
    picking?.let { slot ->
        ColorDialog(colorOf(colors[slot]) ?: defaults[slot] ?: Color.Gray, { picking = null }) { colors[slot] = hexOf(it); picking = null }
    }
}

/** A colour, chosen by hue, colourfulness, and lightness, or typed as #rrggbb. */
@Composable
private fun ColorDialog(start: Color, onDismiss: () -> Unit, onPick: (Color) -> Unit) {
    val hsl = remember {
        FloatArray(3).also { androidx.core.graphics.ColorUtils.colorToHSL(start.toArgb(), it) }
    }
    var h by remember { mutableStateOf(hsl[0]) }
    var s by remember { mutableStateOf(hsl[1]) }
    var l by remember { mutableStateOf(hsl[2]) }
    // A typed colour is kept as typed: through hue, colourfulness, and lightness it can come
    // back a digit off. Moving a slider makes the colour the sliders' again.
    var exact by remember { mutableStateOf<Color?>(null) }
    val color = exact ?: Color.hsl(h, s, l)
    // The box keeps what is typed in it; only a slider writes the colour's hex into it.
    var typed by remember { mutableStateOf(hexOf(color)) }
    fun slid() {
        exact = null
        typed = hexOf(Color.hsl(h, s, l))
    }
    GlassAlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Color") },
        text = {
            // Scrolled where the window is short (a phone on its side), so the hex box stays in reach.
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.fillMaxWidth().heightIn(min = 56.dp).clip(RoundedCornerShape(16.dp)).background(color))
                Text("Hue"); Slider(h, { h = it; slid() }, valueRange = 0f..359f, modifier = Modifier.named("Hue"))
                Text("Colorfulness"); Slider(s, { s = it; slid() }, modifier = Modifier.named("Colorfulness"))
                Text("Lightness"); Slider(l, { l = it; slid() }, modifier = Modifier.named("Lightness"))
                OutlinedTextField(typed, { t ->
                    typed = t
                    colorOf(t.trim())?.let { c ->
                        exact = c
                        val out = FloatArray(3)
                        androidx.core.graphics.ColorUtils.colorToHSL(c.toArgb(), out)
                        h = out[0]; s = out[1]; l = out[2]
                    }
                }, singleLine = true, label = { Text("Hex") }, modifier = Modifier.remoteEscape().fillMaxWidth())
            }
        },
        confirmButton = { TextButton(onClick = { onPick(color) }) { Text("Use it") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

// ---------- Speakers

/** Where the music plays: this phone, one speaker, or several at once, each lined up in time. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SpeakersSheet(context: Context) {
    var all by remember { mutableStateOf<List<Output>?>(null) }
    val chosen = remember { mutableStateMapOf<String, Boolean>() }
    val delays = remember { mutableStateMapOf<String, Int>() }
    var phone by remember { mutableStateOf(true) }
    // The group playing now, as it was when the sheet opened: its members' timing moves while it
    // plays (Speaker timing, as on the Mac), each slider at once.
    var members by remember { mutableStateOf<List<fyi.nnx.needle.core.GroupMember>>(emptyList()) }
    val live = remember { mutableStateMapOf<String, Int>() }
    var before by remember { mutableStateOf<Pair<Set<String>, Boolean>?>(null) }
    LaunchedEffect(Unit) {
        // Finding speakers needs the phone to listen to the network's announcements.
        // A TV box on a cable may have no Wi-Fi at all: then the network is heard without it.
        val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        val lock = wifi?.createMulticastLock("needle-speakers")?.apply { setReferenceCounted(false); acquire() }
        try {
            val found = withContext(Dispatchers.IO) { runCatching { core.speakers() }.getOrNull() }
            if (found != null) {
                found.chosen.forEach { chosen[it] = true }
                delays.putAll(found.delays)
                phone = found.thisPhone
                before = found.chosen.toSet() to found.thisPhone
                members = withContext(Dispatchers.IO) { runCatching { core.groupMembers() }.getOrDefault(emptyList()) }
                members.forEach { live[it.key] = it.delay }
                all = found.all
            } else all = emptyList()
        } finally {
            lock?.release()
        }
    }
    // The same speakers as when the sheet opened: their timing is set already, live.
    val unchanged = before == (chosen.filterValues { it }.keys.toSet() to phone)
    val timing = unchanged && members.size > 1
    fun apply() {
        if (timing) {
            Ui.sheet.value = null
            return
        }
        // Only speakers found now: one not on the network has no row to turn it off by.
        val found = all.orEmpty().map { it.id }.toSet()
        val ids = chosen.filterValues { it }.keys.filter { it in found }
        val group = ids.size + (if (phone) 1 else 0) > 1
        // On the app's scope: the sheet's own goes as the sheet closes, on the next line.
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching { core.setSpeakers(ids, phone || ids.isEmpty(), if (group) delays.toMap() else emptyMap()) }
                .onFailure { showMessage(it.message ?: "Could not play there") }
        }
        showMessage(
            when {
                ids.isEmpty() -> "Playing on this phone"
                group -> "Playing on ${ids.size + (if (phone) 1 else 0)} at once"
                else -> "Playing on ${all?.firstOrNull { it.id == ids[0] }?.name ?: "the speaker"}"
            },
        )
        Ui.sheet.value = null
    }
    GlassSheet(onDismissRequest = { Ui.sheet.value = null }) {
        // Scrolled where it does not fit (many speakers, a short window), so Done stays in reach.
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 16.dp)) {
            Text("Play on", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = Edge, vertical = 8.dp))
            Text("Choose one, or several to play on all at once.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = Edge))
            // The song playing now cannot go to Needle's speakers (an Apple Music song): it says
            // so once, here; the next song that can, can.
            restNote(Tool.Speakers)?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = Edge, vertical = 6.dp)) }
            // Not before the speakers in use are known: Done would put them all back to the phone.
            SpeakerRow(Icons.Rounded.PhoneAndroid, "This phone", null, phone, enabled = all != null) { phone = it }
            val list = all
            if (list == null) Loading("Looking for speakers on your network…")
            list.orEmpty().forEach { o ->
                SpeakerRow(if (o.kind == "Chromecast") Icons.Rounded.Cast else Icons.Rounded.Speaker, o.name, o.kind, chosen[o.id] == true) { chosen[o.id] = it }
            }
            if (list != null && list.isEmpty()) Explain("No speakers found. Chromecast, DLNA, and AirPlay speakers on the same Wi-Fi show here.")
            val playing = chosen.filterValues { it }.keys.toList() + (if (phone) listOf("") else emptyList())
            // Each part opens under the speakers and the sheet grows with it (a Reveal), not in one frame.
            Reveal(timing) {
                HorizontalDivider(Modifier.padding(vertical = 8.dp))
                Text("Speaker timing", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(horizontal = Edge))
                Explain("Move a late or early speaker's slider.")
                members.forEach { member ->
                    // The core names the group's own player after a computer.
                    val label = if (member.key.isEmpty()) "This phone" else member.name
                    val ms = live[member.key] ?: 0
                    Column(Modifier.padding(horizontal = Edge)) {
                        Row { Text(label, Modifier.weight(1f)); Text("${if (ms > 0) "+" else ""}$ms ms", color = MaterialTheme.colorScheme.primary) }
                        Slider(
                            ms.toFloat(),
                            { live[member.key] = (it / 10).roundToInt() * 10 },
                            valueRange = -1000f..1000f,
                            onValueChangeFinished = {
                                val set = live[member.key] ?: 0
                                NeedleApp.instance.scope.launch(Dispatchers.IO) {
                                    runCatching { core.setSpeakerDelay(member.key, set) }.onFailure { showMessage(it.message ?: "Could not move it") }
                                }
                            },
                            modifier = Modifier.named("$label timing", "$ms ms"),
                        )
                    }
                }
            }
            // The speakers as they were while two or more played, so the part keeps its rows as it closes.
            val lastLined = remember { arrayOf(playing) }
            if (playing.size > 1) lastLined[0] = playing
            val lined = if (playing.size > 1) playing else lastLined[0]
            Reveal(!timing && playing.size > 1) {
                HorizontalDivider(Modifier.padding(vertical = 8.dp))
                Text("Line them up", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(horizontal = Edge))
                Explain("Hold back any that plays early, until they sound as one.")
                lined.forEach { id ->
                    val label = if (id.isEmpty()) "This phone" else list?.firstOrNull { it.id == id }?.name ?: "Speaker"
                    val ms = delays[id] ?: 0
                    Column(Modifier.padding(horizontal = Edge)) {
                        Row { Text(label, Modifier.weight(1f)); Text("$ms ms", color = MaterialTheme.colorScheme.primary) }
                        Slider(ms.toFloat(), { delays[id] = (it / 10).toInt() * 10 }, valueRange = 0f..1000f, modifier = Modifier.named("$label delay", "$ms ms"))
                    }
                }
            }
            Button(onClick = ::apply, enabled = all != null, modifier = Modifier.padding(horizontal = Edge, vertical = 8.dp).fillMaxWidth()) { Text("Done") }
        }
    }
}

@Composable
private fun SpeakerRow(icon: androidx.compose.ui.graphics.vector.ImageVector, name: String, kind: String?, on: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().toggleable(on, enabled = enabled, role = Role.Checkbox, onValueChange = onChange).padding(horizontal = Edge, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Icon(icon, contentDescription = null, tint = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.bodyLarge)
            if (kind != null) Text(kind, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Checkbox(on, onCheckedChange = null, enabled = enabled)
    }
}
