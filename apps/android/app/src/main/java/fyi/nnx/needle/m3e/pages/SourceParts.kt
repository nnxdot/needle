package fyi.nnx.needle.m3e.pages

import fyi.nnx.needle.ui.Sources
import androidx.compose.foundation.layout.FlowRow
import fyi.nnx.needle.m3e.library.shelfSide
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.clickable
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.library.SongRow
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.isPlayingAs
import fyi.nnx.needle.m3e.library.MusicShelf
import fyi.nnx.needle.m3e.extras.SongMenu
import fyi.nnx.needle.m3e.extras.SourceArtistMenu
import fyi.nnx.needle.m3e.extras.SourcePlaylistMenu
import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.SourceTrouble
import fyi.nnx.needle.ui.videoKind
import fyi.nnx.needle.ui.SongMark
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.background
import kotlinx.coroutines.launch
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.core.CatalogueArtist
import fyi.nnx.needle.core.CataloguePlaylist
import fyi.nnx.needle.core.CatalogueShelf
import fyi.nnx.needle.core.CatalogueSong
import fyi.nnx.needle.core.CatalogueSource
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.kit.pressSquash
import fyi.nnx.needle.m3e.library.AlbumTile
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.SectionTitle
import fyi.nnx.needle.ui.WebSignIns
import fyi.nnx.needle.ui.litText
import fyi.nnx.needle.ui.monoMs
import fyi.nnx.needle.ui.playSourceSongs
import fyi.nnx.needle.ui.restLineFor
import fyi.nnx.needle.ui.route
import fyi.nnx.needle.ui.shownText
import fyi.nnx.needle.ui.signInLine
import fyi.nnx.needle.ui.tile
import kotlinx.coroutines.delay

/*
 * Music from a source (YouTube Music, Apple Music, a plugin) in the app's own tiles: Home's
 * source shelves, Search's source groups, the source pages. Same shapes as the library's.
 */

private val TileShape = RoundedCornerShape(20.dp)

/** A source's song as a tile: a tap plays it and the songs after it. */
@Composable
fun SourceSongTile(songs: List<CatalogueSong>, i: Int, modifier: Modifier = Modifier, lit: String? = null) {
    val song = songs[i]
    var menu by remember(song.key) { mutableStateOf(false) }
    if (menu) SongMenu(song.asSong()) { menu = false }
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Column(
        modifier.pressSquash(interaction, 0.03f).clip(TileShape)
            .combinedClickable(interactionSource = interaction, indication = androidx.compose.material3.ripple(), onClickLabel = "Play",
                onLongClickLabel = "More", onLongClick = { menu = true }) { playSourceSongs(songs, i) },
    ) {
        Cover(song.cover.ifEmpty { null }, song.album + song.artist, Modifier.fillMaxWidth().aspectRatio(1f))
        Text(litText(song.title, lit, MaterialTheme.colorScheme.primary), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp, start = 2.dp))
        Text(song.artist, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(start = 2.dp, bottom = 4.dp))
    }
}

/** A source's playlist as a tile: a tap opens it. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun SourcePlaylistTile(playlist: CataloguePlaylist, modifier: Modifier = Modifier, lit: String? = null) {
    val nav = LocalNav.current
    var menu by remember(playlist.key) { mutableStateOf(false) }
    if (menu) SourcePlaylistMenu(playlist, null) { menu = false }
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Column(
        modifier.pressSquash(interaction, 0.03f).clip(TileShape)
            .combinedClickable(interactionSource = interaction, indication = androidx.compose.material3.ripple(), onClickLabel = "Open",
                onLongClickLabel = "More", onLongClick = { menu = true }) { nav.open(playlist.route()) },
    ) {
        Cover(playlist.cover.ifEmpty { null }, playlist.title, Modifier.fillMaxWidth().aspectRatio(1f))
        Text(litText(playlist.title.ifBlank { "Playlist" }, lit, MaterialTheme.colorScheme.primary), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp, start = 2.dp))
        Text(shownText(playlist.owner) ?: "Playlist", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(start = 2.dp, bottom = 4.dp))
    }
}

/** A source's artist: a circle and the name; a tap opens their page. */
@Composable
fun SourceArtistTile(artist: CatalogueArtist, modifier: Modifier = Modifier, lit: String? = null) {
    val nav = LocalNav.current
    var menu by remember(artist.key) { mutableStateOf(false) }
    if (menu) SourceArtistMenu(artist) { menu = false }
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Column(
        modifier.pressSquash(interaction, 0.03f).clip(TileShape)
            .combinedClickable(interactionSource = interaction, indication = androidx.compose.material3.ripple(), onClickLabel = "Open",
                onLongClickLabel = "More", onLongClick = { menu = true }) { nav.open(artist.route()) },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Cover(artist.cover.ifEmpty { null }, artist.name, Modifier.fillMaxWidth().aspectRatio(1f), CircleShape)
        Text(litText(artist.name.ifBlank { "Unknown artist" }, lit, MaterialTheme.colorScheme.primary), style = MaterialTheme.typography.titleSmall, textAlign = TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp, bottom = 4.dp))
    }
}

