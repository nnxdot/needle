package fyi.nnx.needle.ui

import androidx.compose.runtime.key
import kotlinx.coroutines.coroutineScope
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.LibraryAdd
import androidx.compose.material.icons.rounded.QueuePlayNext
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.CatalogueAlbum
import fyi.nnx.needle.core.CatalogueArtist
import fyi.nnx.needle.core.CatalogueGroup
import fyi.nnx.needle.core.CataloguePlaylist
import fyi.nnx.needle.core.CatalogueShelf
import fyi.nnx.needle.core.CatalogueSong
import fyi.nnx.needle.core.CatalogueSource
import fyi.nnx.needle.core.CataloguePlaylistRow
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.core.SongSource
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/*
 * A source's music in the app's own pages (DESIGN parts 7 to 10, PHONES.md): its album, artist
 * and playlist in the app's album, artist and playlist pages; its group in Search; its shelves
 * at the end of Home; "More from <source>" on a library artist; a partly added album whole.
 */

// ---------- Albums and playlists the lists showed, by their tile's key (for their menus)

/** The source album whose page this is (its songs' menus need no "Go to album"). */
val LocalSourceAlbumHere = androidx.compose.runtime.compositionLocalOf<String?> { null }

object SourceItems {
    private val albums = java.util.concurrent.ConcurrentHashMap<String, CatalogueAlbum>()

    fun album(key: String): CatalogueAlbum? = albums[key]

    internal fun keep(album: CatalogueAlbum) {
        albums[SourceRowPrefix + album.key] = album
    }
}

/** A source's album as the app's album tile shows one (its menu knows it is a source's). */
fun CatalogueAlbum.tile(): Album = also { SourceItems.keep(it) }.asAlbum()

fun CatalogueAlbum.route() = Route.SourceAlbum(source.id, id, title, artist, cover, year)
fun CatalogueArtist.route() = Route.SourceArtist(source.id, id, name, cover)
fun CataloguePlaylist.route() = Route.SourcePlaylist(source.id, id, title, cover)

// ---------- Marks of library albums and artists

/** A library album's source, when all its songs come from one (and the marks are on). */
@Composable
fun albumSource(album: Album): SongSource? {
    if (!marksOn() || album.key.startsWith(SourceRowPrefix)) return null
    val index by SourceMarks.index.collectAsState()
    val key = remember(album.key) { runCatching { org.json.JSONArray(album.key) }.getOrNull() } ?: return null
    return index.album(key.optString(1), key.optString(0), album.songs.toInt())
}

/** A library artist's source, when all their songs come from one (and the marks are on). */
@Composable
fun artistSource(name: String, songs: Int): SongSource? {
    if (!marksOn()) return null
    val index by SourceMarks.index.collectAsState()
    return index.artist(name, songs)
}

// ---------- Loading a source's page

/** A source's page as it comes: still out, come, or failed with the source's sentence. */
sealed interface SourceLoad<out T> {
    data class Out(val since: Long) : SourceLoad<Nothing>
    data class Came<T>(val value: T) : SourceLoad<T>
    data class Failed(val sentence: String) : SourceLoad<Nothing>
}

/**
 * Asks a source for a page, off the main thread, each time the page opens (a page opened a
 * second time fills again). `retry()` asks once more.
 */
class SourcePage<T>(val load: SourceLoad<T>, val retry: () -> Unit)

@Composable
fun <T> rememberSourcePage(vararg keys: Any?, ask: () -> T): SourcePage<T> {
    var attempt by remember(*keys) { mutableIntStateOf(0) }
    val load by produceState<SourceLoad<T>>(SourceLoad.Out(android.os.SystemClock.uptimeMillis()), attempt, *keys) {
        value = SourceLoad.Out(android.os.SystemClock.uptimeMillis())
        value = offMain(ask).fold({ SourceLoad.Came(it) }, { SourceLoad.Failed(it.message?.ifBlank { null } ?: "The source did not answer.") })
    }
    return SourcePage(load) { attempt++ }
}

/** Whether 300 ms have passed since `since` (the app's rule for placeholders). */
@Composable
fun pastPlaceholderTime(since: Long): Boolean {
    var past by remember(since) { mutableStateOf(android.os.SystemClock.uptimeMillis() - since >= SourceAnswers.PLACE_AFTER_MS) }
    LaunchedEffect(since) {
        val left = SourceAnswers.PLACE_AFTER_MS - (android.os.SystemClock.uptimeMillis() - since)
        if (left > 0) delay(left)
        past = true
    }
    return past
}

/** A source page's own line when it has no rows: what the source gave, or its sentence and "Try again". */
@Composable
fun SourcePageLine(line: String, failed: Boolean, retry: (() -> Unit)?, web: Pair<String, String>? = null) {
    Column(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(line, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (failed && retry != null) FilledTonalButton(onClick = retry) {
                Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text("Try again")
            }
            web?.let { (label, url) -> TextButton(onClick = { openInBrowser(url) }) { Text(label) } }
        }
    }
}

/** "Open in <source>" for an item with its own page there. */
fun openIn(sourceName: String, url: String): Pair<String, String>? = url.takeIf { it.startsWith("https://") }?.let { "Open in $sourceName" to it }

// ---------- A source's album, in the app's album page

@Composable
fun SourceAlbumScreen(route: Route.SourceAlbum, open: (Route) -> Unit) {
    // Read again at once when the source's account changes (a sign-in or a sign-out).
    val page = rememberSourcePage(route, accountKey(route.source)) { Sources.api.album(route.source, route.id) }
    val load = page.load
    val came = (load as? SourceLoad.Came)?.value
    val songs = came?.songs.orEmpty()
    val rows = remember(came) { songs.map { it.asSong() } }
    val album = came?.album
    val name = Sources.named(route.source)?.name ?: album?.source?.name ?: route.source
    val title = (album?.title ?: route.title).ifBlank { "Unknown album" }
    val artist = album?.artist ?: route.artist
    val art = (album?.cover ?: route.cover).ifEmpty { null } ?: songs.firstNotNullOfOrNull { it.cover.ifEmpty { null } }
    val year = album?.year ?: route.year
    val playingNow = NeedleApp.instance.currentSong.collectAsState().value
    val state = rememberLazyListState()
    var menu by remember { mutableStateOf(false) }
    val wide = isWide()
    val playable = songs.any { it.playable }
    val buttons: (@Composable () -> Unit)? = if (!playable) null else {
        {
            PlayRow(rows, inline = wide, onPlay = { shuffle -> playSourceSongs(if (shuffle) songs.filter { it.playable }.shuffled() else songs) }) {
                // The rest of it into the library at once: one press.
                val missing = songs.filter { it.libraryId == null && it.playable }
                if (missing.isNotEmpty()) RoundAction(Icons.Rounded.LibraryAdd, "Add to library") { addSourceSongs(missing) }
            }
        }
    }
    if (menu && album != null) SourceAlbumSheet(album, songs, open) { menu = false }
    androidx.compose.runtime.CompositionLocalProvider(LocalSourceAlbumHere provides route.id) {
    DetailFrame(art, title, { state.headerScroll() }, if (album != null) ({ menu = true }) else null) {
        LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
            item {
                DetailHeader(
                    art, title, artist.ifBlank { null },
                    listOfNotNull(
                        // What it is, as its tile said, so the header does not change when it comes.
                        (album ?: SourceItems.album(SourceRowPrefix + "${route.source}:${route.id}"))?.release?.let(::releaseLabel) ?: "Album",
                        year.takeIf { it > 0 }?.toString(),
                        rows.takeIf { it.isNotEmpty() }?.let { sourceLength(it) },
                    ),
                    { state.headerScroll() },
                    onSub = album?.artistId?.takeIf { it.isNotEmpty() }?.let { id -> { open(Route.SourceArtist(route.source, id, artist)) } },
                    key = "album-${SourceRowPrefix}${route.source}:${route.id}",
                    buttons = buttons?.takeIf { wide },
                    // Its source's mark, also while it loads or when it failed.
                    source = album?.source ?: Sources.named(route.source)?.source,
                )
            }
            if (!wide && buttons != null) item { buttons() }
            when (load) {
                // Its own state: placeholders after 300 ms, never the library's empty state.
                is SourceLoad.Out -> item { if (pastPlaceholderTime(load.since)) Column { repeat(6) { SongPlaceholder() } } }
                is SourceLoad.Failed -> item { SourcePageLine(plainSourceError(name, load.sentence), failed = true, retry = page.retry) }
                is SourceLoad.Came -> if (songs.isEmpty()) {
                    item { SourcePageLine("$name gave no songs for this album.", failed = false, retry = null) }
                } else {
                    // Drawn once, whole.
                    songList(
                        rows, null, open, numbered = true,
                        onPlay = { i -> playSourceSongs(songs, i) },
                        isPlaying = { row -> playingNow != null && SourceSongs.of(row.id)?.let { playingNow.isPlayingAs(it) } ?: (playingNow.id == row.id) },
                    )
                    item {
                        Text(
                            listOfNotNull(year.takeIf { it > 0 }?.let { "Released $it" }, songsAndLength(rows)).joinToString("\n"),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = Edge, vertical = 20.dp),
                        )
                    }
                    // The album's tracks the source has only as music videos.
                    if (load.value.videos.isNotEmpty()) item { VideoShelf("Videos", load.value.videos) }
                }
            }
        }
    }
    }
}

