package fyi.nnx.needle.m3e.pages

import fyi.nnx.needle.m3e.library.MusicShelf
import androidx.compose.foundation.layout.height
import androidx.compose.ui.layout.ContentScale
import fyi.nnx.needle.ui.fileRequest
import fyi.nnx.needle.ui.fileUri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.CallSplit
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Collections
import androidx.compose.material.icons.rounded.Contrast
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilledTonalIconButton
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
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.CatalogueAlbum
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.extras.MenuGroup
import fyi.nnx.needle.m3e.extras.MenuSheet
import fyi.nnx.needle.m3e.extras.SourceArtistMenu
import fyi.nnx.needle.m3e.library.AlbumTile
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.RowPlaceholder
import fyi.nnx.needle.m3e.library.SectionTitle
import fyi.nnx.needle.m3e.library.SongRow
import fyi.nnx.needle.m3e.library.rememberPlayingId
import fyi.nnx.needle.ui.MoreFrom
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.SourceItems
import fyi.nnx.needle.ui.SourceLoad
import fyi.nnx.needle.ui.SourceSongs
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.accountKey
import fyi.nnx.needle.ui.addSourceSongs
import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.isPlayingAs
import fyi.nnx.needle.ui.offMain
import fyi.nnx.needle.ui.openIn
import fyi.nnx.needle.ui.pastPlaceholderTime
import fyi.nnx.needle.ui.pickedFile
import fyi.nnx.needle.ui.plainSourceError
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.playSourceSongs
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.rememberMoreFromSources
import fyi.nnx.needle.ui.rememberSourcePage
import fyi.nnx.needle.ui.route
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.sourceRadio
import fyi.nnx.needle.ui.tile
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * An artist page, in the colours of their picture (drawing pages-real "Artist"): their photo in a
 * circle (rule 1: circles are for artists), the name, "Artist · 6 albums", Play / Shuffle / Artist
 * radio / Blend, their latest release, top songs ranked, albums in the same tiles as Library.
 */

/** Route.Artist. */
@Composable
fun ArtistScreen(route: Route.Artist) {
    val name = route.name
    val nav = LocalNav.current
    val albumsLoad = rememberLoaded(name) { artistAlbums(name) }
    val albums by albumsLoad
    val topLoad = rememberLoaded(name) { artistSongs(name) }
    val top by topLoad
    // Read again when a picture of theirs is chosen or reset.
    var pictureVersion by remember { mutableIntStateOf(0) }
    val photo by rememberLoaded(name, pictureVersion) { artistPhoto(name) }
    // Songs without an artist: nothing to look up online for them.
    val real = name.isNotBlank() && name != "Unknown artist"
    val logo by rememberLoaded(name, "logo", pictureVersion) { if (real) artistLogo(name) else null }
    val banner by rememberLoaded(name, "banner", pictureVersion) { if (real) artistBanner(name) else null }
    val playing = rememberPlayingId()
    val songs = top.orEmpty()
    val face = photo ?: banner ?: albums?.firstNotNullOfOrNull { it.artwork }
    // The newest album with a year, in a box of its own under the buttons.
    val latest = albums?.filter { it.year > 0 }?.maxWithOrNull(compareBy({ it.year }, { it.title }))
    var menu by remember { mutableStateOf(false) }
    var pictures by remember { mutableStateOf(false) }
    var blend by remember { mutableStateOf(false) }
    if (menu) ArtistMenu(name, face, real, onBlend = { blend = true }, onPictures = { pictures = true }) { menu = false }
    if (blend) BlendSheet(name, face) { blend = false }
    ArtistPictures(name, pictures, { pictures = it }) { pictureVersion++ }
    // The rest of the artist from each source their library songs came from: "More from <source>".
    val more = rememberMoreFromSources(name, top, albums)
    val shown = name.ifBlank { "Unknown artist" }
    val gone = name.isNotBlank() && top != null && albums != null && songs.isEmpty() && albums.orEmpty().isEmpty() && more.isEmpty()
    fun play(shuffle: Boolean) {
        NeedleApp.instance.scope.launch {
            offMain { core.artistAllSongs(name).map { it.id } }
                .onSuccess { ids -> playSongs(if (shuffle) ids.shuffled() else ids) }
                .onFailure { showMessage(it.message ?: "Could not load the artist's songs") }
        }
    }
    DetailPage(face, shown, seed = shown, round = true, onPlay = if (songs.isEmpty()) null else ({ play(false) }), onMenu = { menu = true }) {
        item(key = "head") {
            DetailHead(
                cover = { m ->
                    val wide = banner
                    if (wide.isNullOrBlank()) Cover(face, shown, m, CircleShape)
                    else if (wide == face) HeadCover(wide, shown, m)
                    else Box(m, contentAlignment = Alignment.BottomCenter) {
                        coil3.compose.AsyncImage(
                            fileRequest(fileUri(wide)), null,
                            Modifier.fillMaxWidth().padding(bottom = 32.dp).height(160.dp).clip(RoundedCornerShape(32.dp)),
                            contentScale = ContentScale.Crop,
                        )
                        Cover(face, shown, Modifier.size(96.dp).clip(CircleShape)
                            .background(MaterialTheme.colorScheme.surface).padding(4.dp), CircleShape)
                    }
                },
                logo = logo,
                landscapeArt = !banner.isNullOrBlank(),
                title = shown,
                facts = listOfNotNull("Artist", albums?.size?.takeIf { it > 0 }?.let { count(it, "album") }, songs.size.takeIf { it > 0 }?.let { count(it, "song") }).joinToString(" · "),
                coverSize = 200.dp,
                buttons = if (songs.isEmpty()) null else ({
                    PlayButtons({ play(false) }, { play(true) }) {
                        RoundButton(Icons.Rounded.Radio, "Artist radio") {
                            showMessage("Starting radio from $name…")
                            NeedleApp.instance.scope.launch { runCatching { core.startArtistRadio(name) }.onFailure { showMessage(it.message ?: "Could not start the radio") } }
                        }
                    }
                }),
            )
        }
        if (albumsLoad.loading && topLoad.loading) items(5) { RowPlaceholder() }
        if (latest != null) item(key = "latest") { LatestRelease(latest) }
        if (songs.isNotEmpty()) {
            item(key = "top-title") { SectionTitle("Top songs") }
            rankedSongs(songs.take(5), isPlaying = { it.id == playing }) { i -> playSongs(songs.map { it.id }, i) }
        }
        if (gone) item(key = "gone") { PageNote("This artist is no longer in your library.") }
        val list = albums.orEmpty()
        if (list.isNotEmpty()) {
            item(key = "albums-title") { SectionTitle("Albums", detail = count(list.size, "album")) }
            item(key = "albums") { AlbumGrid(list) }
        }
        more.forEach { m -> moreFrom(m) }
    }
}

