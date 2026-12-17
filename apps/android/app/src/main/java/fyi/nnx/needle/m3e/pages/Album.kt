package fyi.nnx.needle.m3e.pages

import fyi.nnx.needle.ui.SourceMarks
import fyi.nnx.needle.ui.collectionLength
import fyi.nnx.needle.m3e.albumHero
import fyi.nnx.needle.ui.entrance
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.LibraryAdd
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.CatalogueSong
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.extras.AlbumMenu
import fyi.nnx.needle.m3e.extras.SourceAlbumMenu
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.library.AlbumShelf
import fyi.nnx.needle.m3e.library.CoverAccessCard
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.RowPlaceholder
import fyi.nnx.needle.m3e.library.SectionTitle
import fyi.nnx.needle.m3e.library.SongRow
import fyi.nnx.needle.m3e.library.rememberPlayingId
import fyi.nnx.needle.ui.LocalAlbumHere
import fyi.nnx.needle.ui.LocalSourceAlbumHere
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Sheet
import fyi.nnx.needle.ui.SourceItems
import fyi.nnx.needle.ui.SourceLoad
import fyi.nnx.needle.ui.SourceRowPrefix
import fyi.nnx.needle.ui.SourceSongs
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.accountKey
import fyi.nnx.needle.ui.addSourceSongs
import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.isPlayingAs
import fyi.nnx.needle.ui.pastPlaceholderTime
import fyi.nnx.needle.ui.plainSourceError
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.playSourceSongs
import fyi.nnx.needle.ui.releaseLabel
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.rememberSourcePage
import fyi.nnx.needle.ui.rememberWholeAlbum
import fyi.nnx.needle.ui.songsAndLength
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/*
 * An album page, in its cover's colours (drawings calm2 "Album", pages-real "Album, scrolled",
 * more "Album, light"): the big cover (28 dp), the title, the artist in the cover's colour,
 * "Album · 2018 · 38 min", Play (filled) / Shuffle (tonal) / Add to a playlist, then the plain
 * numbered track list, "Released 2018", and More by the artist.
 */

/** Route.AlbumPage. */
@Composable
fun AlbumScreen(route: Route.AlbumPage) = AlbumPage(route.album)

@Composable
private fun AlbumPage(album: Album) {
    // Its menus, and its songs' menus, know they are on this album already.
    CompositionLocalProvider(LocalAlbumHere provides album) { AlbumBody(album) }
}

