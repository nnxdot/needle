package fyi.nnx.needle.ui

import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.applemusic.AppleMusicToken
import fyi.nnx.needle.core.AppleMusicStatus
import fyi.nnx.needle.core.CatalogueAlbum
import fyi.nnx.needle.core.CatalogueAlbumPage
import fyi.nnx.needle.core.CatalogueArtist
import fyi.nnx.needle.core.CatalogueArtistPage
import fyi.nnx.needle.core.CatalogueGroup
import fyi.nnx.needle.core.CataloguePlaylist
import fyi.nnx.needle.core.CataloguePlaylistPage
import fyi.nnx.needle.core.CatalogueShelf
import fyi.nnx.needle.core.CatalogueSong
import fyi.nnx.needle.core.CatalogueSource
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.core.SongSource
import kotlinx.coroutines.Dispatchers
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.delay
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.withContext
import androidx.core.net.toUri
import java.util.concurrent.ConcurrentHashMap

/*
 * Catalogue sources in the Android app (DESIGN parts 7 to 10): Apple Music and plugins that are
 * catalogues. A source has no place of its own: its music fills the app's own pages (Search,
 * Home, the album, artist and playlist pages), with its mark as the only sign.
 */

/** The Apple Music source's id (and its player's name). */
const val AppleMusicId = "apple-music"

/**
 * The app's way to the catalogue sources: the core's calls. Debug builds may swap in made-up
 * data for pictures and tests ([Sources.api]); a release build has only [CoreCatalogue].
 * Every call may take seconds: never on the main thread.
 */
interface CatalogueApi {
    fun sources(): List<CatalogueSource>

    /** One group per source that answered, in the core's order. */
    fun search(query: String): List<CatalogueGroup>

    /** One source's answer on its own (a failing source gives its sentence in `error`). */
    fun searchSource(source: String, query: String): CatalogueGroup

    /** "Play next" (`next`) or "Add to queue": songs in the library or not. How many went. */
    fun queue(songs: List<CatalogueSong>, next: Boolean): UInt

    /** One song with its artist and album ids (one request). */
    fun song(source: String, id: String): CatalogueSong
    fun album(source: String, id: String): CatalogueAlbumPage
    fun artist(source: String, id: String): CatalogueArtistPage
    fun artistSongs(source: String, id: String): List<CatalogueSong>
    fun playlist(source: String, id: String, page: UInt): CataloguePlaylistPage
    fun home(source: String): List<CatalogueShelf>
    fun radio(source: String, kind: String, id: String): List<CatalogueSong>
    fun addToLibrary(songs: List<CatalogueSong>): List<String>
    fun play(songs: List<CatalogueSong>, start: Int)
    fun appleStatus(): AppleMusicStatus
}

/** The core's catalogue calls. */
object CoreCatalogue : CatalogueApi {
    private fun core() = NeedleApp.instance.core
    override fun sources() = core().catalogueSources()
    override fun search(query: String) = core().catalogueSearch(query, 0u)
    override fun searchSource(source: String, query: String) = core().catalogueSearchSource(source, query, 0u)
    override fun queue(songs: List<CatalogueSong>, next: Boolean) = core().queueCatalogueSongs(songs, next)
    override fun song(source: String, id: String) = core().catalogueSong(source, id)
    override fun album(source: String, id: String) = core().catalogueAlbum(source, id)
    override fun artist(source: String, id: String) = core().catalogueArtist(source, id)
    override fun artistSongs(source: String, id: String) = core().catalogueArtistSongs(source, id)
    override fun playlist(source: String, id: String, page: UInt) = core().cataloguePlaylist(source, id, page)
    override fun home(source: String) = core().catalogueHome(source)
    override fun radio(source: String, kind: String, id: String) = core().catalogueRadio(source, kind, id)
    override fun addToLibrary(songs: List<CatalogueSong>) = core().catalogueAddToLibrary(songs)
    override fun play(songs: List<CatalogueSong>, start: Int) = core().playCatalogueSongs(songs, start.coerceAtLeast(0).toUInt())
    override fun appleStatus() = core().appleMusicStatus()
}