/** Ranked rows: the rank in the page's colour, as charts show it, then the song. */
private fun androidx.compose.foundation.lazy.LazyListScope.rankedSongs(rows: List<Song>, isPlaying: (Song) -> Boolean, onPlay: (Int) -> Unit) {
    itemsIndexed(rows, key = { i, s -> "rank$i-${s.id}" }) { i, song ->
        SongRow(song, playing = isPlaying(song), number = "${i + 1}", numberWidth = 32.dp, subtitle = song.album.ifBlank { null }) { onPlay(i) }
    }
}

/**
 * Albums in the Library's tiles, two across on a phone (more on a tablet), inside the page's one
 * list: a grid that is as tall as its rows, so the page scrolls as one.
 */
@Composable
fun AlbumGrid(albums: List<Album>, onClick: ((Album) -> Unit)? = null) {
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = Margin)) {
        val across = maxOf(2, ((maxWidth + 12.dp) / (172.dp)).toInt())
        Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
            albums.chunked(across).forEach { line ->
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    line.forEach { a ->
                        AlbumTile(a, Modifier.weight(1f), shape = M3Corners.Card, subtitle = a.year.takeIf { it > 0 }?.toString(), onClick = onClick?.let { { it(a) } })
                    }
                    repeat(across - line.size) { Box(Modifier.weight(1f)) }
                }
            }
        }
    }
}

