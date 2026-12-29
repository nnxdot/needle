package fyi.nnx.needle.ui

import androidx.compose.material.icons.rounded.Dns
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.RemoveCircleOutline
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import kotlinx.coroutines.launch
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.QueuePlayNext
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.lifecycle.repeatOnLifecycle
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.Modifier
import androidx.compose.material.icons.rounded.Add
import androidx.compose.ui.draw.alpha
import androidx.compose.foundation.layout.offset
import androidx.compose.ui.unit.sp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.Needle
import fyi.nnx.needle.core.Song
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File

val core: Needle get() = NeedleApp.instance.core

/** Covers, as in Apple Music: small corners, so the picture stays the picture. */
val CoverShape = RoundedCornerShape(8.dp)
val SmallCoverShape = RoundedCornerShape(6.dp)

/** Space from the screen edge to content. */
val Edge = 20.dp

/** The last answers pages loaded, a few of them, for a page that comes back (see [rememberLoaded]). */
private object Loads {
    /** Each answer with the library's version it was read at. */
    private val kept = object : LinkedHashMap<List<Any?>, Pair<Int, fyi.nnx.needle.LoadResult<*>>>(32, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<List<Any?>, Pair<Int, fyi.nnx.needle.LoadResult<*>>>?) = size > 32
    }
    @Synchronized fun get(key: List<Any?>, version: Int) = kept[key]?.takeIf { it.first == version }?.second
    @Synchronized fun put(key: List<Any?>, version: Int, value: fyi.nnx.needle.LoadResult<*>) {
        // Answers from an older library are never used again: they go, and their memory with them.
        kept.values.removeAll { it.first < version }
        kept[key] = version to value
    }
}

class LoadedState<T> internal constructor(private val result: fyi.nnx.needle.LoadResult<T>) : State<T?> {
    override val value: T? get() = (result as? fyi.nnx.needle.LoadResult.Ready)?.data
    val loading: Boolean get() = result is fyi.nnx.needle.LoadResult.Loading
    val failed: Boolean get() = result is fyi.nnx.needle.LoadResult.Failed
}

/** The loads that failed on what shows now, told as one message (see [LoadErrorBar]). */
object LoadErrors {
    class Failure(val message: String, val retry: () -> Unit)

    val list = androidx.compose.runtime.mutableStateListOf<Failure>()

    /** Tries each failed load again. */
    fun retry() = list.toList().forEach { it.retry() }
}

/** Loading, a completed value (including empty/null), and failure remain distinct. */
@Composable
fun <T> rememberLoaded(
    vararg keys: Any?,
    cache: Boolean = true,
    changes: kotlinx.coroutines.flow.StateFlow<Int> = NeedleApp.instance.libraryVersion,
    load: Needle.() -> T,
): LoadedState<T> {
    val version by changes.collectAsState()
    var attempt by remember(*keys) { mutableStateOf(0) }
    // A change in the library (a heart, a scan) reloads quietly: what shows stays until the new
    // answer comes. New keys (another album, another song) are other data, so they show loading.
    val wanted = keys.toList()
    // What this load gave last time (the same call in the code, the same keys): a page that
    // comes back (Back) shows it at once and reads it again quietly, so its rows are there
    // to scroll back to where they were, rather than placeholders.
    val cacheKey = listOf<Any?>(load::class.java.name) + wanted
    // Only from the library as it is now: after any change (a rename, a delete) it is read anew.
    // Not for a tile's small answer (an artist's photo), of which a grid has dozens: they
    // would push out the page's own list, which is what Back needs.
    val seed = remember(cacheKey) { if (cache) Loads.get(cacheKey, version) else null }
    val shown = remember { arrayOfNulls<List<Any?>>(1).also { if (seed != null) it[0] = wanted } }
    @Suppress("UNCHECKED_CAST")
    val result by produceState<fyi.nnx.needle.LoadResult<T>>(
        (seed as fyi.nnx.needle.LoadResult<T>?) ?: fyi.nnx.needle.LoadResult.Loading, version, attempt, *keys,
    ) {
        if (shown[0] != wanted || value !is fyi.nnx.needle.LoadResult.Ready) {
            value = (if (cache) Loads.get(cacheKey, version) as fyi.nnx.needle.LoadResult<T>? else null) ?: fyi.nnx.needle.LoadResult.Loading
        }
        shown[0] = wanted
        val asked = version
        value = withContext(Dispatchers.IO) { fyi.nnx.needle.loadAttempt { core.load() } }
        if (cache && value is fyi.nnx.needle.LoadResult.Ready) Loads.put(cacheKey, asked, value)
    }
    val failure = result as? fyi.nnx.needle.LoadResult.Failed
    // A failed load is told in one message inside the page, above the dock (Root.kt), however many
    // loads on the page failed: never a window over the dock, never several stacked.
    if (failure != null) {
        androidx.compose.runtime.DisposableEffect(failure) {
            val told = LoadErrors.Failure(failure.error.message ?: "Could not load this page") { attempt++ }
            LoadErrors.list += told
            onDispose { LoadErrors.list -= told }
        }
    }
    return remember(result) { LoadedState(result) }
}