object Sources {
    /** The catalogue calls (debug builds may set made-up data here at start). */
    @Volatile var api: CatalogueApi = CoreCatalogue

    /** Signed in to Apple Music (read at start and after each sign-in or sign-out). */
    val appleSignedIn = MutableStateFlow(false)

    /** The sources that are on, read again when the library or the plugins change. */
    private val _list = MutableStateFlow<List<CatalogueSource>>(emptyList())
    val list: StateFlow<List<CatalogueSource>> = _list

    /** The sources were read once since the start (until then Home cannot know it has music). */
    val read = MutableStateFlow(false)

    /** Reads which sources are on, and whether Apple Music is signed in. Off the main thread. */
    fun refresh() {
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching { api.appleStatus() }.getOrNull()?.let {
                appleSignedIn.value = it.signedIn
                AppleMusicToken.gate.signedIn = it.signedIn
            }
            runCatching { api.sources() }.getOrNull()?.let { _list.value = it }
            read.value = true
        }
    }

    /**
     * Whether a source may be asked anything for Search and Home now: Apple Music only while
     * the listener is signed in. Not signed in, Apple is asked nothing (no request, no pass)
     * and shows no group and no shelf.
     */
    fun mayAsk(source: CatalogueSource, appleSignedIn: Boolean = this.appleSignedIn.value): Boolean =
        mayAsk(source.id, source.builtIn, appleSignedIn)

    fun mayAsk(id: String, builtIn: Boolean, appleSignedIn: Boolean): Boolean =
        !(builtIn && id == AppleMusicId) || appleSignedIn

    /** The sources Search asks: those that search and may be asked. */
    fun searching(all: List<CatalogueSource> = list.value): List<CatalogueSource> =
        all.filter { it.canSearch && mayAsk(it) }

    /** The plugins changed (turned on or off, added): read which sources are on, once they load. */
    fun refreshSoon() {
        NeedleApp.instance.scope.launch {
            kotlinx.coroutines.delay(1500)
            refresh()
        }
    }

    /** A source by its id, when it is on. */
    fun named(id: String): CatalogueSource? = list.value.firstOrNull { it.id == id }
}

// ---------- Search: one group per source, each on its own

/**
 * What Search shows of the sources for the text typed now. Each source's answer comes on its
 * own; one already shown keeps its place when the next text's answer comes (the new one takes
 * its place), and a source new to the list comes after the ones shown, never above them. An
 * answer for an older text is never shown. Main thread only (or tests).
 */
class SourceAnswers {
    var generation = 0
        private set

    /** The groups shown, in their places. */
    val shown = ArrayList<CatalogueGroup>()

    /** The sources asked for the newest text that have not answered yet. */
    val waiting = ArrayList<CatalogueSource>()

    /** When the newest text was asked (its placeholders show 300 ms later). */
    var askedAt = 0L
        private set

    /** The text changed: what was shown stays until each source answers again. */
    fun begin(asked: List<CatalogueSource>, now: Long, resume: Boolean = false): Int {
        generation++
        askedAt = now
        // A source turned off since: its group goes.
        shown.retainAll { g -> asked.any { it.id == g.source.id } }
        waiting.clear()
        waiting += if (!resume) asked else asked.filterNot { source ->
            shown.any { it.source.id == source.id && it.error == null }
        }
        return generation
    }

    /** The text was cleared: nothing shows. */
    fun clear() {
        generation++
        shown.clear()
        waiting.clear()
    }

    /** One source's answer. False when it is for an older text (it is dropped). */
    fun arrive(generation: Int, group: CatalogueGroup): Boolean {
        if (generation != this.generation) return false
        waiting.removeAll { it.id == group.source.id }
        val at = shown.indexOfFirst { it.source.id == group.source.id }
        if (at >= 0) shown[at] = group else shown += group
        return true
    }

    /** The placeholders show for the sources still out once 300 ms have passed. */
    fun placeholders(now: Long): List<CatalogueSource> = if (now - askedAt >= PLACE_AFTER_MS) waiting.toList() else emptyList()