@Composable
private fun AlbumBody(album: Album) {
    val nav = LocalNav.current
    val songsLoad = rememberLoaded(album.key) { albumSongs(album.key) }
    val songs by songsLoad
    val othersLoad = rememberLoaded(album.artist) { artistAlbums(album.artist) }
    val others by othersLoad
    val list = songs.orEmpty()
    val playing = rememberPlayingId()
    var menu by remember { mutableStateOf(false) }
    if (menu) AlbumMenu(album) { menu = false }
    // No cover: look for one online (Cover Art Archive), when online lookups are on.
    LaunchedEffect(album.key, list.isNotEmpty()) {
        val first = list.firstOrNull() ?: return@LaunchedEffect
        if (album.artwork == null && list.all { it.artwork == null }) {
            val found = withContext(Dispatchers.IO) {
                runCatching { if (core.playbackSettings().onlineMedia) core.fetchCover(first.id) else 0u }.getOrDefault(0u)
            }
            if (found > 0u) NeedleApp.instance.libraryChanged()
        }
    }
    val art = album.artwork ?: list.firstNotNullOfOrNull { it.artwork }
    val title = album.title.ifBlank { "Unknown album" }
    // An album whose songs came from a source and are only partly in the library: the source's
    // whole album, the missing songs in their place. Its rows wait (at most 1.5 s) so the list
    // is drawn once, whole.
    val whole = rememberWholeAlbum(album, songs)
    val shown = whole?.rows ?: list
    val holding = whole?.holding == true
    val play: (Boolean) -> Unit = { shuffle ->
        if (whole != null) whole.play(shuffle) else playSongs(list.map { it.id }.let { if (shuffle) it.shuffled() else it })
    }
    DetailPage(art, title, seed = album.title + album.artist, onPlay = if (list.isEmpty()) null else ({ play(false) }), onMenu = { menu = true }) {
        item(key = "head") {
            DetailHead(
                cover = { m -> HeadCover(art, album.title + album.artist, m.albumHero(album.key), moving = list.firstOrNull()) },
                title = title,
                sub = album.artist.ifBlank { null },
                onSub = album.artist.takeIf { it.isNotBlank() }?.let { { nav.open(Route.Artist(it)) } },
                facts = listOfNotNull(
                    if (list.size in 2..6) "EP" else "Album",
                    album.year.takeIf { it > 0 }?.toString(),
                    songs?.let { minutesOf(shown) },
                ).joinToString(" · "),
                buttons = if (list.isEmpty()) null else ({
                    PlayButtons({ play(false) }, { play(true) }) {
                        RoundButton(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") { Ui.sheet.value = Sheet.AddToPlaylist(list.map { it.id }) }
                    }
                }),
            )
        }
        item(key = "head-gap") { Gap(16.dp) }
        if (songsLoad.loading || holding) items(6) { RowPlaceholder() }
        // Its songs were given another album name (in their tags), or taken out.
        if (songs != null && list.isEmpty()) item(key = "gone") { PageNote("This album is no longer in your library.") }
        // No cover found: it may be a picture in the album's folder that Needle may not see yet.
        if (art == null && list.isNotEmpty()) item(key = "covers") { CoverAccessCard(Modifier.padding(horizontal = Margin, vertical = 8.dp)) }
        if (!holding) {
            if (whole != null) {
                trackList(shown, album.artist, isPlaying = whole.isPlaying) { i -> whole.playFrom(i) }
                if (whole.waiting) item(key = "getting") { PageNote("Getting the rest of this album from ${whole.source.name}…") }
                val rest = whole.missing
                if (rest.isNotEmpty()) item(key = "rest") { RestOfAlbum(rest) }
            } else {
                trackList(list, album.artist, isPlaying = { it.id == playing }) { i -> playSongs(list.map { it.id }, i) }
            }
        }
        if (list.isNotEmpty() && !holding) item(key = "foot") {
            PageNote((album.year.takeIf { it > 0 }?.let { "Released $it\n" } ?: "") + songsAndLength(shown))
        }
        val more = others.orEmpty().filter { it.key != album.key }
        if (more.isNotEmpty()) {
            item(key = "more-title") { SectionTitle("More by ${album.artist}", onMore = { nav.open(Route.Artist(album.artist)) }) }
            item(key = "more") { AlbumShelf(more) }
        }
    }
}

/**
 * An album's tracks: plain rows with the track number in even-width figures, the length at the
 * end, the artist only on a song by someone else. The playing one is lit (rule 2's cookie stays
 * in the bar; a list row shows the moving bars).
 */
fun LazyListScope.trackList(rows: List<Song>, albumArtist: String, isPlaying: (Song) -> Boolean, onPlay: (Int) -> Unit) {
    val top = rows.maxOfOrNull { it.trackNumber } ?: 0
    val digits = maxOf(top, rows.size.toLong()).toString().length
    itemsIndexed(rows, key = { i, s -> "t$i-${s.id}" }) { i, song ->
        val number = if (song.trackNumber > 0) song.trackNumber.toString() else (i + 1).toString()
        SongRow(
            song,
            modifier = Modifier.entrance(i),
            playing = isPlaying(song),
            number = number,
            numberWidth = (12 + digits * 9).dp,
            subtitle = song.artist.takeIf { it.isNotBlank() && !it.equals(albumArtist, ignoreCase = true) },
            time = true,
        ) { onPlay(i) }
    }
}

/** "3 songs of this album are not in your library." with Add the rest to library (one press). */
@Composable
private fun RestOfAlbum(rest: List<CatalogueSong>) {
    Column(Modifier.fillMaxWidth().padding(horizontal = Margin + 4.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(
            "${count(rest.size, "song")} of this album ${if (rest.size == 1) "is" else "are"} not in your library.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        FilledTonalButton(onClick = { addSourceSongs(rest) }) { Text("Add the rest to library") }
    }
}

/** "38 min", "1 h 12 min"; nothing while a length is not known. */
fun minutesOf(songs: List<Song>): String? {
    if (songs.isEmpty() || songs.any { it.duration <= 0 }) return null
    return collectionLength(songs.sumOf { it.duration }, compact = true)
}

/** Route.AlbumOf: the album of a song (from the player, a menu). */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AlbumOfScreen(route: Route.AlbumOf) {
    val albumLoad = rememberLoaded(route.songId) { albumOf(route.songId) }
    val album by albumLoad
    album?.let { AlbumPage(it) }
    // While it is found, and if there is none: the way back, and a word on what is happening.
    if (album == null) M3Page(route.title.ifBlank { "Album" }) { p ->
        Column(Modifier.padding(p).fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
            if (albumLoad.loading) LoadingIndicator(Modifier.padding(top = 32.dp))
            else if (!albumLoad.failed) PageNote("This song has no album in the library.")
        }
    }
}

/** Route.SourceAlbum: a source's album (Apple Music, a plugin), in the same page. */
@Composable
fun SourceAlbumScreen(route: Route.SourceAlbum) {
    val nav = LocalNav.current
    // Read again at once when the source's account changes (a sign-in or a sign-out).
    val page = rememberSourcePage(route, accountKey(route.source)) { Sources.api.album(route.source, route.id) }
    val load = page.load
    val came = (load as? SourceLoad.Came)?.value
    val index by SourceMarks.index.collectAsState()
    val songs = remember(came, index) { came?.songs.orEmpty().map(index::resolve) }
    val rows = remember(songs) { songs.map { it.asSong() } }
    val album = came?.album
    val name = Sources.named(route.source)?.name ?: album?.source?.name ?: route.source
    val title = (album?.title ?: route.title).ifBlank { "Unknown album" }
    val artist = album?.artist ?: route.artist
    val art = (album?.cover ?: route.cover).ifEmpty { null } ?: songs.firstNotNullOfOrNull { it.cover.ifEmpty { null } }
    val year = album?.year ?: route.year
    val playingNow = NeedleApp.instance.currentSong.collectAsState().value
    var menu by remember { mutableStateOf(false) }
    val playable = songs.any { it.playable }
    if (menu && album != null) SourceAlbumMenu(album, songs) { menu = false }
    CompositionLocalProvider(LocalSourceAlbumHere provides route.id) {
        DetailPage(art, title, seed = title + artist, onPlay = if (playable) ({ playSourceSongs(songs.filter { it.playable }) }) else null, onMenu = if (album != null) ({ menu = true }) else null) {
            item(key = "head") {
                DetailHead(
                    cover = { m -> HeadCover(art, title + artist, m) },
                    title = title,
                    sub = artist.ifBlank { null },
                    onSub = album?.artistId?.takeIf { it.isNotEmpty() }?.let { id -> { nav.open(Route.SourceArtist(route.source, id, artist)) } },
                    facts = listOfNotNull(
                        // What it is, as its tile said, so the head does not change when it comes.
                        (album ?: SourceItems.album(SourceRowPrefix + "${route.source}:${route.id}"))?.release?.let(::releaseLabel) ?: "Album",
                        year.takeIf { it > 0 }?.toString(),
                        minutesOf(rows),
                    ).joinToString(" · "),
                    note = name,
                    buttons = if (!playable) null else ({
                        PlayButtons({ playSourceSongs(songs.filter { it.playable }) }, { playSourceSongs(songs.filter { it.playable }.shuffled()) }) {
                            // The rest of it into the library at once: one press.
                            val missing = songs.filter { it.libraryId == null && it.playable }
                            if (missing.isNotEmpty()) RoundButton(Icons.Rounded.LibraryAdd, "Add to library") { addSourceSongs(missing) }
                        }
                    }),
                )
            }
            item(key = "head-gap") { Gap(16.dp) }
            when (load) {
                // Its own state: placeholders after 300 ms, never the library's empty state.
                is SourceLoad.Out -> item(key = "wait") { if (pastPlaceholderTime(load.since)) Column { repeat(6) { RowPlaceholder() } } }
                is SourceLoad.Failed -> item(key = "failed") { SourceLine(plainSourceError(name, load.sentence), page.retry) }
                is SourceLoad.Came -> if (songs.isEmpty()) {
                    item(key = "none") { SourceLine("$name gave no songs for this album.", null) }
                } else {
                    trackList(rows, artist, isPlaying = { row -> playingNow != null && (SourceSongs.of(row.id)?.let { playingNow.isPlayingAs(it) } ?: (playingNow.id == row.id)) }) { i -> playSourceSongs(songs, i) }
                    item(key = "foot") { PageNote(listOfNotNull(year.takeIf { it > 0 }?.let { "Released $it" }, songsAndLength(rows)).joinToString("\n")) }
                    // The album's tracks the source has only as music videos.
                    if (load.value.videos.isNotEmpty()) item(key = "videos") { SourceVideoShelf("Videos", load.value.videos) }
                }
            }
        }
    }
}

/** A source page's line when it has no rows: what the source said, with Try again when it failed. */
@Composable
fun SourceLine(line: String, retry: (() -> Unit)?, web: Pair<String, String>? = null) {
    Column(Modifier.fillMaxWidth().padding(horizontal = Margin + 4.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(line, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        androidx.compose.foundation.layout.Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (retry != null) FilledTonalButton(onClick = retry) { Text("Try again") }
            web?.let { (label, url) -> TextButton(onClick = { fyi.nnx.needle.ui.openInBrowser(url) }) { Text(label) } }
        }
    }
}