/** A cover's place: a file on the phone, or a link (covers from Needle on a computer). */
fun fileUri(path: String?): Uri? = path?.let {
    if (it.startsWith("http://") || it.startsWith("https://")) Uri.parse(it) else Uri.fromFile(File(it))
}

/**
 * Puts songs next, or at the end of what is to play, and says so. Off the main thread: the core
 * looks each song up, which for a long playlist takes a moment. `ids` is read there too.
 */
/**
 * Plays a Needle playlist (from `start`; `shuffle`: in a random order) by the core, off the main
 * thread: an account playlist whose songs wait is read first (up to a minute; "Loading <name>…"
 * shows when it takes a moment). An error is the core's plain line.
 */
fun playPlaylist(id: String, name: String? = null, shuffle: Boolean = false, start: Int = 0, then: () -> Unit = {}) {
    startedFrom.value = null
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        val slow = launch { kotlinx.coroutines.delay(700); showMessage(if (name != null) "Loading $name…" else "Loading songs…") }
        val played = runCatching { core.playPlaylist(id, start.coerceAtLeast(0).toUInt(), shuffle) }
        slow.cancel()
        played.onSuccess { n ->
            if (n == 0u) showMessage("Nothing to play yet") else { NeedleApp.instance.openPlayer.tryEmit(Unit); then() }
        }.onFailure { showMessage(it.message ?: "Could not play this playlist") }
    }
}

/** "Play next" or "Add to queue" for a whole Needle playlist by the core (a waiting one is read first). */
fun queuePlaylist(id: String, next: Boolean) {
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { core.queuePlaylist(id, next) }
            .onSuccess { n -> showMessage(if (n == 0u) "Nothing to add yet" else if (next) "Plays next" else "Added to the queue") }
            .onFailure { showMessage(it.message ?: "Could not add them") }
    }
}

fun addToQueue(next: Boolean, ids: () -> List<String>) {
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching {
            val list = ids()
            if (next) core.playNext(list) else core.enqueue(list)
        }
            .onSuccess { showMessage(if (next) "Plays next" else "Added to the queue") }
            .onFailure { showMessage(it.message ?: "Could not add them") }
    }
}

/** Needle may read the music files (Android 13 and newer ask for music alone; older, for files). */
fun hasMusicAccess(context: android.content.Context): Boolean {
    if (android.os.Build.VERSION.SDK_INT >= 30 && android.os.Environment.isExternalStorageManager()) return true
    val permission = if (android.os.Build.VERSION.SDK_INT >= 33) android.Manifest.permission.READ_MEDIA_AUDIO else android.Manifest.permission.READ_EXTERNAL_STORAGE
    return androidx.core.content.ContextCompat.checkSelfPermission(context, permission) == android.content.pm.PackageManager.PERMISSION_GRANTED
}

/**
 * Whether Needle may see the pictures beside the songs (an album folder's cover.jpg). Android 12
 * and older give that with music; Android 13 and newer ask about pictures on their own.
 */
fun hasCoverAccess(context: android.content.Context): Boolean {
    if (android.os.Build.VERSION.SDK_INT < 33) return true
    if (android.os.Environment.isExternalStorageManager()) return true
    // Pictures, and videos for moving covers (cover.mp4): Android asks about both at once.
    return coverPermissions.all {
        androidx.core.content.ContextCompat.checkSelfPermission(context, it) == android.content.pm.PackageManager.PERMISSION_GRANTED
    }
}

/**
 * The Play build on Android 13 and newer: no pictures or videos beside the songs (it has no
 * picture and video permissions), so nothing promises them (a cover.jpg, a cover.mp4, an
 * artist's picture in the music folder). Android 8 to 12 read them with the music.
 */
val folderPicturesHidden: Boolean get() = fyi.nnx.needle.BuildConfig.PLAY && android.os.Build.VERSION.SDK_INT >= 33

/** What Android 13 and newer ask about for covers beside the songs: pictures and videos. */
private val coverPermissions = arrayOf(android.Manifest.permission.READ_MEDIA_IMAGES, android.Manifest.permission.READ_MEDIA_VIDEO)

/**
 * Settings › Library, on Android 13 and newer until it is allowed: a way to let Needle see the
 * covers kept beside the songs. Albums whose cover is only such a picture show none without it.
 */