    companion object {
        const val PLACE_AFTER_MS = 300L
    }
}

/** Whether a source's group found anything to show. */
fun CatalogueGroup.hasAny() = error == null && (songs.isNotEmpty() || albums.isNotEmpty() || artists.isNotEmpty() || playlists.isNotEmpty() || (videos.isNotEmpty() && fyi.nnx.needle.video.VideoClock.offered()))

/** A source's error in the listener's words (its own sentence stays as it is). */
fun plainSourceError(name: String, error: String): String {
    val lower = error.lowercase()
    return when {
        "could not reach" in lower || "network" in lower || "connect" in lower -> "$name cannot be reached. Check the network."
        "not set up" in lower -> "$name is not set up in this build."
        else -> error
    }
}

// ---------- A source's song as the app's own song row

/** The source songs shown as rows, by the row's id (see [asSong]): their menus and Play use them. */
object SourceSongs {
    private val byRow = ConcurrentHashMap<String, CatalogueSong>()
    private val byKey = ConcurrentHashMap<String, CatalogueSong>()

    fun of(rowId: String): CatalogueSong? = byRow[rowId]

    internal fun keep(rowId: String, song: CatalogueSong) {
        byRow[rowId] = song
        keep(song)
    }

    /** A source's song the app showed or played (its cover link, for the player). */
    fun keep(song: CatalogueSong) {
        byKey[song.key] = song
    }

    /** The source's song behind a queue item or the playing song (by its source and id). */
    fun behind(song: Song): CatalogueSong? {
        val source = song.source ?: return null
        if (song.sourceItemId.isEmpty()) return null
        return byKey["${source.id}:${song.sourceItemId}"]
    }
}

/**
 * The one rule for a song's small cover (the mini player, the player, the notification and the
 * lock screen, the queue, the widgets, every row): its own cover when it has one; else the link
 * the core gives (`cover_url`: a source's song, also after a restart, or a video's song's
 * cover), loaded as it is, as the source gave it in the right size; else none, and the
 * letter tile shows.
 */
val Song.shownCover: String? get() = artwork ?: coverUrl.takeIf { it.isNotEmpty() }

/** A history row's small cover: its song's, else the link kept as it played. */
val fyi.nnx.needle.core.HistoryItem.shownCover: String? get() = song?.shownCover ?: coverUrl.takeIf { it.isNotEmpty() }

/** A row id for a source's song that is not in the library. */
const val SourceRowPrefix = "cat:"

fun Song.isSourceRow() = id.startsWith(SourceRowPrefix)

/**
 * A source's song as the app's own [Song], for the app's own song row: a song in the library
 * is its library row (its stars, plays, menu); one that is not keeps its source ([SourceSongs]).
 * An unknown length is 0 (rows and the bar show no time for it).
 */
fun CatalogueSong.asSong(): Song {
    val row = libraryId ?: (SourceRowPrefix + key)
    SourceSongs.keep(row, this)
    return Song(
        id = row,
        title = title,
        artist = artist,
        album = album,
        duration = duration,
        trackNumber = track,
        format = format,
        artwork = cover.ifEmpty { null },
        // Liked on the service (a signed-in source with likes): the heart starts filled.
        rating = if (liked == true) 5 else 0,
        source = source,
        webUrl = webUrl,
        sourceItemId = id,
        sourceArtistId = artistId,
        sourceAlbumId = albumId,
    )
}

/** Whether the playing song is this source's song (it may not be a library row). */
fun Song.isPlayingAs(source: CatalogueSong): Boolean =
    id == source.libraryId || (this.source?.id == source.source.id && title == source.title && artist == source.artist)

/** A source's songs that can play, from `start` (one not out yet starts none). */
fun playableFrom(songs: List<CatalogueSong>, start: Int): Pair<List<CatalogueSong>, Int>? {
    if (songs.getOrNull(start)?.playable == false) return null
    val playable = songs.filter { it.playable }
    if (playable.isEmpty()) return null
    val at = songs.take(start.coerceAtLeast(0)).count { it.playable }
    return playable to at.coerceIn(0, playable.size - 1)
}