/** Minutes, as the top of a page says them; nothing while a length is not known. */
private fun sourceLength(songs: List<Song>): String? {
    if (songs.any { it.duration <= 0 }) return null
    return collectionLength(songs.sumOf { it.duration }, compact = true)
}

// ---------- A source's playlist, in the app's playlist page

/** A playlist page's items in its own order: `rows`, else (an older core) its songs, then its videos. */
fun fyi.nnx.needle.core.CataloguePlaylistPage.items(): List<CataloguePlaylistRow> =
    rows.ifEmpty { songs.map { CataloguePlaylistRow.Song(it) } + videos.map { CataloguePlaylistRow.Video(it) } }

/** A long press can come from a shelf, before the playlist has even opened. */
internal fun allSourcePlaylistRows(playlist: CataloguePlaylist): List<CataloguePlaylistRow> = buildList {
    var index = 0u
    do {
        check(index < 200u) { "The source returned too many playlist pages." }
        val page = Sources.api.playlist(playlist.source.id, playlist.id, index++)
        addAll(page.items())
    } while (page.more)
}

/** "12 songs", "9 videos", or "3 songs · 9 videos": what a source's playlist holds, counted. */
fun playlistItemsLine(items: List<CataloguePlaylistRow>): String? {
    if (items.isEmpty()) return null
    val videos = items.count { it is CataloguePlaylistRow.Video }
    return songsAndVideos(items.size - videos, videos)
}

/** "3 songs", "2 videos", or "3 songs · 2 videos": a playlist header's and Up next's words. */
fun songsAndVideos(songs: Int, videos: Int): String = when {
    videos == 0 -> count(songs, "song")
    songs == 0 -> count(videos, "video")
    else -> "${count(songs, "song")} · ${count(videos, "video")}"
}

/**
 * Up next's top line: its songs and videos ("3 songs · 2 videos"), then its length when every
 * item is read (the first 200 are) and every length is known. Items not read yet count as songs.
 */
fun upNextLine(total: Int, read: List<Song>): String {
    val all = maxOf(total, read.size)
    val videos = read.count { it.isVideo }
    val words = songsAndVideos(all - videos, videos)
    if (all == 0 || all > read.size || read.any { it.duration <= 0 }) return words
    val minutes = kotlin.math.round(read.sumOf { it.duration } / 60).toInt()
    return "$words · " + if (minutes >= 60) "${minutes / 60} h ${minutes % 60} min" else if (minutes == 1) "1 minute" else "$minutes minutes"
}

@Composable
fun SourcePlaylistScreen(route: Route.SourcePlaylist, open: (Route) -> Unit) {
    val page = rememberSourcePage(route, accountKey(route.source)) { Sources.api.playlist(route.source, route.id, 0u) }
    val load = page.load
    val first = (load as? SourceLoad.Came)?.value
    // Later pages come at the end, so nothing shown moves: songs and videos alike, in order.
    var later by remember(first) { mutableStateOf(emptyList<CataloguePlaylistRow>()) }
    var complete by remember(first) { mutableStateOf(first?.more == false) }
    var unavailable by remember(first) { mutableStateOf(first?.unavailable ?: 0u) }
    LaunchedEffect(first) {
        var more = first?.more == true
        var at = 1u
        while (more && at < 20u) {
            val next = offMain { Sources.api.playlist(route.source, route.id, at) }.getOrNull() ?: break
            later = later + next.items()
            if (next.unavailable > 0u) unavailable = next.unavailable
            more = next.more
            complete = !more
            at++
        }
    }
    // One list in the playlist's own order: a video is a row like a song, with its small mark.
    val items = first?.items().orEmpty() + later
    val songs = remember(items) { items.mapNotNull { (it as? CataloguePlaylistRow.Song)?.song } }
    val videos = remember(items) { items.mapNotNull { (it as? CataloguePlaylistRow.Video)?.video } }
    val rows = remember(items) {
        items.map { item ->
            when (item) {
                is CataloguePlaylistRow.Song -> item.song.asSong()
                is CataloguePlaylistRow.Video -> item.video.asRow()
            }
        }
    }
    val playlist = first?.playlist
    val name = Sources.named(route.source)?.name ?: playlist?.source?.name ?: route.source
    val title = (playlist?.title ?: route.title).ifBlank { "Playlist" }
    val art = (playlist?.cover ?: route.cover).ifEmpty { null } ?: rows.firstNotNullOfOrNull { it.artwork }
    val playingNow = NeedleApp.instance.currentSong.collectAsState().value
    val state = rememberLazyListState()
    var menu by remember { mutableStateOf(false) }
    val wide = isWide()
    // Play and Shuffle: its rows in order, songs as songs and videos as videos.
    val buttons: (@Composable () -> Unit)? = if (songs.none { it.playable } && videos.isEmpty()) null else {
        { PlayRow(rows, inline = wide, onPlay = { shuffle -> playSourceRows(if (shuffle) items.shuffled() else items) }) }
    }
    if (menu && playlist != null) SourcePlaylistSheet(playlist, items.takeIf { complete }) { menu = false }
    DetailFrame(art, title, { state.headerScroll() }, if (playlist != null) ({ menu = true }) else null) {
        LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
            item {
                DetailHeader(
                    art, title, shownText(playlist?.owner),
                    listOfNotNull("Playlist", first?.let { playlistItemsLine(items) }),
                    { state.headerScroll() },
                    buttons = buttons?.takeIf { wide },
                    source = playlist?.source ?: Sources.named(route.source)?.source,
                )
            }
            if (!wide && buttons != null) item { buttons() }
            when (load) {
                is SourceLoad.Out -> item { if (pastPlaceholderTime(load.since)) Column { repeat(6) { SongPlaceholder() } } }
                is SourceLoad.Failed -> item { SourcePageLine(plainSourceError(name, load.sentence), failed = true, retry = page.retry) }
                is SourceLoad.Came -> if (items.isEmpty()) {
                    // Only when it holds nothing at all (no song and no video).
                    item { SourcePageLine("$name gave nothing for this playlist.", failed = false, retry = null) }
                } else {
                    songList(
                        rows, null, open, numbered = false,
                        // The page's rows from the one tapped, in order (the core's mixed queue).
                        onPlay = { i -> playSourceRows(items, i) },
                        isPlaying = { row ->
                            playingNow != null && (
                                SourceVideoRows.of(row.id)?.let { v -> playingNow.isVideo && playingNow.title == v.title && playingNow.artist == v.artist }
                                    ?: SourceSongs.of(row.id)?.let { playingNow.isPlayingAs(it) }
                                    ?: (playingNow.id == row.id)
                                )
                        },
                    )
                    if (unavailable > 0u) item {
                        Text(
                            if (unavailable == 1u) "1 item is not available" else "${number(unavailable.toLong())} items are not available",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = Edge, vertical = 20.dp),
                        )
                    }
                }
            }
        }
    }
}