@Composable
fun FolderCoversAccess(modifier: Modifier = Modifier) {
    if (android.os.Build.VERSION.SDK_INT < 33) return
    // The Play build does not ask for pictures and videos (they are not in its manifest).
    if (fyi.nnx.needle.BuildConfig.PLAY) return
    val context = androidx.compose.ui.platform.LocalContext.current
    var allowed by remember { mutableStateOf(hasCoverAccess(context)) }
    // Checked again when Needle comes back (from Android's Settings): the folders are read
    // again then, so the covers show without a restart.
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            val now = hasCoverAccess(context)
            if (now && !allowed) runCatching { core.rescan() }
            allowed = now
        }
    }
    var askedAt by remember { androidx.compose.runtime.mutableLongStateOf(0L) }
    val ask = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions()) { _ ->
        allowed = hasCoverAccess(context)
        if (allowed) runCatching { core.rescan() }
        // An answer at once: Android no longer shows its question, so its Settings page opens.
        else if (android.os.SystemClock.uptimeMillis() - askedAt < 500) tryOpen("page in Settings for Needle") {
            context.startActivity(
                android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.parse("package:${context.packageName}"))
                    .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
    if (allowed) return
    Column(
        modifier.fillMaxWidth().clip(CoverShape).background(MaterialTheme.colorScheme.secondaryContainer).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text("Covers beside your songs", style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSecondaryContainer)
        Text(
            "Some albums keep their cover in their folder: a picture (cover.jpg) or a short video that moves (cover.mp4). Android asks about pictures and videos apart from music, so Needle needs your yes to show them. It reads only the covers in your music folders.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
        androidx.compose.material3.Button(onClick = {
            askedAt = android.os.SystemClock.uptimeMillis()
            ask.launch(coverPermissions)
        }) { Text("Allow") }
    }
}

/**
 * Said where the library is empty because Needle may not read music: Android's question again,
 * or (asked too often already, when Android no longer asks) its page for Needle in Settings.
 */
@Composable
fun MusicAccessNotice(modifier: Modifier = Modifier) {
    val context = androidx.compose.ui.platform.LocalContext.current
    // Checked again each time Needle comes back to the screen (from Settings, say).
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    var allowed by remember { mutableStateOf(hasMusicAccess(context)) }
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            val now = hasMusicAccess(context)
            // Allowed in Android's own Settings: the folders are read now, not at the next start.
            if (now && !allowed) runCatching { core.rescan() }
            allowed = now
        }
    }
    // When Android was asked: an answer at once means it no longer shows its question (asked
    // too often), and only then does its Settings page open. A plain "Don't allow" is left be.
    var askedAt by remember { androidx.compose.runtime.mutableLongStateOf(0L) }
    val ask = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { granted ->
        allowed = granted
        if (granted) runCatching { core.rescan() }
        else if (android.os.SystemClock.uptimeMillis() - askedAt < 500) tryOpen("page in Settings for Needle") {
            context.startActivity(
                android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.parse("package:${context.packageName}"))
                    .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
    if (allowed) return
    Column(
        modifier.fillMaxWidth().clip(CoverShape).background(MaterialTheme.colorScheme.errorContainer).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text("Needle may not read your music", style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onErrorContainer)
        Text(
            "Android asks first. Without it, the music folders look empty.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onErrorContainer,
        )
        androidx.compose.material3.Button(onClick = {
            askedAt = android.os.SystemClock.uptimeMillis()
            ask.launch(if (android.os.Build.VERSION.SDK_INT >= 33) android.Manifest.permission.READ_MEDIA_AUDIO else android.Manifest.permission.READ_EXTERNAL_STORAGE)
        }) { Text("Allow") }
    }
}

/**
 * Writes to the library off the main thread (a scan writing at the same time holds it a
 * moment, and the page would freeze), then reports back on the main thread: `done` with the
 * answer, or `failed`; the lists are read again either way.
 */
fun <T> libraryWrite(
    work: () -> T,
    failed: (Throwable) -> Unit = { showMessage(it.message ?: "That did not work") },
    done: (T) -> Unit = {},
) = writeAndRefresh(work, failed, NeedleApp.instance::libraryChanged, done)

fun ratingWrite(song: Song, work: () -> Unit, failed: (Throwable) -> Unit, done: (Unit) -> Unit) =
    writeAndRefresh(work, failed, { NeedleApp.instance.ratingChanged(song) }, done)

private fun <T> writeAndRefresh(work: () -> T, failed: (Throwable) -> Unit, refresh: () -> Unit, done: (T) -> Unit) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        withContext(Dispatchers.IO) { runCatching(work) }.onSuccess(done).onFailure(failed)
        refresh()
    }
}