/** Plays a source's songs from `start` (songs not out yet are left out). */
fun playSourceSongs(songs: List<CatalogueSong>, start: Int = 0) {
    songs.forEach(SourceSongs::keep)
    val (list, at) = playableFrom(songs, start) ?: return
    startedFrom.value = null
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { Sources.api.play(list, at) }
            .onSuccess { NeedleApp.instance.openPlayer.tryEmit(Unit) }
            .onFailure { showMessage(it.message ?: "Could not play these songs") }
    }
}

/** A source playlist's rows (songs and videos) from `start`, in their order: a video plays as a video. */
fun playSourceRows(rows: List<fyi.nnx.needle.core.CataloguePlaylistRow>, start: Int = 0) {
    if (rows.isEmpty()) return
    rows.forEach { (it as? fyi.nnx.needle.core.CataloguePlaylistRow.Song)?.song?.let(SourceSongs::keep) }
    startedFrom.value = null
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { NeedleApp.instance.core.playCatalogueRows(rows, start.coerceIn(0, rows.size - 1).toUInt()) }
            .onSuccess { NeedleApp.instance.openPlayer.tryEmit(Unit) }
            .onFailure { showMessage(it.message ?: "Could not play these") }
    }
}

/** "Play next" or "Add to queue" for a source playlist's rows, in their order. */
fun queueSourceRows(rows: List<fyi.nnx.needle.core.CataloguePlaylistRow>, next: Boolean) {
    if (rows.isEmpty()) return
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { NeedleApp.instance.core.queueCatalogueRows(rows, next) }
            .onSuccess { n -> showMessage(if (n == 0u) "Nothing could be added" else if (next) "Plays next" else "Added to the queue") }
            .onFailure { showMessage(it.message ?: "Could not add them") }
    }
}

/** "Add to library": the songs become library rows (a row keeps its source). */
fun addSourceSongs(songs: List<CatalogueSong>) {
    if (songs.isEmpty()) return
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { Sources.api.addToLibrary(songs) }
            .onSuccess {
                showMessage(if (songs.size == 1) "Added 1 song to your library." else "Added ${songs.size} songs to your library.")
                SourceMarks.read(force = true)
                NeedleApp.instance.libraryChanged()
            }
            .onFailure { showMessage(it.message ?: "Could not add them") }
    }
}

/** "Play next" or "Add to queue" for a source's songs (in the library or not), as on the computer. */
fun queueSourceSongs(songs: List<CatalogueSong>, next: Boolean) {
    val list = songs.filter { it.playable }
    if (list.isEmpty()) return
    list.forEach(SourceSongs::keep)
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { Sources.api.queue(list, next).toInt() }
            .onSuccess { n -> showMessage(queuedLine(n, next)) }
            .onFailure { showMessage(it.message ?: "Could not add them") }
    }
}

/** The computer's words for what was queued. */
fun queuedLine(n: Int, next: Boolean): String = when {
    next && n == 1 -> "Playing next."
    next -> "$n tracks play next."
    n == 1 -> "Added to the queue."
    else -> "Added $n tracks to the queue."
}