// ---------- A source's artist, in the app's artist page

@Composable
fun SourceArtistScreen(route: Route.SourceArtist, open: (Route) -> Unit) {
    val page = rememberSourcePage(route, accountKey(route.source)) { Sources.api.artist(route.source, route.id) }
    val load = page.load
    val came = (load as? SourceLoad.Came)?.value
    val source = Sources.named(route.source)
    val sourceName = source?.name ?: came?.artist?.source?.name ?: route.source
    val songs = came?.songs.orEmpty()
    val rows = remember(came) { songs.map { it.asSong() } }
    val playingNow = NeedleApp.instance.currentSong.collectAsState().value
    val artist = came?.artist
    val name = (artist?.name ?: route.name).ifBlank { "Unknown artist" }
    val art = (artist?.cover ?: route.cover).ifEmpty { null } ?: came?.albums?.firstNotNullOfOrNull { it.cover.ifEmpty { null } }
    // Play and Shuffle: all their songs (a few requests, in the background); those that play.
    fun playAll(shuffle: Boolean) {
        showMessage(if (shuffle) "Shuffling $name…" else "Playing $name…")
        NeedleApp.instance.scope.launch {
            offMain { Sources.api.artistSongs(route.source, route.id) }
                .onSuccess { all ->
                    val list = all.filter { it.playable }.ifEmpty { songs.filter { it.playable } }
                    playSourceSongs(if (shuffle) list.shuffled() else list)
                }
                .onFailure { showMessage(plainSourceError(sourceName, it.message ?: "")) }
        }
    }
    var menu by remember { mutableStateOf(false) }
    if (menu && artist != null) SourceArtistSheet(artist) { menu = false }
    // Albums as the source gives them; singles and EPs with their label, then "Appears on".
    val albums = remember(came) { came?.albums.orEmpty().map { it.tile() } }
    ArtistLayout(
        name = name,
        art = art,
        logo = null,
        albumCount = came?.let { it.albums.size + it.singles.size },
        top = rows,
        isPlaying = { row -> playingNow != null && SourceSongs.of(row.id)?.let { playingNow.isPlayingAs(it) } ?: (playingNow.id == row.id) },
        playTop = { i -> playSourceSongs(songs, i) },
        buttons = if (came == null || songs.none { it.playable }) null else ArtistActions(
            onPlay = { playAll(false) },
            onShuffle = { playAll(true) },
            onRadio = if (source?.canRadio == true && songs.isNotEmpty()) ({ sourceRadio(route.source, "artist", route.id, name) }) else null,
            blend = false,
        ),
        latest = null,
        albums = albums,
        openAlbum = { a -> SourceItems.album(a.key)?.let { open(it.route()) } },
        menu = if (artist != null) ({ menu = true }) else null,
        open = open,
        source = artist?.source,
        instead = when (load) {
            is SourceLoad.Out -> ({ if (pastPlaceholderTime(load.since)) Column { repeat(5) { SongPlaceholder() } } })
            is SourceLoad.Failed -> ({ SourcePageLine(plainSourceError(sourceName, load.sentence), failed = true, retry = page.retry, web = null) })
            is SourceLoad.Came -> if (songs.isEmpty() && load.value.albums.isEmpty() && load.value.singles.isEmpty()) {
                { SourcePageLine("$sourceName gave nothing for this artist.", failed = false, retry = null, web = openIn(sourceName, load.value.artist.webUrl)) }
            } else null
        },
        after = {
            if (came != null) {
                albumShelf("Singles and EPs", came.singles, open)
                albumShelf("Appears on", came.appearsOn, open)
                if (came.videos.isNotEmpty() && fyi.nnx.needle.video.VideoClock.offered()) {
                    item(span = { GridItemSpan(maxLineSpan) }) { VideoShelf("Videos", came.videos, Modifier.bleed(Edge)) }
                }
            }
        },
    )
}

/** A shelf of a source's albums on an artist page, in the page's own grid. */
private fun LazyGridScope.albumShelf(title: String, albums: List<CatalogueAlbum>, open: (Route) -> Unit) {
    if (albums.isEmpty()) return
    item(span = { GridItemSpan(maxLineSpan) }) { SectionHeader(title, top = 12.dp) }
    items(albums.size) { i ->
        val album = albums[i]
        AlbumTile(album.tile(), Modifier.entrance(i), open) { open(album.route()) }
    }
}

/** A radio from a source's song, artist or album, where the source has one. */
fun sourceRadio(source: String, kind: String, id: String, name: String) {
    showMessage("Tuning in…")
    NeedleApp.instance.scope.launch {
        offMain { Sources.api.radio(source, kind, id) }
            .onSuccess { songs -> if (songs.isEmpty()) showMessage("The source has no radio for this.") else playSourceSongs(songs) }
            .onFailure { showMessage(it.message ?: "Could not start the radio") }
    }
}

// ---------- A library album, whole (DESIGN part 10)

/** A library album whose songs came from a source: the source's whole album in track order. */
class WholeAlbum(
    val source: SongSource,
    /** The rows in their places: the library's own, and the source's for those not added. */
    val rows: List<Song>,
    /** The source's songs for the rows, in order (with their library ids where added). */
    private val songs: List<CatalogueSong>,
    /** The rows wait for the source's answer (at most 1.5 s): the list is drawn once, whole. */
    val holding: Boolean,
    /** Still asking after the wait: a quiet line under the library's rows. */
    internal val waiting: Boolean,
    private val playingNow: Song?,
) {
    val missing: List<CatalogueSong> get() = songs.filter { it.libraryId == null && it.playable }

    val isPlaying: (Song) -> Boolean = { row ->
        playingNow != null && (playingNow.id == row.id || SourceSongs.of(row.id)?.let { playingNow.isPlayingAs(it) } == true)
    }

    fun playFrom(i: Int) {
        if (songs.isEmpty()) playSongs(rows.map { it.id }, i) else playSourceSongs(songs, i)
    }

    fun play(shuffle: Boolean) {
        if (songs.isEmpty()) playSongs(rows.map { it.id }.let { if (shuffle) it.shuffled() else it })
        else playSourceSongs(if (shuffle) songs.filter { it.playable }.shuffled() else songs)
    }

    /** Under the rows: "Add the rest to library" (one press), or the quiet line while it comes. */
    fun restLine(scope: LazyListScope) {
        val rest = missing
        when {
            waiting -> scope.item {
                Text("Getting the rest of this album from ${source.name}…", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = Edge, vertical = 12.dp))
            }
            rest.isNotEmpty() -> scope.item {
                Column(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(
                        "${count(rest.size, "song")} of this album ${if (rest.size == 1) "is" else "are"} not in your library.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FilledTonalButton(onClick = { addSourceSongs(rest) }) { Text("Add the rest to library") }
                }
            }
        }
    }
}