/**
 * Keys for a list's rows that stay with each song when the list is put in another order: the
 * song's id, and how many times it came before (a playlist may hold a song twice).
 */
fun songKeys(list: List<fyi.nnx.needle.core.Song>): List<String> {
    val seen = HashMap<String, Int>()
    return list.map { s -> "${s.id}#${seen.merge(s.id, 1, Int::plus)}" }
}

/** The id of the song playing, for marking it in a list (see [NeedleApp.playingId]). */
@Composable
fun playingSongId(): String? = NeedleApp.instance.playingId.collectAsState().value

/**
 * What Home's "Start fast" started last ([StartStation], "favorites", "album/…", "playlist/…"),
 * so that its tile shows the playing mark. Whatever else starts music clears it ([playSongs],
 * a station from a song).
 */
val startedFrom = kotlinx.coroutines.flow.MutableStateFlow<String?>(null)

/** Home's key for your station (see [startedFrom]). */
const val StartStation = "station"

/**
 * Plays songs from `start`, then opens the player (when that is on). Off the main thread: the
 * core looks each song up, which for a whole library or a long playlist takes a moment.
 */
fun playSongs(ids: List<String>, start: Int = 0) {
    // Nothing to play (an empty playlist): the player is not opened on nothing.
    if (ids.isEmpty()) return
    startedFrom.value = null
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { core.play(ids, start.toUInt()) }
            .onSuccess { NeedleApp.instance.openPlayer.tryEmit(Unit) }
            .onFailure { showMessage(it.message ?: "Could not play these songs") }
    }
}

fun time(seconds: Double): String {
    val s = seconds.coerceAtLeast(0.0).toLong()
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60)
    else "%d:%02d".format(s / 60, s % 60)
}

/** A whole number with the thousands mark of the user's language ("8,214"). */
fun number(n: Long): String = java.text.NumberFormat.getIntegerInstance().format(n)

/**
 * `text` with the letters of each of the searched words in `color` and bold, wherever they
 * stand, in any case (Search's lit letters). Plain when `words` is null or blank.
 */
fun litText(text: String, words: String?, color: Color): androidx.compose.ui.text.AnnotatedString {
    val list = words.orEmpty().split(' ').map { it.trim('"', ',', '.') }.filter { it.isNotEmpty() }
    if (list.isEmpty()) return androidx.compose.ui.text.AnnotatedString(text)
    val lit = BooleanArray(text.length)
    val lower = text.lowercase()
    list.forEach { w ->
        val needle = w.lowercase()
        var at = lower.indexOf(needle)
        while (at >= 0) {
            for (i in at until (at + needle.length).coerceAtMost(text.length)) lit[i] = true
            at = lower.indexOf(needle, at + needle.length)
        }
    }
    if (lit.none { it }) return androidx.compose.ui.text.AnnotatedString(text)
    val style = androidx.compose.ui.text.SpanStyle(color = color, fontWeight = FontWeight.Bold)
    return androidx.compose.ui.text.buildAnnotatedString {
        text.forEachIndexed { i, c -> if (lit[i]) withStyle(style) { append(c) } else append(c) }
    }
}

/**
 * A service's text as shown: null when it is empty or only a dash or a dot ("-", "—", "•"),
 * which a service sends for "not known". An unknown thing shows nothing.
 */
fun shownText(text: String?): String? = text?.trim()?.takeUnless { t -> t.isEmpty() || t.all { it in "-‐‑‒–—―−•·." } }

/** "1 song", "8,214 songs". */
fun count(n: Int, word: String) = if (n == 1) "1 $word" else "${number(n.toLong())} ${word}s"

/**
 * "12 songs, 48 minutes", as at the foot of an Apple Music album. "12 songs" alone when a
 * song's length is not known (a source that gives none), never a false "0 minutes".
 */
fun songsAndLength(songs: List<Song>): String {
    if (songs.any { it.duration <= 0 }) return count(songs.size, "song")
    val length = collectionLength(songs.sumOf { it.duration })
    return count(songs.size, "song") + ", " + length
}

internal fun collectionLength(seconds: Double, compact: Boolean = false): String {
    if (seconds > 0.0 && seconds < 60.0) {
        val n = seconds.toInt().coerceAtLeast(1)
        return if (compact) "$n sec" else count(n, "second")
    }
    val minutes = Math.round(seconds / 60).toInt()
    return when {
        minutes >= 60 -> "${minutes / 60} h ${minutes % 60} min"
        compact -> "$minutes min"
        else -> count(minutes, "minute")
    }
}

/**
 * A cover picture. Without one, a made-up cover as on desktop: a two-colour gradient and a
 * large, cropped first letter, different for every album (`seed`) and the same every time.
 */