/** "Open in <source>": its own page on the service, in the system's browser (https only). */
fun openInBrowser(url: String) {
    if (!url.startsWith("https://")) return
    tryOpen("browser") {
        NeedleApp.instance.startActivity(
            android.content.Intent(android.content.Intent.ACTION_VIEW, url.toUri())
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/** "Single", "EP", "Compilation" for a source's album (an album says none). */
fun releaseLabel(release: String): String? = when (release) {
    "single" -> "Single"
    "ep" -> "EP"
    "compilation" -> "Compilation"
    else -> null
}

/** A source's album as the app's own [fyi.nnx.needle.core.Album] (for its own tile). */
fun CatalogueAlbum.asAlbum() = fyi.nnx.needle.core.Album(
    key = SourceRowPrefix + key,
    title = title,
    artist = releaseLabel(release)?.let { label -> listOfNotNull(label, year.takeIf { it > 0 }?.toString()).joinToString(" · ") } ?: shownText(artist).orEmpty(),
    year = year,
    songs = count.coerceAtLeast(0).toUInt(),
    duration = 0.0,
    artwork = cover.ifEmpty { null },
    addedAt = 0,
)

// ---------- Where library albums and artists are from (their tiles' marks)

/**
 * Where each library album and artist is from, when ALL its songs come from one source (the
 * app works it out from the library's streamed songs; the core's summaries do not say).
 */
class SourceIndex(
    private val albums: Map<Pair<String, String>, Pair<SongSource?, Int>> = emptyMap(),
    private val artists: Map<String, Pair<SongSource?, Int>> = emptyMap(),
    private val libraryIds: Map<String, String> = emptyMap(),
) {
    // A Home or search result can outlive a library change. Match the provider's stable
    // key, never the title, so a different recording can't inherit these actions.
    fun resolve(song: CatalogueSong): CatalogueSong =
        if (song.libraryId != null) song else libraryIds[song.key]?.let { song.copy(libraryId = it) } ?: song

    /** A library album's source, when every one of its `songs` is from it. */
    fun album(title: String, artist: String, songs: Int): SongSource? =
        albums[title.lowercase() to artist.lowercase()]?.takeIf { songs == 0 || it.second >= songs }?.first

    fun artist(name: String, songs: Int): SongSource? =
        artists[name.lowercase()]?.takeIf { songs == 0 || it.second >= songs }?.first

    companion object {
        val Empty = SourceIndex()

        /** Built from the library's streamed songs (each with its source). */
        fun of(songs: List<Song>): SourceIndex {
            val albums = HashMap<Pair<String, String>, Pair<SongSource?, Int>>()
            val artists = HashMap<String, Pair<SongSource?, Int>>()
            val libraryIds = HashMap<String, String>()
            fun <K> add(map: HashMap<K, Pair<SongSource?, Int>>, key: K, source: SongSource?) {
                val now = map[key]
                map[key] = when {
                    now == null -> source to 1
                    now.first?.id != source?.id -> null to now.second + 1
                    else -> now.first to now.second + 1
                }
            }
            songs.forEach { s ->
                val source = s.source ?: return@forEach
                if (s.sourceItemId.isNotEmpty() && !s.isSourceRow() && (source.kind == "catalogue" || source.kind == "built_in")) {
                    libraryIds[source.id + ":" + s.sourceItemId] = s.id
                }
                add(albums, s.album.lowercase() to s.artist.lowercase(), source)
                add(artists, s.artist.lowercase(), source)
            }
            return SourceIndex(albums, artists, libraryIds)
        }
    }
}

/** The index now, read again (at most every 3 s) when the library changes. */
object SourceMarks {
    val index = MutableStateFlow(SourceIndex.Empty)
    @Volatile private var readAt = 0L

    fun read(force: Boolean = false) {
        val now = android.os.SystemClock.uptimeMillis()
        if (!force && now - readAt < 3000 && index.value !== SourceIndex.Empty) return
        readAt = now
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            val all = ArrayList<Song>()
            runCatching {
                while (all.size < 200_000) {
                    val page = NeedleApp.instance.core.searchSongsPage("path starts with \"source://\"", all.size.toUInt(), 1000u)
                    all += page
                    if (page.size < 1000) break
                }
            }
            val latest = SourceIndex.of(all)
            if (now == readAt) index.value = latest
        }
    }
}

/** Reads the sources and the marks again when the library changes (at start, then each change). */
suspend fun followSources() {
    NeedleApp.instance.libraryVersion.collect {
        Sources.refresh()
        SourceMarks.read()
    }
}

/** Off the main thread, then back on it. */
suspend fun <T> offMain(work: () -> T): Result<T> = withContext(Dispatchers.IO) { runCatching(work) }

// ---------- What the playing item shows (DESIGN part 14)

/**
 * A lyrics answer as the player shows it: dropped when it is for another item than `id` (an
 * answer that came after the next song started), and its lines lit only when it is `timed`.
 * The computer's lyrics (shown on the phone) keep their lines as they come.
 */
fun fyi.nnx.needle.core.Lyrics.forItem(id: String, onComputer: Boolean = false): fyi.nnx.needle.core.Lyrics? {
    if (itemId.isNotEmpty() && itemId != id) return null
    if (onComputer || timed || lines.isEmpty()) return this
    return copy(plain = plain.ifBlank { lines.joinToString("\n") { it.text } }, lines = emptyList())
}

// ---------- A source's song that is not in the library, wherever it shows

/** Whether a song is a source's song that is not a library row (it may be queued or playing). */
@androidx.compose.runtime.Composable
fun rememberNotInLibrary(song: Song): Boolean {
    if (song.isSourceRow()) return true
    val source = song.source?.takeIf { it.kind == "catalogue" || it.kind == "built_in" } ?: return false
    val version by NeedleApp.instance.libraryVersion.collectAsState()
    val outside by androidx.compose.runtime.produceState(false, song.id, source.id, version) {
        value = withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.songSources(listOf(song.id)).firstOrNull() == null }.getOrDefault(false) }
    }
    return outside
}