/** Their newest album, in a tonal box of its own: the cover, "Latest release · 2024", the name, a round Play. */
@Composable
private fun LatestRelease(album: Album) {
    val nav = LocalNav.current
    Row(
        Modifier
            .padding(horizontal = Margin, vertical = 12.dp)
            .fillMaxWidth()
            .clip(M3Corners.Card)
            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .clickable(onClickLabel = "Open ${album.title}") { nav.open(Route.AlbumPage(album)) }
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Cover(album.artwork, album.title + album.artist, Modifier.size(76.dp), M3Corners.Cover)
        Column(Modifier.weight(1f)) {
            Text("Latest release · ${album.year}", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
            Text(album.title.ifBlank { "Unknown album" }, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (album.songs > 0u) Text(count(album.songs.toInt(), "song"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        FilledTonalIconButton(onClick = {
            NeedleApp.instance.scope.launch(Dispatchers.IO) {
                runCatching { core.albumSongs(album.key).map { it.id } }.getOrNull()?.let { withContext(Dispatchers.Main) { playSongs(it) } }
            }
        }, modifier = Modifier.size(48.dp)) { Icon(Icons.Rounded.PlayArrow, "Play ${album.title}") }
    }
}

/** "More from <source>": what a source has of a library artist that the library does not. */
private fun androidx.compose.foundation.lazy.LazyListScope.moreFrom(m: MoreFrom) {
    item(key = "more-${m.source.id}") {
        SectionTitle("More from ${m.source.name}", action = if (m.songs.any { it.playable }) ({
            TextButton(onClick = { addSourceSongs(m.songs.filter { it.playable }) }) { Text("Add to library") }
        }) else null)
    }
    if (m.songs.isNotEmpty()) {
        val rows = m.songs.take(5).map { it.asSong() }
        itemsIndexed(rows, key = { i, _ -> "more-${m.source.id}-$i" }) { i, row ->
            val playingNow = NeedleApp.instance.currentSong.collectAsState().value
            SongRow(row, playing = playingNow?.isPlayingAs(m.songs[i]) == true) { playSourceSongs(m.songs, i) }
        }
    }
    if (m.albums.isNotEmpty()) item(key = "more-albums-${m.source.id}") { SourceAlbumShelf(m.albums) }
}

/** A sideways shelf of a source's albums, in the Library's tiles. */
@Composable
fun SourceAlbumShelf(albums: List<CatalogueAlbum>) {
    val nav = LocalNav.current
    MusicShelf { side ->
        items(albums.size) { i ->
            val album = albums[i]
            AlbumTile(album.tile(), Modifier.width(side)) { nav.open(album.route()) }
        }
    }
}

/** The artist page's ⋯: Blend with another artist, Pictures and name. */
@Composable
private fun ArtistMenu(name: String, face: String?, real: Boolean, onBlend: () -> Unit, onPictures: () -> Unit, onDismiss: () -> Unit) {
    MenuSheet(face, name.ifBlank { "Unknown artist" }, "Artist", onDismiss, round = true) { act ->
        MenuGroup {
            row(Icons.Rounded.Contrast, "Blend with another artist") { act.after(onBlend) }
            if (real) row(Icons.Rounded.Image, "Pictures and name") { act.after(onPictures) }
        }
    }
}

/**
 * A blend: songs from this artist and another (one of the nearest by sound) that flow from one to
 * the other. The artists are read as the sheet opens.
 */
@Composable
private fun BlendSheet(name: String, face: String?, onDismiss: () -> Unit) {
    var similar by remember(name) { mutableStateOf<List<String>?>(null) }
    LaunchedEffect(name) { similar = withContext(Dispatchers.IO) { runCatching { core.similarArtists(name) }.getOrDefault(emptyList()) } }
    MenuSheet(face, "Blend with…", name, onDismiss, round = true) { act ->
        val list = similar
        when {
            list == null -> PageNote("Listening for similar artists…")
            list.isEmpty() -> PageNote("No other artists are measured yet.")
            else -> MenuGroup {
                list.forEach { other ->
                    row(Icons.Rounded.Contrast, other) {
                        act {
                            showMessage("Tuning in…")
                            NeedleApp.instance.scope.launch(Dispatchers.IO) {
                                runCatching { core.startBlend(name, other) }
                                    .onSuccess { showMessage("$name × $other: ${count(it.toInt(), "song")}.") }
                                    .onFailure { showMessage(it.message ?: "Could not start the blend") }
                            }
                        }
                    }
                }
            }
        }
    }
}

private val JoinedName = Regex(""",|&|\+|/| x | and | feat\.? | ft\. | with | vs\.? """, RegexOption.IGNORE_CASE)

/** An artist's three pictures, as their menu names them. */
private val PictureKinds = listOf("photo" to "Photo", "banner" to "Wide picture", "logo" to "Logo")

/**
 * An artist's pictures and name, from their page's ⋯: one artist or split (a joined name such as
 * "A & B"); for the photo, the wide picture and the logo, Choose picture… (a file), Pick from
 * fanart.tv, and Reset for one of their own.
 */
@Composable
private fun ArtistPictures(name: String, shown: Boolean, onShown: (Boolean) -> Unit, onChanged: () -> Unit) {
    val refresh = { fyi.nnx.needle.ui.invalidateFileStamps(); onChanged() }
    // Kept on the page, not in the sheet: the file picker answers after the sheet has gone.
    val context = androidx.compose.ui.platform.LocalContext.current
    var choosing by remember { mutableStateOf<String?>(null) }
    var fanart by remember { mutableStateOf<String?>(null) }
    val own by rememberLoaded(name, shown, cache = false) { PictureKinds.map { it.first }.filter { runCatching { ownArtistPicture(name, it) }.getOrNull() != null } }
    val pick = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
        val kind = choosing ?: return@rememberLauncherForActivityResult
        pickedFile(context, uri, { core.setArtistPicture(name, kind, it) }) { refresh(); showMessage("Picture kept for $name") }
    }
    val credit by rememberLoaded(name, shown, cache = false) {
        val choice = runCatching { artistCreditChoice(name) }.getOrDefault("")
        val parts = runCatching { artistNames(name) }.getOrDefault(emptyList())
        choice to (parts.size >= 2 || choice.isNotEmpty() || JoinedName.containsMatchIn(name))
    }
    if (shown) MenuSheet(null, name, "Pictures and name", { onShown(false) }, round = true) { act ->
        credit?.takeIf { it.second }?.let { (choice, _) ->
            GroupLabel("Artists")
            MenuGroup {
                fun choose(next: String, said: String) = act {
                    NeedleApp.instance.scope.launch(Dispatchers.IO) {
                        val done = runCatching { core.setArtistCreditChoice(name, next) }
                        withContext(Dispatchers.Main) {
                            NeedleApp.instance.libraryChanged()
                            showMessage(done.fold({ said }, { it.message ?: "Could not change it" }))
                        }
                    }
                }
                choice(Icons.AutoMirrored.Rounded.CallSplit, "Split into separate artists", choice == "separate") { choose("separate", "Split into separate artists") }
                choice(Icons.Rounded.Person, "This is one artist: $name", choice == "one") { choose("one", "Kept as one artist") }
                choice(Icons.Rounded.AutoAwesome, "Let Needle decide", choice.isEmpty()) { choose("", "Needle decides") }
            }
        }
        PictureKinds.forEach { (kind, label) ->
            GroupLabel(label)
            MenuGroup {
                row(Icons.Rounded.Image, "Choose picture…") {
                    choosing = kind
                    act.after { tryOpen("file picker") { pick.launch(arrayOf("image/*")) } }
                }
                row(Icons.Rounded.Collections, "Pick from fanart.tv") { act.after { fanart = kind } }
                if (own.orEmpty().contains(kind)) row(Icons.Rounded.Restore, "Reset") {
                    act {
                        NeedleApp.instance.scope.launch(Dispatchers.Main) {
                            withContext(Dispatchers.IO) { runCatching { core.resetArtistPicture(name, kind) } }
                            refresh()
                        }
                    }
                }
            }
        }
    }
    fanart?.let { kind -> FanartPicker(name, kind, refresh) { fanart = null } }
}

@Composable
private fun GroupLabel(text: String) = Text(
    text,
    style = MaterialTheme.typography.titleSmall,
    color = MaterialTheme.colorScheme.primary,
    modifier = Modifier.padding(start = 16.dp, top = 4.dp),
)

/** All of fanart.tv's pictures of one kind for an artist, best first: a tap keeps one. */
@Composable
private fun FanartPicker(name: String, kind: String, onChanged: () -> Unit, onDismiss: () -> Unit) {
    val choicesLoad = rememberLoaded(name, kind, cache = false) { fanartChoices(name, kind) }
    val choices by choicesLoad
    var saving by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(PictureKinds.firstOrNull { it.first == kind }?.second ?: "Picture") },
        text = {
            when {
                choicesLoad.loading -> Text("Looking on fanart.tv…")
                choices.isNullOrEmpty() -> Text("fanart.tv has no pictures of this kind for $name. Online lookups must be on.")
                else -> Column {
                    LazyVerticalGrid(
                        columns = GridCells.Fixed(if (kind == "photo") 3 else 2),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.heightIn(max = 420.dp),
                    ) {
                        val list = choices.orEmpty()
                        items(list.size) { i ->
                            val c = list[i]
                            coil3.compose.AsyncImage(
                                model = c.preview,
                                contentDescription = "Picture ${i + 1}",
                                contentScale = if (kind == "logo") androidx.compose.ui.layout.ContentScale.Fit else androidx.compose.ui.layout.ContentScale.Crop,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .aspectRatio(if (kind == "photo") 1f else if (kind == "logo") 2.6f else 1.78f)
                                    .clip(RoundedCornerShape(12.dp))
                                    // Grey behind logos: fanart.tv has white ones and black ones.
                                    .background(if (kind == "logo") Color.hsl(0f, 0f, 0.42f) else MaterialTheme.colorScheme.surfaceContainerHighest)
                                    .clickable(enabled = !saving) {
                                        saving = true
                                        NeedleApp.instance.scope.launch(Dispatchers.Main) {
                                            val kept = withContext(Dispatchers.IO) { runCatching { core.pickFanart(name, kind, c.url) } }
                                            kept.onSuccess { showMessage("Picture kept for $name"); onChanged() }
                                                .onFailure { showMessage(it.message ?: "Could not keep that picture") }
                                            onDismiss()
                                        }
                                    },
                            )
                        }
                    }
                    if (choices.orEmpty().size == 1) Text(
                        "This is the only one fanart.tv has of this artist. Choose picture… to use another.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 10.dp),
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Close") } },
    )
}

/** Route.SourceArtist: a source's artist (Apple Music, a plugin), in the same page. */
@Composable
fun SourceArtistScreen(route: Route.SourceArtist) {
    val nav = LocalNav.current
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
    if (menu && artist != null) SourceArtistMenu(artist) { menu = false }
    val playable = came != null && songs.any { it.playable }
    DetailPage(art, name, seed = name, round = true, onPlay = if (playable) ({ playAll(false) }) else null, onMenu = if (artist != null) ({ menu = true }) else null) {
        item(key = "head") {
            DetailHead(
                cover = { m -> Cover(art, name, m, CircleShape) },
                title = name,
                facts = listOfNotNull("Artist", came?.let { it.albums.size + it.singles.size }?.takeIf { it > 0 }?.let { count(it, "release") }).joinToString(" · "),
                note = sourceName,
                coverSize = 200.dp,
                buttons = if (!playable) null else ({
                    PlayButtons({ playAll(false) }, { playAll(true) }) {
                        if (source?.canRadio == true && songs.isNotEmpty()) RoundButton(Icons.Rounded.Radio, "Artist radio") { sourceRadio(route.source, "artist", route.id, name) }
                    }
                }),
            )
        }
        when (load) {
            is SourceLoad.Out -> item(key = "wait") { if (pastPlaceholderTime(load.since)) Column { repeat(5) { RowPlaceholder() } } }
            is SourceLoad.Failed -> item(key = "failed") { SourceLine(plainSourceError(sourceName, load.sentence), page.retry) }
            is SourceLoad.Came -> {
                val c = load.value
                if (songs.isEmpty() && c.albums.isEmpty() && c.singles.isEmpty() && c.appearsOn.isEmpty() && c.videos.isEmpty()) {
                    item(key = "none") { SourceLine("$sourceName gave nothing for this artist.", null, openIn(sourceName, c.artist.webUrl)) }
                } else {
                    if (rows.isNotEmpty()) {
                        item(key = "top-title") { SectionTitle("Top songs") }
                        rankedSongs(rows.take(5), isPlaying = { row -> playingNow != null && (SourceSongs.of(row.id)?.let { playingNow.isPlayingAs(it) } ?: (playingNow.id == row.id)) }) { i -> playSourceSongs(songs, i) }
                    }
                    if (c.albums.isNotEmpty()) {
                        item(key = "albums-title") { SectionTitle("Albums", detail = count(c.albums.size, "album")) }
                        item(key = "albums") { AlbumGrid(c.albums.map { it.tile() }) { a -> SourceItems.album(a.key)?.let { nav.open(it.route()) } } }
                    }
                    if (c.singles.isNotEmpty()) {
                        item(key = "singles-title") { SectionTitle("Singles and EPs") }
                        item(key = "singles") { SourceAlbumShelf(c.singles) }
                    }
                    if (c.appearsOn.isNotEmpty()) {
                        item(key = "appears-title") { SectionTitle("Appears on") }
                        item(key = "appears") { SourceAlbumShelf(c.appearsOn) }
                    }
                    if (c.videos.isNotEmpty()) item(key = "videos") { SourceVideoShelf("Videos", c.videos) }
                }
            }
        }
    }
}