@Composable
fun Cover(path: String?, modifier: Modifier = Modifier, shape: Shape = CoverShape, seed: String? = null, alignment: Alignment = Alignment.Center) {
    Box(
        modifier
            .clip(shape)
            .background(MaterialTheme.colorScheme.surfaceContainerHigh),
        contentAlignment = Alignment.Center,
    ) {
        when {
            path != null -> AsyncImage(
                model = coverRequest(fileUri(path)),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                alignment = alignment,
                modifier = Modifier.fillMaxSize(),
            )
            !seed.isNullOrBlank() -> MadeUpCover(seed)
            else -> Icon(
                Icons.Rounded.MusicNote,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
                modifier = Modifier.fillMaxSize(0.36f),
            )
        }
    }
}

/**
 * The line under a playlist's name in a list: how many songs (or that it is smart), with the small
 * server icon before it for a playlist on a music server (Navidrome), while Settings › Appearance ›
 * Mark server songs is on. One the server lets you only read always has the mark, and says so.
 */
@Composable
fun PlaylistLine(playlist: fyi.nnx.needle.core.Playlist, style: androidx.compose.ui.text.TextStyle = MaterialTheme.typography.bodyMedium) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        // Where it lives (a music server, Apple Music), with the source's own mark.
        val source = playlist.source
        if (source != null && (playlist.readOnly || NeedleApp.instance.app.collectAsState().value.serverMark)) {
            SourceMark(source, 14.dp)
        } else if (playlist.readOnly || (playlist.server && NeedleApp.instance.app.collectAsState().value.serverMark)) {
            Icon(
                Icons.Rounded.Dns,
                contentDescription = if (playlist.readOnly) "Read-only on the server" else "On your music server",
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(14.dp),
            )
        }
        // A playlist of a source (YouTube Music, Apple Music) whose count the service did not
        // give: no "0 songs", nothing.
        val unknown = playlist.songs == 0u && playlist.source?.kind.let { it == "catalogue" || it == "built_in" }
        // An account playlist listed but not read yet: the count its list gave, greyed.
        val waiting = playlist.songsWaiting
        val songs = when {
            playlist.smart -> "Smart playlist"
            waiting -> playlist.listedCount.takeIf { it > 0u }?.let { count(it.toInt(), "song") }
            unknown -> null
            else -> count(playlist.songs.toInt(), "song")
        }
        Text(
            listOfNotNull(if (playlist.readOnly) "Read-only" else null, songs).joinToString(" · "),
            style = style,
            color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = if (waiting) 0.6f else 1f),
            maxLines = 1,
        )
    }
}

/** A playlist's picture: its own, a mosaic of four of its songs' covers, or one cover. */
@Composable
fun PlaylistCover(playlist: fyi.nnx.needle.core.Playlist, modifier: Modifier = Modifier, shape: Shape = SmallCoverShape) {
    Mosaic(playlist.mosaic, playlist.artwork, modifier, shape, seed = playlist.name)
}

/** Four covers in a square, two by two; fewer than four shows the one cover instead. */
@Composable
fun Mosaic(covers: List<String>, artwork: String?, modifier: Modifier = Modifier, shape: Shape = CoverShape, seed: String? = null) {
    if (covers.size < 4) {
        Cover(artwork ?: covers.firstOrNull(), modifier, shape, seed = seed)
        return
    }
    Column(modifier.clip(shape)) {
        covers.take(4).chunked(2).forEach { pair ->
            Row(Modifier.weight(1f)) {
                pair.forEach { c -> Cover(c, Modifier.weight(1f).fillMaxSize(), androidx.compose.ui.graphics.RectangleShape) }
            }
        }
    }
}

/** The same hash as desktop's, so an album's made-up cover matches on both. */
private fun seedHash(seed: String): Long =
    seed.lowercase().toByteArray().fold(2166136261L) { h, b -> ((h xor (b.toLong() and 0xff)) * 16777619L) and 0xffffffffL }

/** The main colour of an album's made-up cover, for tinting like a real one. */
fun seedColor(seed: String): Color = Color.hsl((seedHash(seed) % 360).toFloat(), 0.5f, 0.4f)

/** The hue (0 to 360) a name gets, as on the computers: the genre map colours each genre by it. */
fun seedHue(seed: String): Float = (seedHash(seed) % 360).toFloat()