/** The source's song behind a queue item or the playing song, to act on it as the source's. */
fun Song.asCatalogueSong(): CatalogueSong? {
    if (isSourceRow()) return SourceSongs.of(id)
    SourceSongs.behind(this)?.let { return it }
    val source = source ?: return null
    if (sourceItemId.isEmpty()) return null
    return CatalogueSong(
        key = "${source.id}:$sourceItemId", source = source, id = sourceItemId, title = title, artist = artist,
        artistId = sourceArtistId, album = album, albumId = sourceAlbumId, duration = duration,
        cover = artwork?.takeIf { it.startsWith("http") }.orEmpty(), year = 0, track = trackNumber, disc = 0,
        format = format, explicit = false, libraryId = null, webUrl = webUrl,
    )
}


/** Only the current query is retained, in memory. A new account must never see old results. */
internal class SearchSession {
    private var key: Triple<String, List<Pair<String, ULong>>, Boolean>? = null
    var answers = SourceAnswers()
        private set
    var ui = SourceSearchUi()
        private set

    fun select(query: String, accounts: List<Pair<String, ULong>>, signedIn: Boolean): SourceAnswers {
        val next = Triple(query, accounts, signedIn)
        if (key != next) {
            key = next
            answers = SourceAnswers()
            ui = SourceSearchUi()
        }
        return answers
    }

    @Composable
    fun results(query: String): SourceAnswers {
        val accounts = accountsKey()
        val signedIn by Sources.appleSignedIn.collectAsState()
        val current = remember(query, accounts, signedIn) { select(query, accounts, signedIn) }
        var tick by remember(current) { mutableIntStateOf(0) }
        LaunchedEffect(current) {
            if (query.isBlank()) return@LaunchedEffect
            val resume = current.generation > 0
            if (resume && current.waiting.isEmpty() && current.shown.isNotEmpty() &&
                current.shown.all { it.error == null }) return@LaunchedEffect
            if (!resume) delay(350)
            val asked = Sources.searching(withContext(Dispatchers.IO) {
                runCatching { Sources.api.sources() }.getOrNull()
            } ?: Sources.list.value)
            val generation = current.begin(asked, android.os.SystemClock.uptimeMillis(), resume)
            tick++
            if (current.waiting.isEmpty()) return@LaunchedEffect
            launch { delay(SourceAnswers.PLACE_AFTER_MS); tick++ }
            current.waiting.toList().forEach { source ->
                launch {
                    val group = withContext(Dispatchers.IO) {
                        runCatching { Sources.api.searchSource(source.id, query) }.getOrNull()
                    }
                    if (group != null) current.arrive(generation, group)
                    else if (generation == current.generation) current.waiting.removeAll { it.id == source.id }
                    tick++
                }
            }
        }
        // Return a snapshot so in-place arrivals invalidate the caller in both styles.
        return remember(current, tick) {
            SourceAnswers().apply {
                begin(current.waiting, current.askedAt)
                shown.addAll(current.shown)
            }
        }
    }
}