/** The first catalogue source a list of library songs came from (Apple Music, a plugin). */
private fun catalogueSourceOf(songs: List<Song>): SongSource? =
    songs.firstNotNullOfOrNull { s -> s.source?.takeIf { it.kind == "catalogue" || it.kind == "built_in" } }

/** Only replace a partial library list with a release that contains every saved track. */
internal fun verifiedAlbumTracks(
    source: String,
    saved: List<Song>,
    releaseId: String,
    offered: List<CatalogueSong>,
): List<CatalogueSong>? {
    if (saved.isEmpty() || releaseId.isBlank() || saved.any { it.source?.id != source }) return null
    if (saved.any { it.sourceAlbumId.isNotBlank() && it.sourceAlbumId != releaseId }) return null
    if (offered.any { it.source.id != source }) return null
    val byLibrary = saved.associateBy { it.id }
    val byProvider = saved.filter { it.sourceItemId.isNotBlank() }.associateBy { it.sourceItemId }
    val seen = mutableSetOf<String>()
    val matched = offered.map { track ->
        val own = byProvider[track.id] ?: track.libraryId?.let(byLibrary::get)
        if (own == null) track else {
            seen += own.id
            track.copy(libraryId = own.id)
        }
    }
    return matched.takeIf { seen.size == saved.size }
}

/**
 * A library album whose songs came from a source: the source is asked (once, when the page
 * opens; only a source that is on and may be asked) for the whole album. Null for an album of
 * the phone's own songs, or when the source has nothing more.
 */
@Composable
fun rememberWholeAlbum(album: Album, songs: List<Song>?): WholeAlbum? {
    val source = remember(songs) { songs?.let(::catalogueSourceOf) }
    val appleIn by Sources.appleSignedIn.collectAsState()
    val list by Sources.list.collectAsState()
    val on = source != null && list.any { it.id == source.id && it.canAlbum && Sources.mayAsk(it, appleIn) }
    val saved = songs.orEmpty()
    val account = source?.let { accountKey(it.id) }
    val request = remember(album.key, saved, account, on) { Any() }
    val startedAt = remember(request) { android.os.SystemClock.uptimeMillis() }
    var answer by remember(request) { mutableStateOf<List<CatalogueSong>?>(null) }
    var done by remember(request) { mutableStateOf(false) }
    var waited by remember(request) { mutableStateOf(false) }
    LaunchedEffect(request) {
        if (!on || saved.any { it.source?.id != source.id }) { done = true; return@LaunchedEffect }
        launch { delay(1500); waited = true }
        answer = offMain {
            // Older library imports may have no release id. Never use a title-only hit:
            // e.g. a tribute recording can have the original album's name.
            val ids = saved.map { it.sourceAlbumId }.filter { it.isNotBlank() }.distinct()
            if (ids.size > 1) return@offMain null
            val releaseId = ids.singleOrNull() ?: run {
                if (album.title.isBlank() || album.artist.isBlank()) return@offMain null
                Sources.api.search("${album.title} ${album.artist}")
                    .firstOrNull { it.source.id == source.id }?.albums
                    ?.firstOrNull { it.title.trim().equals(album.title.trim(), true) && it.artist.trim().equals(album.artist.trim(), true) }
                    ?.id ?: return@offMain null
            }
            val page = Sources.api.album(source.id, releaseId)
            if (page.album.source.id != source.id || page.album.id != releaseId) return@offMain null
            verifiedAlbumTracks(source.id, saved, releaseId, page.songs)
        }.getOrNull()
        done = true
    }
    if (source == null || songs == null) return null
    val playingNow = NeedleApp.instance.currentSong.collectAsState().value
    val whole = answer
    // No network, nothing found: the library's part alone, with no error.
    if (done && (whole == null || whole.none { it.libraryId == null })) return null
    if (!done) {
        val hold = !waited && android.os.SystemClock.uptimeMillis() - startedAt < 1500
        return WholeAlbum(source, songs, emptyList(), holding = hold, waiting = !hold, playingNow = playingNow)
    }
    val own = songs.associateBy { it.id }
    val rows = whole!!.map { s -> s.libraryId?.let { own[it] } ?: s.asSong() }
    return WholeAlbum(source, rows, whole, holding = false, waiting = false, playingNow = playingNow)
}

// ---------- "More from <source>" on a library artist (DESIGN part 10)

/** What one source has of an artist that the library does not. */
class MoreFrom(val source: CatalogueSource, val songs: List<CatalogueSong>, val albums: List<CatalogueAlbum>)

/**
 * A library artist's page opened: each source their library songs came from is asked (once,
 * now) for the rest of the artist. No network: the library's part alone, with no error.
 */
@Composable
fun rememberMoreFromSources(name: String, top: List<Song>?, albums: List<Album>?): List<MoreFrom> {
    val appleIn by Sources.appleSignedIn.collectAsState()
    val list by Sources.list.collectAsState()
    val from = remember(top, list, appleIn) {
        val ids = top.orEmpty().mapNotNull { s -> s.source?.takeIf { it.kind == "catalogue" || it.kind == "built_in" }?.id }.toSet()
        list.filter { it.id in ids && it.canArtist && Sources.mayAsk(it, appleIn) }
    }
    val more by produceState(emptyList<MoreFrom>(), name, from, top != null, albums != null) {
        if (top == null || albums == null || from.isEmpty()) return@produceState
        val ownTitles = top.map { it.title.lowercase() }.toSet()
        val ownAlbums = albums.map { it.title.lowercase() }.toSet()
        value = from.mapNotNull { source ->
            offMain {
                val found = Sources.api.search(name).firstOrNull { it.source.id == source.id }?.artists.orEmpty()
                val artist = found.firstOrNull { it.name.equals(name, true) } ?: return@offMain null
                val page = Sources.api.artist(source.id, artist.id)
                val songs = page.songs.filter { it.libraryId == null && it.title.lowercase() !in ownTitles }
                val rest = (page.albums + page.singles).filter { it.title.lowercase() !in ownAlbums }
                MoreFrom(source, songs, rest).takeIf { songs.isNotEmpty() || rest.isNotEmpty() }
            }.getOrNull()
        }
    }
    return more
}

/** Under a library artist's own parts: one group per source, in the page's own rows and tiles. */
fun LazyGridScope.moreFromSources(more: List<MoreFrom>, open: (Route) -> Unit) {
    more.forEach { m ->
        item(key = "more-${m.source.id}", span = { GridItemSpan(maxLineSpan) }) {
            // The page's own section title (in line with "Albums"), its one action under it.
            Column(Modifier.fillMaxWidth().padding(top = 20.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SourceMark(m.source.source, 18.dp)
                    Text("More from ${m.source.name}", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
                }
                if (m.songs.any { it.playable }) TextButton(onClick = { addSourceSongs(m.songs.filter { it.playable }) }, modifier = Modifier.padding(start = 14.dp)) { Text("Add these songs to library") }
            }
        }
        if (m.songs.isNotEmpty()) {
            val rows = m.songs.take(5).map { it.asSong() }
            item(key = "more-songs-${m.source.id}", span = { GridItemSpan(maxLineSpan) }) {
                val playingNow = NeedleApp.instance.currentSong.collectAsState().value
                Column(Modifier.bleed(Edge)) {
                    rows.forEachIndexed { i, row ->
                        SongRow(row, playingNow?.isPlayingAs(m.songs[i]) == true, open, place = rows.place(i)) { playSourceSongs(m.songs, i) }
                    }
                }
            }
        }
        items(m.albums.size, key = { "more-album-${m.source.id}-${m.albums[it].id}" }) { i ->
            val album = m.albums[i]
            AlbumTile(album.tile(), Modifier, open) { open(album.route()) }
        }
    }
}

// ---------- Tiles

/** A source's artist: their picture in a circle, the name under it (the library's artist tile). */
@Composable
fun SourceArtistTile(artist: CatalogueArtist, modifier: Modifier, open: (Route) -> Unit, lit: String? = null) {
    val interaction = remember { MutableInteractionSource() }
    Column(
        modifier.pressScale(interaction).clickable(interactionSource = interaction, indication = null) { open(artist.route()) },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // At the tile's real pixel size (A11): a source's small copy is asked again larger.
        androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxWidth().aspectRatio(1f)) {
            val px = with(androidx.compose.ui.platform.LocalDensity.current) { maxWidth.roundToPx() }
            val link = artist.cover.ifEmpty { null }?.let { coverLinkAt(it, px) ?: it }
            Cover(link, Modifier.fillMaxSize(), artistShape(), seed = artist.name, alignment = ArtistFace)
        }
        Text(
            litText(artist.name.ifBlank { "Unknown artist" }, lit, MaterialTheme.colorScheme.primary),
            style = MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 8.dp),
        )
    }
}