@Composable
internal fun MadeUpCover(seed: String) {
    val hash = seedHash(seed)
    val h1 = (hash % 360).toFloat()
    val h2 = (h1 + 21.6f + ((hash shr 9) % 12) * 3.6f) % 360f
    val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    val (a, b) = if (dark) Color.hsl(h1, 0.42f, 0.34f) to Color.hsl(h2, 0.5f, 0.17f) else Color.hsl(h1, 0.5f, 0.8f) to Color.hsl(h2, 0.42f, 0.62f)
    val letter = seed.firstOrNull { it.isLetterOrDigit() }?.uppercase() ?: "♪"
    androidx.compose.foundation.layout.BoxWithConstraints(
        Modifier.fillMaxSize().background(Brush.linearGradient(listOf(a, b))),
    ) {
        val size = maxWidth
        if (size >= 28.dp) {
            Text(
                letter,
                color = (if (dark) Color.White else Color.Black).copy(alpha = if (dark) 0.2f else 0.16f),
                fontSize = (size.value * 0.78f).sp,
                lineHeight = (size.value * 0.9f).sp,
                fontFamily = titleFamily(0.2f),
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                softWrap = false,
                modifier = Modifier.align(Alignment.BottomStart).offset(x = size * 0.08f, y = size * 0.2f),
            )
        }
    }
}

/** A page's large title, left-aligned under the status bar. */
@Composable
fun LargeTitle(text: String, modifier: Modifier = Modifier, action: @Composable () -> Unit = {}) {
    val back = LocalCanGoBack.current
    Column(modifier.fillMaxWidth()) {
        // Pages opened from another get a way back at the top, as Android's own apps do.
        if (back) BackButton(Modifier.padding(start = 6.dp, top = 4.dp))
    Row(
        Modifier.fillMaxWidth().padding(start = Edge, end = 8.dp, top = if (back) 0.dp else 16.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text,
            // One bold title, 28 on a phone (DESIGN.md).
            style = MaterialTheme.typography.headlineMedium,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).semantics { heading() },
        )
        action()
    }
    }
}