/** One cover and a track list when a source returns several tracks from one release. */
internal fun CatalogueShelf.isAlbumRun(): Boolean {
    if (songs.size !in 2..5 || albums.isNotEmpty() || playlists.isNotEmpty() || artists.isNotEmpty() || videos.isNotEmpty()) return false
    val first = songs.first()
    return first.albumId.isNotBlank() && first.album.isNotBlank() &&
        songs.all { it.source.id == first.source.id && it.albumId == first.albumId }
}

@Composable
private fun AlbumRun(songs: List<CatalogueSong>) {
    val nav = LocalNav.current
    val first = songs.first()
    val playing = NowPlaying.rememberSong()
    val rows = remember(songs) { songs.map { it.asSong() } }
    val colors = MaterialTheme.colorScheme
    val album = Route.SourceAlbum(first.source.id, first.albumId, first.album, first.artist, first.cover, first.year)
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = Margin)
        .clip(M3Corners.Card).background(colors.surfaceContainerLow)) {
        val wide = maxWidth >= 480.dp
        val side = if (wide) minOf(maxWidth * 0.34f, 206.dp, 56.dp * songs.size) else 52.dp
        val header = @Composable {
            val picture = @Composable {
                Cover(first.cover.ifBlank { null }, first.album, Modifier.size(side), if (wide) M3Corners.Cover else M3Corners.Thumb)
            }
            val words = @Composable {
                Column {
                    Text(first.album, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(first.artist, style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant,
                        maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            val link = Modifier.clickable(enabled = Sources.named(first.source.id)?.canAlbum == true, onClickLabel = "Open album") { nav.open(album) }.padding(12.dp)
            if (wide) Column(link.width(side), verticalArrangement = Arrangement.spacedBy(8.dp)) { picture(); words() }
            else Row(link.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                picture()
                words()
            }
        }
        val tracks = @Composable {
            Column {
                rows.forEachIndexed { i, row ->
                    SongRow(row, playing = playing?.isPlayingAs(songs[i]) == true, subtitle = null,
                        number = songs[i].track.takeIf { it > 0 }?.toString() ?: (i + 1).toString(), time = true) {
                        playSourceSongs(songs, i)
                    }
                }
            }
        }
        if (wide) Row(verticalAlignment = Alignment.CenterVertically) { header(); tracks() }
        else Column { header(); tracks() }
    }
}

@Composable
fun SourceShelfRow(shelf: CatalogueShelf, expand: Boolean = false) {
    if (shelf.isAlbumRun()) {
        AlbumRun(shelf.songs)
        return
    }
    // Let a short collection use a second row on an otherwise empty book page.
    val nav = LocalNav.current
    if (expand && nav.listPane && shelf.songs.isEmpty() && shelf.videos.isEmpty() &&
        shelf.albums.size + shelf.artists.size + shelf.playlists.size in 3..6
    ) {
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val tile = Modifier.width(shelfSide(maxWidth))
            FlowRow(Modifier.padding(horizontal = Margin), horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)) {
                shelf.albums.forEach { album -> AlbumTile(album.tile(), tile) { nav.open(album.route()) } }
                shelf.playlists.forEach { SourcePlaylistTile(it, tile) }
                shelf.artists.forEach { SourceArtistTile(it, tile) }
            }
        }
        return
    }
    MusicShelf { side ->
        items(shelf.songs.size) { i -> SourceSongTile(shelf.songs, i, Modifier.width(side)) }
        items(shelf.albums) { album ->
            AlbumTile(album.tile(), Modifier.width(side)) { nav.open(album.route()) }
        }
        items(shelf.playlists) { p -> SourcePlaylistTile(p, Modifier.width(side)) }
        items(shelf.artists) { a -> SourceArtistTile(a, Modifier.width(side)) }
        if (fyi.nnx.needle.video.VideoClock.offered()) items(shelf.videos.size) { i ->
            SourceVideoTile(shelf.videos, i, side * (16f / 9f))
        }
    }
}

/** A provider may reuse a title or catalogue key on multiple rows. */
fun LazyListScope.sourceShelves(
    shelves: List<Pair<CatalogueSource, CatalogueShelf>>,
    preceding: List<Pair<CatalogueSource, CatalogueShelf>> = emptyList(),
    showSource: Boolean = true,
) {
    val asked = preceding.mapTo(hashSetOf()) { it.first.id }
    val offsets = preceding.groupingBy { it.first.id }.eachCount().toMutableMap()
    shelves.forEach { (source, shelf) ->
        val index = offsets.getOrDefault(source.id, 0)
        offsets[source.id] = index + 1
        val key = "${source.id}/${source.accountChanges}/$index/${shelf.title}"
        if (source.webSignIn != null && !source.signedIn && asked.add(source.id)) item(key = "source-sign-in/${source.id}") {
            val states by WebSignIns.states.collectAsState()
            val busy = states[source.id]?.signingIn == true
            Column(Modifier.padding(top = 16.dp)) {
                Row(Modifier.fillMaxWidth().padding(start = Margin + 4.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("Your own ${source.name} Home, after you sign in", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                    TextButton(enabled = !busy, onClick = { WebSignIns.start(source) }) { Text(if (busy) "Signing in…" else "Sign in…") }
                }
                signInLine(source, states[source.id])?.let { line ->
                    Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(horizontal = Margin + 4.dp))
                }
            }
        }
        item(key = "source-shelf-title/$key") { SectionTitle(shelf.title.ifBlank { source.name }, detail = source.name.takeIf { showSource && shelf.title.isNotBlank() }) }
        item(key = "source-shelf/$key") { SourceShelfRow(shelf, expand = shelves.size == 1 && preceding.isEmpty()) }
    }
}

/** The lines of the sources whose Home did not load, each with Try again (none while it waits by itself). */
fun LazyListScope.sourceTroubles(troubles: List<SourceTrouble>, retry: () -> Unit) {
    troubles.forEach { t ->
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
            Row(Modifier.fillMaxWidth().padding(start = Margin + 4.dp, end = 8.dp, top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                if (!t.rest) TextButton(onClick = retry) { Text("Try again") }
            }
        }
    }
}

/**
 * A source's music videos (an album's, an artist's, a playlist's) on a shelf: wide 16:9 pictures
 * in the same rounded shape, the length on the picture. A tap plays them; a long press adds one
 * to a playlist. Nothing when videos are not offered.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun SourceVideoShelf(title: String, videos: List<fyi.nnx.needle.core.CatalogueVideo>) {
    if (videos.isEmpty() || !fyi.nnx.needle.video.VideoClock.offered()) return
    Column {
        SectionTitle(title)
        LazyRow(contentPadding = PaddingValues(horizontal = Margin), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            items(videos.size) { i ->
                SourceVideoTile(videos, i, 236.dp)
            }
        }
    }
}

@Composable
private fun SourceVideoTile(videos: List<fyi.nnx.needle.core.CatalogueVideo>, i: Int, width: Dp) {
    val video = videos[i]
    var actions by remember(video.key) { mutableStateOf(false) }
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Column(
        Modifier.width(width).pressSquash(interaction, 0.03f).combinedClickable(
            interactionSource = interaction, indication = null,
            role = androidx.compose.ui.semantics.Role.Button,
            onLongClickLabel = "More",
            onLongClick = { actions = true },
        ) { fyi.nnx.needle.ui.playSourceVideos(videos, i) },
    ) {
        DropdownMenu(actions, { actions = false }) {
            DropdownMenuItem(text = { Text("Add to a playlist") }, onClick = {
                actions = false
                fyi.nnx.needle.NeedleApp.instance.scope.launch {
                    fyi.nnx.needle.ui.offMain { fyi.nnx.needle.ui.core.catalogueKeepVideos(listOf(video)) }
                        .onSuccess { ids -> if (ids.isNotEmpty()) fyi.nnx.needle.ui.Ui.sheet.value = fyi.nnx.needle.ui.Sheet.AddToPlaylist(ids) }
                        .onFailure { fyi.nnx.needle.ui.showMessage(it.message ?: "Could not add it") }
                }
            })
        }
        androidx.compose.foundation.layout.Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f)) {
            Cover(video.cover.ifEmpty { null }, video.title + video.artist, Modifier.fillMaxWidth().aspectRatio(16f / 9f))
            if (video.duration > 0) Text(
                fyi.nnx.needle.ui.time(video.duration),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.inverseOnSurface,
                modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp)
                    .clip(RoundedCornerShape(6.dp))
                    .then(Modifier.background(MaterialTheme.colorScheme.inverseSurface.copy(alpha = 0.8f)))
                    .padding(horizontal = 6.dp, vertical = 2.dp),
            )
        }
        Text(video.title.ifBlank { "Video" }, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            SongMark(video.source)
            Text(listOfNotNull(videoKind(video.kind), shownText(video.artist)).joinToString(" · "),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