/** A source's playlist: its cover, its name, its owner (the library's tile look). */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun SourcePlaylistTile(playlist: CataloguePlaylist, modifier: Modifier, open: (Route) -> Unit, lit: String? = null) {
    val interaction = remember { MutableInteractionSource() }
    var menu by remember { mutableStateOf(false) }
    if (menu) SourcePlaylistSheet(playlist, null) { menu = false }
    Column(modifier.pressScale(interaction).combinedClickable(interactionSource = interaction, indication = null, onClick = { open(playlist.route()) }, onLongClick = { menu = true })) {
        Cover(playlist.cover.ifEmpty { null }, Modifier.fillMaxWidth().aspectRatio(1f), seed = playlist.title)
        Text(litText(playlist.title.ifBlank { "Playlist" }, lit, MaterialTheme.colorScheme.primary), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            SongMark(playlist.source)
            Text(shownText(playlist.owner) ?: "Playlist", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** A source's song as a tile on a shelf: a press plays it and the songs after it. */
@Composable
fun SourceSongTile(songs: List<CatalogueSong>, i: Int, modifier: Modifier) {
    val song = songs[i]
    val interaction = remember { MutableInteractionSource() }
    Column(modifier.pressScale(interaction).clickable(interactionSource = interaction, indication = null) { playSourceSongs(songs, i) }) {
        Cover(song.cover.ifEmpty { null }, Modifier.fillMaxWidth().aspectRatio(1f), seed = song.album + song.artist)
        Text(song.title, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            SongMark(song.source)
            Text(song.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

// ---------- Search: one group per source (the shape Search has since 2.0.7)

/** A source group's parts opened with "All N" (source id + part). */
class SourceSearchUi {
    val expanded = androidx.compose.runtime.mutableStateListOf<String>()
}

/** The quiet blocks a source still searching shows (no spinner, no motion). */
@Composable
private fun Quiet(modifier: Modifier) = Box(modifier.clip(RoundedCornerShape(6.dp)).background(MaterialTheme.colorScheme.surfaceContainer))

/**
 * Search: one group for each source that answered, after the library's own results; a source
 * still out shows its head and quiet rows once 300 ms have passed. A group comes in once with
 * one short fade (none with Reduce motion); nothing above it moves.
 */
fun LazyGridScope.sourceGroups(
    shown: List<CatalogueGroup>,
    placeholders: List<CatalogueSource>,
    ui: SourceSearchUi,
    lit: String?,
    reduce: Boolean,
    open: (Route) -> Unit,
) {
    val fade = if (reduce) null else tween<Float>(150)
    shown.forEach { group ->
        val id = group.source.id
        item(key = "src-head-$id", span = { GridItemSpan(maxLineSpan) }) {
            Box(Modifier.animateItem(fadeInSpec = fade, placementSpec = null, fadeOutSpec = null).bleed(16.dp)) { GroupHead(group.source) }
        }
        group.error?.let { error ->
            item(key = "src-error-$id", span = { GridItemSpan(maxLineSpan) }) {
                Text(plainSourceError(group.source.name, error), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.animateItem(fadeInSpec = fade, placementSpec = null, fadeOutSpec = null).padding(horizontal = 4.dp, vertical = 8.dp))
            }
            return@forEach
        }
        if (!group.hasAny()) {
            item(key = "src-none-$id", span = { GridItemSpan(maxLineSpan) }) {
                Text("Nothing on ${group.source.name} for this.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 4.dp, vertical = 8.dp))
            }
            return@forEach
        }
        val songsOpen = "$id/songs" in ui.expanded
        if (group.songs.isNotEmpty()) {
            item(key = "src-songs-title-$id", span = { GridItemSpan(maxLineSpan) }) {
                Box(Modifier.animateItem(fadeInSpec = fade, placementSpec = null, fadeOutSpec = null).bleed(16.dp)) {
                    PartTitle("Songs", group.songs.size, 5, songsOpen) { ui.toggle("$id/songs") }
                }
            }
            val list = if (songsOpen) group.songs else group.songs.take(5)
            val rows = list.map { it.asSong() }
            items(list.size, key = { "src-song-$id-${list[it].key}" }, span = { GridItemSpan(maxLineSpan) }) { i ->
                val playingNow = NeedleApp.instance.currentSong.collectAsState().value
                Box(Modifier.animateItem(fadeInSpec = fade, placementSpec = null, fadeOutSpec = null).bleed(16.dp)) {
                    SongRow(rows[i], playingNow?.isPlayingAs(list[i]) == true, open, place = rows.place(i), lit = lit) { playSourceSongs(list, i) }
                }
            }
        }
        shelfPart(id, "Albums", group.albums, ui, fade) { album, w -> AlbumTile(album.tile(), Modifier.width(w), open, lit = lit) { open(album.route()) } }
        shelfPart(id, "Artists", group.artists, ui, fade, round = true) { artist, w -> SourceArtistTile(artist, Modifier.width(w), open, lit) }
        shelfPart(id, "Playlists", group.playlists, ui, fade) { playlist, w -> SourcePlaylistTile(playlist, Modifier.width(w), open, lit) }
        // Music videos: a kind of their own (never in Songs), as wide tiles.
        if (fyi.nnx.needle.video.VideoClock.offered()) {
            val videos = group.videos
            shelfPart(id, "Videos", videos, ui, fade, wide = true) { video, w -> VideoTile(videos, videos.indexOf(video), Modifier.width(w)) }
        }
    }
    placeholders.filter { p -> shown.none { it.source.id == p.id } }.forEach { source ->
        item(key = "src-wait-${source.id}", span = { GridItemSpan(maxLineSpan) }) {
            Column(Modifier.bleed(16.dp)) {
                GroupHead(source)
                repeat(5) {
                    Row(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        Quiet(Modifier.size(48.dp))
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Quiet(Modifier.fillMaxWidth(0.55f).height(12.dp))
                            Quiet(Modifier.fillMaxWidth(0.3f).height(10.dp))
                        }
                    }
                }
                Row(Modifier.padding(horizontal = Edge, vertical = 12.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    repeat(3) { Quiet(Modifier.size(if (isWide()) 176.dp else 148.dp)) }
                }
            }
        }
    }
}

private fun SourceSearchUi.toggle(part: String) {
    if (part in expanded) expanded.remove(part) else expanded.add(part)
}

/** A part of a source's group shown as a shelf (Albums, Artists, Playlists), with "All N ›". */
private fun <T> LazyGridScope.shelfPart(
    id: String,
    title: String,
    list: List<T>,
    ui: SourceSearchUi,
    fade: androidx.compose.animation.core.FiniteAnimationSpec<Float>?,
    round: Boolean = false,
    wide: Boolean = false,
    tile: @Composable (T, Dp) -> Unit,
) {
    if (list.isEmpty()) return
    val part = "$id/${title.lowercase()}"
    item(key = "src-$part", span = { GridItemSpan(maxLineSpan) }) {
        val all = part in ui.expanded
        Column(Modifier.animateItem(fadeInSpec = fade, placementSpec = null, fadeOutSpec = null).bleed(16.dp)) {
            PartTitle(title, list.size, 8, all) { ui.toggle(part) }
            val w = if (wide) videoTileWidth() else if (round) (if (isWide()) 132.dp else 112.dp) else (if (isWide()) 176.dp else 148.dp)
            if (all) {
                // All of them, in whole lines, as the app's grids.
                androidx.compose.foundation.layout.FlowRow(
                    Modifier.padding(horizontal = Edge),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) { list.forEach { tile(it, w) } }
            } else {
                LazyRow(contentPadding = PaddingValues(horizontal = Edge), horizontalArrangement = Arrangement.spacedBy(if (round) 18.dp else 16.dp)) {
                    items(list.take(8)) { tile(it, w) }
                }
            }
        }
    }
}

/** A part's small title in a source's group, with "All N ›" when it shows fewer than it found. */
@Composable
private fun PartTitle(title: String, total: Int, shows: Int, open: Boolean, toggle: () -> Unit) {
    ShelfTitle(title, null, more = if (open) "Fewer" else "All $total ›", onMore = if (total > shows) toggle else null)
}

/** A source's group's head in Search: its mark and name, and where its songs play from. */
@Composable
private fun GroupHead(source: CatalogueSource) {
    Column(Modifier.fillMaxWidth().padding(start = Edge, end = 16.dp, top = 28.dp, bottom = 2.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            SourceMark(source.source, 20.dp, tint = MaterialTheme.colorScheme.onSurface)
            Text(source.name, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
        }
        Text(
            if (source.streamOnly) "Plays from ${source.name}. Not in your library." else "Not in your library until you add it.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 2.dp),
        )
    }
}

// ---------- Home: each source's shelves, at the end of Home

/**
 * Each source's home shelves, asked when Home opens (only sources that may be asked), again at
 * once after a sign-in or a sign-out (its `account_changes`), and with Try again. A load that
 * fails, or comes back empty, keeps that source's last good shelves (of the same account) and
 * says so in one plain line; while the source asks Needle to wait, Home tries again by itself
 * each minute.
 */
@Composable
fun rememberSourceHome(active: Boolean = true): SourceHome {
    val appleIn by Sources.appleSignedIn.collectAsState()
    val list by Sources.list.collectAsState()
    val read by Sources.read.collectAsState()
    val asking = remember(list, appleIn) { list.filter { it.canHome && Sources.mayAsk(it, appleIn) }.distinctBy { it.id } }
    val accounts = asking.map { Triple(it.id, it.accountChanges, it.signedIn) }
    var tries by remember { mutableIntStateOf(0) }
    val retry: () -> Unit = remember { { Sources.refresh(); tries += 1 } }
    // Plugins can finish starting after the first library notification.
    if (active) LaunchedEffect(Unit) { Sources.refresh(); Sources.refreshSoon() }
    return key(accounts, read) {
        val initial = SourceHome(SourceHomeKeep.kept(asking), loading = !read || asking.isNotEmpty(),
            on = asking.isNotEmpty(), retry = retry, sources = asking)
        val home by produceState(initial, tries, active) {
            if (!active) return@produceState
            value = initial
            if (!read || asking.isEmpty()) return@produceState
            val api = Sources.api
            val videos = fyi.nnx.needle.video.VideoClock.offered()
            loadSourceHomes(asking, videos, api::home, { source ->
                (api.sources().firstOrNull { it.id == source.id } ?: source).restingSeconds.toInt()
            }) { shelves, troubles, pending ->
                value = SourceHome(shelves, pending, true, troubles, retry, asking)
            }
            value.troubles.filter { it.rest }.minOfOrNull { it.againMs }?.let { wait ->
                delay(wait)
                tries++
            }
        }
        home
    }
}

/** Each request runs independently. Publish on the caller's dispatcher in source order. */
internal suspend fun loadSourceHomes(
    sources: List<CatalogueSource>,
    videos: Boolean,
    fetch: (String) -> List<CatalogueShelf>,
    restOf: (CatalogueSource) -> Int,
    publish: (List<Pair<CatalogueSource, CatalogueShelf>>, List<SourceTrouble>, Boolean) -> Unit,
) = coroutineScope {
    var pending = sources.size
    val failures = mutableMapOf<String, SourceTrouble>()
    sources.forEach { source ->
        launch {
            val resting = offMain { restOf(source) }.getOrDefault(0)
            if (resting > 0) {
                failures[source.id] = SourceTrouble(source, "", resting)
            } else {
                val result = offMain { fetch(source.id) }
                val visible = result.getOrNull().orEmpty().filter { it.hasAny(videos) }
                if (visible.isNotEmpty()) SourceHomeKeep.keep(source, visible)
                result.exceptionOrNull()?.let {
                    val seconds = offMain { restOf(source) }.getOrDefault(0)
                    failures[source.id] = SourceTrouble(source, it.message.orEmpty(), seconds)
                }
            }
            pending--
            publish(SourceHomeKeep.kept(sources), sources.mapNotNull { failures[it.id] }, pending > 0)
        }
    }
}

/** Each source's last good Home shelves in this run, by its id and account (a sign-in or a sign-out throws them away). */
object SourceHomeKeep {
    private data class Snapshot(val account: ULong, val signedIn: Boolean, val shelves: List<CatalogueShelf>)
    private val kept = java.util.concurrent.ConcurrentHashMap<String, Snapshot>()

    fun keep(source: CatalogueSource, shelves: List<CatalogueShelf>) {
        kept[source.id] = Snapshot(source.accountChanges, source.signedIn, shelves)
    }

    fun of(source: CatalogueSource): List<CatalogueShelf>? = kept[source.id]?.takeIf {
        it.account == source.accountChanges && it.signedIn == source.signedIn
    }?.shelves

    fun kept(sources: List<CatalogueSource>): List<Pair<CatalogueSource, CatalogueShelf>> =
        sources.flatMap { s -> of(s).orEmpty().map { s to it } }
}

/** A shelf with something in it. */
fun CatalogueShelf.hasAny(videosEnabled: Boolean = true) = songs.isNotEmpty() || albums.isNotEmpty() || artists.isNotEmpty() || playlists.isNotEmpty() || (videosEnabled && videos.isNotEmpty())

/**
 * Why a source's Home did not load: its words, and whether it asked Needle to wait (too many
 * requests, try later), when Home tries again by itself.
 */
class SourceTrouble(val source: CatalogueSource, error: String, restSeconds: Int = 0) {
    /** The seconds the source rests (the core's), 0 when it did not say. */
    val seconds: Int = restSeconds.coerceAtLeast(0)
    val rest: Boolean = seconds > 0 || isRestError(error)
    /** When the wait ends (uptime ms), for the line's seconds. */
    val until: Long = monoMs() + (if (seconds > 0) seconds * 1000L else 0L)
    val line: String = if (seconds > 0) restLineFor(source.name, seconds) else homeTroubleLine(source.name, error)
    /** When Home asks again by itself: as the wait ends, else in a minute. */
    val againMs: Long = if (seconds > 0) seconds * 1000L + 500L else AGAIN_MS

    companion object {
        /** How long Home waits before it asks a resting source again when it did not say how long. */
        const val AGAIN_MS = 60_000L
    }
}

/** A steady clock in ms (the JVM's own: the unit tests read it too). */
fun monoMs(): Long = System.nanoTime() / 1_000_000

/** "YouTube Music asked Needle to wait. Try again in 42 s." (the core's words for a rest). */
fun restLineFor(name: String, seconds: Int): String = "$name asked Needle to wait. Try again in $seconds s."

/** Whether a source's error asks Needle to wait (a rest), not a failure. */
fun isRestError(error: String): Boolean {
    val e = error.lowercase()
    return listOf("too many", "try again later", "try in a while", "try again in", "wait", "rate limit", "429", "slow down").any { it in e }
}

/** The one plain line for a source's Home that did not load (its own sentence for anything else). */
fun homeTroubleLine(name: String, error: String): String = when {
    isRestError(error) -> "$name asked Needle to wait. Home loads again by itself."
    "could not reach" in error.lowercase() || "network" in error.lowercase() || "connect" in error.lowercase() -> "$name cannot be reached. Check the network."
    else -> "$name's Home did not load."
}

/**
 * Each source's shelves for Home, and whether a source's Home is still being read (Home shows no
 * "no music yet" block meanwhile). `full`: the shelves with something in them. `on`: a catalogue
 * source is on (Home is never the empty library's welcome then). `troubles`: the sources whose
 * Home did not load, each with its line; `retry` asks them all again.
 */
class SourceHome(
    val shelves: List<Pair<CatalogueSource, CatalogueShelf>>,
    val loading: Boolean,
    val on: Boolean = false,
    val troubles: List<SourceTrouble> = emptyList(),
    val retry: () -> Unit = {},
    val sources: List<CatalogueSource> = emptyList(),
) {
    val full: Boolean get() = shelves.any { (_, s) -> s.hasAny() }
}

/** The lines of the sources whose Home did not load: each in plain words, with Try again (none while it waits by itself). */
fun LazyListScope.sourceTroubles(home: SourceHome) {
    home.troubles.forEach { t ->
        item(key = "source-trouble/${t.source.id}") {
            var line by remember(t) { mutableStateOf(t.line) }
            if (t.seconds > 0) LaunchedEffect(t) {
                while (true) {
                    val left = ((t.until - monoMs() + 999) / 1000).toInt()
                    if (left <= 0) break
                    line = restLineFor(t.source.name, left)
                    delay(1000)
                }
            }
            Row(Modifier.fillMaxWidth().padding(start = Edge, end = 8.dp, top = 22.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                if (!t.rest) TextButton(onClick = home.retry) { Text("Try again") }
            }
        }
    }
}

/** A source's shelf: the app's own shelf, its title with the source's mark. */
fun LazyListScope.sourceShelves(shelves: List<Pair<CatalogueSource, CatalogueShelf>>, open: (Route) -> Unit) {
    val asked = HashSet<String>()
    shelves.forEachIndexed { index, (source, shelf) ->
        val key = "${source.id}/$index/${shelf.title}"
        if (!shelf.hasAny()) return@forEachIndexed
        // A source that signs in on its service's own page, signed out: one quiet line above
        // its first shelf (its Home is the plain one until then).
        if (source.webSignIn != null && !source.signedIn && asked.add(source.id)) {
            item(key = "source-sign-in/${source.id}") {
                val states by WebSignIns.states.collectAsState()
                val busy = states[source.id]?.signingIn == true
                Column {
                Row(Modifier.fillMaxWidth().padding(start = Edge, end = 8.dp, top = 22.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "Your own ${source.name} Home, after you sign in",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(enabled = !busy, onClick = { WebSignIns.start(source) }) { Text(if (busy) "Signing in…" else "Sign in…") }
                }
                // Why the last try did not work, here where the listener is (not only in
                // Settings), until the next try.
                signInLine(source, states[source.id])?.let { line ->
                    Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(start = Edge, end = 16.dp))
                }
                }
            }
        }
        item(key = "source-shelf-title/$key") {
            Row(Modifier.fillMaxWidth().padding(start = Edge, end = 8.dp, top = 26.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(shelf.title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, modifier = Modifier.semantics { heading() })
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                        SourceMark(source.source, 14.dp)
                        Text(source.name, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
        item(key = "source-shelf/$key") {
            val tile = if (isWide()) 176.dp else 148.dp
            LazyRow(contentPadding = PaddingValues(horizontal = Edge), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                if (fyi.nnx.needle.video.VideoClock.offered()) items(shelf.videos.size) { i -> VideoTile(shelf.videos, i, Modifier.width(tile * 1.6f)) }
                items(shelf.songs.size) { i -> SourceSongTile(shelf.songs, i, Modifier.width(tile)) }
                items(shelf.albums) { album -> AlbumTile(album.tile(), Modifier.width(tile), open) { open(album.route()) } }
                items(shelf.playlists) { p -> SourcePlaylistTile(p, Modifier.width(tile), open) }
                items(shelf.artists) { a -> SourceArtistTile(a, Modifier.width(if (isWide()) 132.dp else 112.dp), open) }
            }
        }
    }
}

// ---------- Menus

/**
 * The menu of a source's song that is not in the library: Play, Add to library, Open in
 * <source>, Start radio where the source has one, Go to its album and artist on the source.
 * No Keep, no Save, no file rows for a stream-only source (the core says so for library rows).
 */
@Composable
fun ColumnScope.SourceSongMenuRows(song: CatalogueSong, open: ((Route) -> Unit)?, act: (Boolean, () -> Unit) -> Unit) {
    val source = Sources.named(song.source.id)
    MenuGroup {
        if (song.playable) MenuRow(Icons.Rounded.PlayArrow, "Play") { act(false) { playSourceSongs(listOf(song)) } }
        if (song.playable) MenuRow(Icons.Rounded.QueuePlayNext, "Play next") { act(false) { queueSourceSongs(listOf(song), next = true) } }
        if (song.playable) MenuRow(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act(false) { queueSourceSongs(listOf(song), next = false) } }
        if (song.playable) MenuRow(Icons.Rounded.LibraryAdd, "Add to library") { act(false) { addSourceSongs(listOf(song)) } }
        if (source?.canRadio == true) MenuRow(Icons.Rounded.Radio, "Start radio") { act(false) { sourceRadio(song.source.id, "song", song.id, song.title) } }
    }
    val albumHere = LocalSourceAlbumHere.current == song.albumId
    if (open != null && ((song.albumId.isNotEmpty() && !albumHere) || song.artistId.isNotEmpty())) {
        MenuGroup {
            if (song.albumId.isNotEmpty() && !albumHere) MenuRow(Icons.Rounded.Album, "Go to album") { act(false) { open(Route.SourceAlbum(song.source.id, song.albumId, song.album, song.artist, song.cover)) } }
            if (song.artistId.isNotEmpty()) MenuRow(Icons.Rounded.Person, "Go to artist") { act(false) { open(Route.SourceArtist(song.source.id, song.artistId, song.artist)) } }
        }
    }
    // The song playing now: its lyrics can be written and timed too (A8; the editor follows it).
    val playing = NeedleApp.instance.currentSong.collectAsState().value?.takeIf { it.source?.id == song.source.id && it.sourceItemId == song.id }
    if (playing != null && open != null) {
        MenuGroup { MenuRow(LyricsIcon, "Time the lyrics") { act(false) { open(Route.Timing(playing.id)) } } }
    }
    openIn(song.source.name, song.webUrl)?.let { (label, url) ->
        MenuGroup { MenuRow(Icons.AutoMirrored.Rounded.OpenInNew, label) { act(false) { openInBrowser(url) } } }
    }
}

/** A source album's menu: Play, Shuffle, Add to library, Open in <source>, Go to artist. */
@Composable
fun SourceAlbumSheet(album: CatalogueAlbum, songs: List<CatalogueSong>?, open: ((Route) -> Unit)?, onDismiss: () -> Unit) {
    fun withSongs(then: (List<CatalogueSong>) -> Unit) {
        if (songs != null) return then(songs)
        NeedleApp.instance.scope.launch {
            offMain { Sources.api.album(album.source.id, album.id).songs }
                .onSuccess(then).onFailure { showMessage(plainSourceError(album.source.name, it.message ?: "")) }
        }
    }
    ActionSheet(album.cover.ifEmpty { null }, album.title.ifBlank { "Unknown album" }, album.artist, onDismiss) { act ->
        MenuGroup {
            MenuRow(Icons.Rounded.PlayArrow, "Play") { act { withSongs { playSourceSongs(it.filter { s -> s.playable }) } } }
            MenuRow(Icons.Rounded.Shuffle, "Shuffle") { act { withSongs { playSourceSongs(it.filter { s -> s.playable }.shuffled()) } } }
        }
        MenuGroup {
            MenuRow(Icons.Rounded.QueuePlayNext, "Play next") { act { withSongs { queueSourceSongs(it, next = true) } } }
            MenuRow(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { withSongs { queueSourceSongs(it, next = false) } } }
            MenuRow(Icons.Rounded.LibraryAdd, "Add to library") { act { withSongs { addSourceSongs(it.filter { s -> s.libraryId == null && s.playable }) } } }
        }
        if (open != null && album.artistId.isNotEmpty()) MenuGroup {
            MenuRow(Icons.Rounded.Person, "Go to artist") { act { open(Route.SourceArtist(album.source.id, album.artistId, album.artist)) } }
        }
        openIn(album.source.name, album.webUrl)?.let { (label, url) ->
            MenuGroup { MenuRow(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } } }
        }
    }
}

/** A source playlist's menu: Play, Shuffle, Add its songs to library, Open in <source>. */
@Composable
fun SourcePlaylistSheet(playlist: CataloguePlaylist, rows: List<CataloguePlaylistRow>?, onDismiss: () -> Unit) {
    // Its rows (songs and videos, in order): the page's, else fetch the complete list now.
    fun withRows(then: (List<CataloguePlaylistRow>) -> Unit) {
        if (rows != null) return then(rows)
        NeedleApp.instance.scope.launch {
            offMain { allSourcePlaylistRows(playlist) }
                .onSuccess(then).onFailure { showMessage(plainSourceError(playlist.source.name, it.message ?: "")) }
        }
    }
    fun songsOf(list: List<CataloguePlaylistRow>) = list.mapNotNull { (it as? CataloguePlaylistRow.Song)?.song }
    ActionSheet(playlist.cover.ifEmpty { null }, playlist.title.ifBlank { "Playlist" }, shownText(playlist.owner), onDismiss) { act ->
        MenuGroup {
            MenuRow(Icons.Rounded.PlayArrow, "Play") { act { withRows { playSourceRows(it) } } }
            MenuRow(Icons.Rounded.Shuffle, "Shuffle") { act { withRows { playSourceRows(it.shuffled()) } } }
            MenuRow(Icons.Rounded.QueuePlayNext, "Play next") { act { withRows { queueSourceRows(it, next = true) } } }
            MenuRow(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { withRows { queueSourceRows(it, next = false) } } }
            MenuRow(Icons.Rounded.LibraryAdd, "Add its songs to library") { act { withRows { addSourceSongs(songsOf(it).filter { s -> s.libraryId == null && s.playable }) } } }
        }
        openIn(playlist.source.name, playlist.webUrl)?.let { (label, url) ->
            MenuGroup { MenuRow(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } } }
        }
    }
}

/** A source artist's menu: Add their top songs to library, Open in <source>. */
@Composable
fun SourceArtistSheet(artist: CatalogueArtist, onDismiss: () -> Unit) {
    ActionSheet(artist.cover.ifEmpty { null }, artist.name.ifBlank { "Unknown artist" }, artist.source.name, onDismiss) { act ->
        MenuGroup {
            MenuRow(Icons.Rounded.LibraryAdd, "Add their songs to library") {
                act {
                    NeedleApp.instance.scope.launch {
                        offMain { Sources.api.artistSongs(artist.source.id, artist.id) }
                            .onSuccess { addSourceSongs(it.filter { s -> s.libraryId == null && s.playable }) }
                            .onFailure { showMessage(plainSourceError(artist.source.name, it.message ?: "")) }
                    }
                }
            }
        }
        openIn(artist.source.name, artist.webUrl)?.let { (label, url) ->
            MenuGroup { MenuRow(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } } }
        }
    }
}

// ---------- Links from a playing song (PHONES.md point 9)

/**
 * Where a press on a song's artist goes: a source's song that is not in the library opens the
 * SOURCE's artist page (found by the artist's name on the source: the playing song does not
 * carry the source's ids); anything else, the library's.
 */
fun openArtistOf(song: Song, open: (Route) -> Unit) = openFromSong(song, open, { Route.Artist(song.artist) }) { source ->
    val id = song.sourceArtistId.ifEmpty { askedIds(source, song)?.first.orEmpty() }
    id.takeIf { it.isNotEmpty() }?.let { Route.SourceArtist(source.id, it, song.artist) }
}

/**
 * One of a song's several artists (`Song.artists`, A10): its page on the song's source when the
 * source gave its id and the song is not a library row, else the library's artist by name.
 */
fun openSongArtist(song: Song, artist: fyi.nnx.needle.core.SongArtist, open: (Route) -> Unit) =
    openFromSong(song, open, { Route.Artist(artist.name) }) { source ->
        artist.id.takeIf { it.isNotEmpty() }?.let { Route.SourceArtist(source.id, it, artist.name) }
    }

/** The same for a song's album (a video has none). */
fun openAlbumOf(song: Song, open: (Route) -> Unit) = openFromSong(song, open, { Route.AlbumOf(song.album, song.id) }) { source ->
    val id = song.sourceAlbumId.ifEmpty { askedIds(source, song)?.second.orEmpty() }
    id.takeIf { it.isNotEmpty() }?.let { Route.SourceAlbum(source.id, it, song.album, song.artist, song.shownCover.orEmpty().takeIf { a -> a.startsWith("http") }.orEmpty()) }
}

/**
 * An older library row has no source ids: the source is asked for the one song (one request),
 * only when the link is pressed. A video has no album.
 */
private fun askedIds(source: SongSource, song: Song): Pair<String, String>? {
    val item = song.sourceItemId.takeIf { it.isNotEmpty() && !it.startsWith("video:") } ?: return null
    return runCatching { Sources.api.song(source.id, item) }.getOrNull()?.let { it.artistId to it.albumId }
}

private fun openFromSong(song: Song, open: (Route) -> Unit, library: () -> Route, find: (SongSource) -> Route?) {
    val source = song.source?.takeIf { it.kind == "catalogue" || it.kind == "built_in" }
    if (source == null) return open(library())
    NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.Main) {
        // In the library (a row of it): the library's page.
        val inLibrary = offMain { core.songSources(listOf(song.id)).firstOrNull() != null }.getOrDefault(true)
        val route = if (inLibrary) null else offMain { find(source) }.getOrNull()
        open(route ?: library())
    }
}