/** A section's title; with `onMore`, a chevron leads to the whole list. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SectionHeader(text: String, modifier: Modifier = Modifier, top: Dp = 28.dp, onMore: (() -> Unit)? = null) {
    Row(
        modifier
            .fillMaxWidth()
            .then(if (onMore != null) Modifier.clickable(onClick = onMore) else Modifier)
            .padding(start = Edge, end = 12.dp, top = top, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, modifier = Modifier.semantics { heading() })
        if (onMore != null) {
            Icon(
                Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                contentDescription = "See all",
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** An album in a grid or on a shelf; `small` for three across a phone, with its grey line smaller. */
@Composable
@OptIn(ExperimentalFoundationApi::class)
fun AlbumTile(album: Album, modifier: Modifier = Modifier, open: ((Route) -> Unit)? = null, small: Boolean = false, lit: String? = null, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    var menu by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val tile = rememberTileId()
    if (menu) {
        // A source's album (Search, Home, a source's artist) has the source's menu.
        val fromSource = SourceItems.album(album.key)
        if (fromSource != null) SourceAlbumSheet(fromSource, null, open) { menu = false } else AlbumSheet(album, open) { menu = false }
    }
    Column(
        modifier
            .pressScale(interaction)
            .combinedClickable(interactionSource = interaction, indication = null, onClick = { tapTile(tile); onClick() }, onLongClick = { haptics(true); menu = true }),
    ) {
        Cover(album.artwork, Modifier.fillMaxWidth().aspectRatio(1f).tileCover(tile, "album-${album.key}"), seed = album.title + album.artist)
        Text(
            litText(album.title.ifBlank { "Unknown album" }, lit, MaterialTheme.colorScheme.primary),
            style = MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = if (small) 6.dp else 8.dp),
        )
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            // Where it is from, when all its songs come from one source.
            (SourceItems.album(album.key)?.source ?: albumSource(album))?.let { SongMark(it, if (small) 12.dp else 14.dp) }
            Text(
                album.artist,
                style = if (small) MaterialTheme.typography.bodySmall else MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** A song's menu: play it next, add it to the queue, or go to its album or artist. */
@Composable
fun SongMenu(song: Song, open: ((Route) -> Unit)?, remove: (() -> Unit)? = null) {
    var shown by remember { mutableStateOf(false) }
    SongMenu(song, open, shown, remove) { shown = it }
}

/** The menu's button; the menu itself is a sheet (see [SongSheet]). Opened from outside too. */
@Composable
fun SongMenu(
    song: Song,
    open: ((Route) -> Unit)?,
    shown: Boolean,
    remove: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
    onShown: (Boolean) -> Unit,
) {
    IconButton(onClick = { onShown(true) }, modifier = modifier) {
        Icon(Icons.Rounded.MoreVert, contentDescription = "More", tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    if (shown) SongSheet(song, open, remove) { onShown(false) }
}

@OptIn(ExperimentalFoundationApi::class)
/** How close list rows sit (Settings › Appearance › Density). */
data class Rows(
    /** A song row's height, its cover, and the gap between them. */
    val height: Dp,
    val cover: Dp,
    val gap: Dp,
    /** Space above and below the words of any other row (settings, menus, lists). */
    val pad: Dp,
    /** Space between covers in grids and shelves. */
    val grid: Dp,
) {
    companion object {
        fun of(density: String) = when (density) {
            "compact" -> Rows(48.dp, 38.dp, 12.dp, 6.dp, 10.dp)
            "spacious" -> Rows(76.dp, 60.dp, 18.dp, 20.dp, 30.dp)
            else -> Rows(60.dp, 48.dp, 14.dp, 12.dp, 20.dp)
        }
    }
}

val LocalRows = androidx.compose.runtime.compositionLocalOf { Rows.of("comfortable") }

/** How wide a page must be for song rows to show their album and length (the page, not the screen). */
val SongColumnsFrom = 700.dp

/**
 * A song in a list: its cover (or its number on an album page), title and artist, and its menu,
 * over a hairline that starts where the text does. With a [place], a row of a group instead
 * (`segment`): no hairline, and the playing song on its own tone. On a wide page, its album and
 * length too (see [SongColumnsFrom]).
 */
@Composable
fun SongRow(
    song: Song,
    playing: Boolean,
    open: ((Route) -> Unit)?,
    modifier: Modifier = Modifier,
    number: Boolean = false,
    /** The digits of the list's longest track number, so every row's number column is as wide. */
    numberDigits: Int = 2,
    divider: Boolean = true,
    remove: (() -> Unit)? = null,
    /** Shown at the end instead of the menu, such as a handle to drag the row by. */
    trailing: (@Composable () -> Unit)? = null,
    place: Place? = null,
    /** Words after the artist on the grey line, such as when it was played. */
    detail: String? = null,
    /** The words searched for: their letters in the title are lit (see [litText]). */
    lit: String? = null,
    onClick: () -> Unit,
) {
    val rows = LocalRows.current
    val columns = LocalPageWidth.current >= SongColumnsFrom
    // Choosing many songs: a tap adds the row or takes it away.
    val chosenSongs by Selection.songs.collectAsState()
    val choosing = chosenSongs.isNotEmpty()
    val chosen = chosenSongs.any { it.id == song.id }
    // The row under this one lit (playing or chosen): the line between them goes.
    val playingNow = playingSongId()
    val nextLit = place?.next?.let { next -> next == playingNow || chosenSongs.any { it.id == next } } ?: false
    val lead: Dp = if (number) 36.dp else rows.cover + 4.dp
    var menu by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    // Not the whole playback: a row would redraw at every tick of the playing position.
    val isPlaying = playing && NeedleApp.instance.isPlaying.collectAsState().value
    val colors = MaterialTheme.colorScheme
    // A source's song not out yet: greyed, and a press starts nothing (it is left out of Play).
    val notOut = song.isSourceRow() && SourceSongs.of(song.id)?.playable == false
    Column(
        modifier
            .then(if (notOut) Modifier.alpha(0.42f) else Modifier)
            .fillMaxWidth()
            .then(
                if (place == null) {
                    Modifier.background(if (chosen) colors.primaryContainer.copy(alpha = 0.45f) else Color.Transparent)
                } else {
                    Modifier.segment(
                        place,
                        when {
                            chosen -> colors.primaryContainer.copy(alpha = 0.55f)
                            playing -> colors.onSurface.copy(alpha = 0.06f)
                            else -> groupColor()
                        },
                        lineStart = 14.dp + (if (number) 22.dp else rows.cover) + rows.gap,
                        nextLit = nextLit,
                    )
                },
            )
            // TalkBack hears what only colour shows: the song playing, a song chosen.
            .semantics {
                if (playing) stateDescription = if (isPlaying) "Playing" else "Paused"
                if (choosing) selected = chosen
            }
            .combinedClickable(
                onClick = { if (choosing) Selection.toggle(song) else onClick() },
                onLongClick = { haptics(true); if (choosing) Selection.toggle(song) else menu = true },
            ),
    ) {
        Row(
            // In a panel the row's end is the panel's: the menu's dots line up under the "All 20 ›"
            // above it. On the page, they sit at the page's margin.
            Modifier.fillMaxWidth().heightIn(min = rows.height).padding(start = if (place == null) Edge else 14.dp, end = if (place == null) 4.dp else 0.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(rows.gap),
        ) {
            if (number) {
                // As wide as the list's longest number (126 on a long album or playlist), the same
                // on every row so the titles line up; never less than the old two digits' 22 dp.
                val numberStyle = MaterialTheme.typography.bodyLarge
                val measurer = androidx.compose.ui.text.rememberTextMeasurer()
                val density = androidx.compose.ui.platform.LocalDensity.current
                val numberWidth = remember(numberDigits, numberStyle, density) {
                    with(density) { measurer.measure("0".repeat(numberDigits.coerceAtLeast(2)), numberStyle).size.width.toDp() }
                }.coerceAtLeast(22.dp)
                Box(Modifier.width(numberWidth)) {
                    if (playing) {
                        PlayingBars(isPlaying)
                    } else {
                        Text(
                            // No track number (a source's list): its place in the list, never a dash.
                            if (song.trackNumber > 0) song.trackNumber.toString() else place?.let { (it.index + 1).toString() }.orEmpty(),
                            style = numberStyle,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            } else {
                // A music video in a playlist: its wide picture (16:9), as a video shows elsewhere.
                Box(if (song.isVideo) Modifier.height(rows.cover).aspectRatio(16f / 9f) else Modifier.size(rows.cover), contentAlignment = Alignment.Center) {
                    Cover(song.shownCover, Modifier.fillMaxSize(), SmallCoverShape, seed = song.album + song.artist)
                    if (playing) {
                        Box(Modifier.fillMaxSize().clip(SmallCoverShape).background(Color.Black.copy(alpha = 0.45f)))
                        PlayingBars(isPlaying, color = Color.White)
                    }
                }
            }
            Column(Modifier.weight(1f).padding(vertical = if (rows.height < 56.dp) 4.dp else 8.dp)) {
                Text(
                    litText(song.title, lit, MaterialTheme.colorScheme.primary),
                    style = MaterialTheme.typography.bodyLarge,
                    color = if (playing) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (!number) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        // Where the song is from (a music server, Apple Music, a plugin), while
                        // Settings › Appearance › Mark where songs are from is on. A file on the
                        // phone has none. Only a row with a source reads the setting.
                        val from = song.source ?: if (song.fromServer()) ServerSource else null
                        if (from != null) SongMark(from)
                        if (song.signsVideo()) VideoSign()
                        Text(
                            if (detail == null) song.artist else "${song.artist} · $detail",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            // A page with room: the album and the length, in columns that line up from row to
            // row. Plain words: the whole row plays. An album's own page has no need of its name.
            if (columns) {
                // BasicText: lighter than Text, for lists of thousands.
                val quiet = colors.onSurfaceVariant
                val small = MaterialTheme.typography.bodyMedium
                if (LocalAlbumHere.current == null) {
                    androidx.compose.foundation.text.BasicText(
                        song.album,
                        Modifier.weight(0.8f),
                        style = small,
                        color = { quiet },
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                // An unknown length shows no time (never "0:00").
                androidx.compose.foundation.text.BasicText(
                    if (song.duration > 0) time(song.duration) else "",
                    Modifier.width(56.dp).wrapContentWidth(Alignment.End),
                    style = small,
                    color = { quiet },
                    maxLines = 1,
                )
            }
            // The buttons at the row's end, as one compact group with no row gap between them:
            // a source's song not in the library yet has a "+" that adds it (as on the computer),
            // so the songs that are not the listener's are plain to see in any list; then the menu.
            // Drawn 40 and 32 dp wide; each still takes a whole finger (48 dp) to touch.
            val adds = if (!choosing && song.isSourceRow() && !notOut) SourceSongs.of(song.id) else null
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (adds != null) {
                    IconButton(onClick = { addSourceSongs(listOf(adds)) }, modifier = Modifier.size(40.dp)) {
                        Icon(androidx.compose.material.icons.Icons.Rounded.Add, contentDescription = "Add to library", tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                when {
                    // The row is the one stop that chooses; the box only shows it.
                    choosing -> androidx.compose.material3.Checkbox(chosen, onCheckedChange = null, modifier = Modifier.padding(12.dp))
                    trailing != null -> trailing()
                    else -> SongMenu(song, open, menu, remove, Modifier.size(width = 32.dp, height = 40.dp)) { menu = it }
                }
            }
        }
        if (divider && place == null) {
            HorizontalDivider(
                color = MaterialTheme.colorScheme.outlineVariant,
                modifier = Modifier.padding(start = Edge + lead + rows.gap),
            )
        }
    }
}

/** A row of the Library's list: an amber icon, a name, and a chevron. */
@Composable
fun NavRow(icon: androidx.compose.ui.graphics.vector.ImageVector, text: String, onClick: () -> Unit) {
    Column(Modifier.fillMaxWidth().clickable(onClick = onClick)) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = LocalRows.current.height - 4.dp).padding(start = Edge, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
            Text(text, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            Icon(
                Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        HorizontalDivider(
            color = MaterialTheme.colorScheme.outlineVariant,
            modifier = Modifier.padding(start = Edge + 24.dp + 18.dp),
        )
    }
}

@Composable
fun RoundCover(path: String?, size: Dp) {
    Cover(path, Modifier.size(size), CircleShape)
}
