package fyi.nnx.needle.m3e.library

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.widthIn
import fyi.nnx.needle.m3e.adaptive.LocalNavRail
import fyi.nnx.needle.m3e.adaptive.LocalFold
import fyi.nnx.needle.m3e.LocalAlbumOrigin
import fyi.nnx.needle.m3e.albumHero
import fyi.nnx.needle.ui.rememberTileId
import fyi.nnx.needle.ui.AlphabetBar
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import fyi.nnx.needle.ui.LocalRows
import fyi.nnx.needle.ui.QuickScroll
import fyi.nnx.needle.ui.indexLetter
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.Genre
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.extras.AlbumMenu
import fyi.nnx.needle.m3e.extras.FolderMenu
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.FadingChipRow
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.ArtistOrders
import fyi.nnx.needle.ui.LibraryView
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Sheet
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.YearStoryUi
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.storyYear

/** The Library's kinds, in the connected group (all four fit, rule "connected groups fit"). */
private enum class Kind(val label: String) { Playlists("Playlists"), Albums("Albums"), Artists("Artists"), Songs("Songs") }

/** Album and song orders, as today's Library has them. */
enum class Order(val label: String) { Recent("Recently added"), Title("Title"), Artist("Artist") }

private fun sortAlbums(albums: List<Album>, order: Order) = when (order) {
    Order.Recent -> albums.sortedByDescending { it.addedAt }
    Order.Title -> albums.sortedBy { it.title.lowercase() }
    Order.Artist -> albums.sortedBy { it.artist.lowercase() }
}

/**
 * Route.Library: the Library tab (drawings pages-real "Library, scrolled", more "Library,
 * light"). The title with Search and the order; the connected group Playlists / Albums /
 * Artists / Songs pinned under it; a quiet line with the count and the order; then the kind:
 * covers two across with 28 dp corners, artists in circles, songs as a plain list. A row of
 * chips above leads to Favorites, Recently added, History, Genres, Folders and Explore. Pull
 * down to read the music folders again.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LibraryScreen() {
    val nav = LocalNav.current
    var kind by rememberSaveable { mutableStateOf(Kind.Albums) }
    var albumOrder by rememberSaveable { mutableStateOf(Order.Recent) }
    var songOrder by rememberSaveable { mutableStateOf(Order.Title) }
    var orderMenu by remember { mutableStateOf(false) }
    val scan by NeedleApp.instance.scan.collectAsState()
    val tabletop = LocalFold.current?.tabletop == true && LocalNavRail.current
    val kinds: @Composable () -> Unit = {
        ConnectedGroup(Kind.entries.map { it.label }, kind.ordinal, { kind = Kind.entries[it] },
            if (tabletop) Modifier.fillMaxWidth() else Modifier.padding(horizontal = Margin, vertical = 4.dp),
            compact = tabletop)
    }
    M3Page(
        "Library",
        compactTitle = if (tabletop) kinds else null,
        actions = {
            IconButton(onClick = { nav.open(Route.Search) }) { Icon(Icons.Rounded.Search, "Search") }
            if (kind == Kind.Playlists) IconButton(onClick = { Ui.sheet.value = Sheet.NewPlaylist(emptyList()) }) { Icon(Icons.Rounded.Add, "New playlist") }
            else IconButton(onClick = { orderMenu = true }) { Icon(Icons.AutoMirrored.Rounded.Sort, "Order") }
        },
    ) { padding ->
        val direction = LocalLayoutDirection.current
        PullToRefreshBox(
            isRefreshing = scan.running,
            onRefresh = { runCatching { core.rescan() } },
            modifier = Modifier.fillMaxSize().padding(top = padding.calculateTopPadding()),
        ) {
            Column(Modifier.fillMaxSize()) {
                if (!tabletop) kinds()
                val inner = PaddingValues(
                    start = padding.calculateStartPadding(direction),
                    end = padding.calculateEndPadding(direction),
                    top = 4.dp,
                    bottom = padding.calculateBottomPadding(),
                )
                val orderLine: @Composable (String?) -> Unit = { counted ->
                    when (kind) {
                        Kind.Albums -> CountLine(counted, albumOrder.label, orderMenu, { orderMenu = it }) { close ->
                            Order.entries.forEach { o -> Pick(o.label, o == albumOrder) { close(); albumOrder = o } }
                            HorizontalDivider()
                            ViewPicks(LibraryView.albumsAsList.collectAsState().value, close, LibraryView::setAlbums)
                        }
                        Kind.Artists -> {
                            val more by NeedleApp.instance.more.collectAsState()
                            CountLine(counted, ArtistOrders.firstOrNull { it.first == more.artistOrder }?.second ?: "A–Z", orderMenu, { orderMenu = it }) { close ->
                                ArtistOrderPicks(close)
                                HorizontalDivider()
                                ViewPicks(LibraryView.artistsAsList.collectAsState().value, close, LibraryView::setArtists)
                            }
                        }
                        Kind.Songs -> CountLine(counted, songOrder.label, orderMenu, { orderMenu = it }) { close ->
                            (Order.entries - Order.Recent).forEach { o -> Pick(o.label, o == songOrder) { close(); songOrder = o } }
                        }
                        Kind.Playlists -> CountLine(counted, null, false, {}) { }
                    }
                }
                val background = MaterialTheme.colorScheme.background
                Box(Modifier.weight(1f).fillMaxWidth().drawWithContent {
                    drawContent()
                    val edge = 12.dp.toPx()
                    drawRect(Brush.verticalGradient(listOf(background, Color.Transparent), endY = edge),
                        size = size.copy(height = edge))
                }) {
                    when (kind) {
                        Kind.Albums -> AlbumsKind(inner, albumOrder, top = { Shortcuts() }, line = orderLine)
                        Kind.Artists -> ArtistsKind(inner, top = { Shortcuts() }, line = orderLine)
                        Kind.Songs -> SongsKind(inner, songOrder, top = { Shortcuts() }, line = orderLine)
                        Kind.Playlists -> PlaylistsKind(inner, top = { Shortcuts() }, line = orderLine)
                    }
                }
            }
        }
    }
}

/**
 * The ways to the library's other pages, as chips that fade at the edge: Favorites, Recently
 * added, History, Genres, Folders, and Explore's Record crate, Genre map, In numbers, Your year.
 */
@Composable
fun Shortcuts() {
    val nav = LocalNav.current
    val year by rememberLoaded { storyYear() }
    FadingChipRow() {
        Shortcut("Favorites") { nav.open(Route.Favorites) }
        Shortcut("Recently added") { nav.open(Route.RecentlyAdded) }
        Shortcut("History") { nav.open(Route.History) }
        Shortcut("Genres") { nav.open(Route.Genres) }
        Shortcut("Folders") { nav.open(Route.Folder(null)) }
        Shortcut("Record crate") { nav.open(Route.Crate) }
        Shortcut("Genre map") { nav.open(Route.MoodMap) }
        Shortcut("In numbers") { nav.open(Route.Numbers) }
        year?.let { y -> Shortcut("Your $y") { YearStoryUi.open(y, "library") } }
    }
}

@Composable
private fun Shortcut(label: String, onClick: () -> Unit) {
    androidx.compose.material3.AssistChip(onClick = onClick, label = { Text(label, maxLines = 1) })
}

/** The quiet line under the group: the count at the left, the order (a menu) at the right. */
@Composable
fun CountLine(counted: String?, order: String?, open: Boolean, setOpen: (Boolean) -> Unit, items: @Composable (close: () -> Unit) -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = Margin + 4.dp, end = 4.dp).heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(counted.orEmpty(), style = MaterialTheme.typography.bodyMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
        if (order != null) Box {
            TextButton(onClick = { setOpen(true) }) {
                Text(order, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Icon(Icons.AutoMirrored.Rounded.Sort, null, Modifier.padding(start = 6.dp).size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            DropdownMenu(open, { setOpen(false) }) { items { setOpen(false) } }
        }
    }
}

@Composable
fun Pick(label: String, on: Boolean, onClick: () -> Unit) = DropdownMenuItem(
    text = { Text(label) },
    trailingIcon = { if (on) Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.primary) },
    onClick = onClick,
)

@Composable
private fun ViewPicks(asList: Boolean, close: () -> Unit, choose: (Boolean) -> Unit) {
    Pick("Grid", !asList) { close(); choose(false) }
    Pick("List", asList) { close(); choose(true) }
}

/** The artists' orders, Only album artists, and Hide Various Artists-only (kept in the core's choices). */
@Composable
fun ArtistOrderPicks(close: () -> Unit) {
    val more by NeedleApp.instance.more.collectAsState()
    ArtistOrders.forEach { (id, label) -> Pick(label, id == more.artistOrder) { close(); NeedleApp.instance.updateMore { it.copy(artistOrder = id) } } }
    HorizontalDivider()
    Pick("Only album artists", more.albumArtistsOnly) { close(); NeedleApp.instance.updateMore { it.copy(albumArtistsOnly = !it.albumArtistsOnly) } }
    Pick("Hide Various Artists-only", more.hideCompilationArtists) { close(); NeedleApp.instance.updateMore { it.copy(hideCompilationArtists = !it.hideCompilationArtists) } }
}

private fun LazyGridScope.full(key: Any, content: @Composable () -> Unit) = item(key = key, span = { GridItemSpan(maxLineSpan) }) { content() }

/** Every album: two across a phone with 28 dp corners (as many 160 dp ones as fit a tablet), or a list. */
@Composable
fun AlbumsKind(padding: PaddingValues, order: Order, top: @Composable () -> Unit = {}, line: @Composable (String?) -> Unit) {
    val load = rememberLoaded { albums() }
    val albums by load
    val list = remember(albums, order) { albums?.let { sortAlbums(it, order) }.orEmpty() }
    val gap = LocalRows.current.gap
    val asList by LibraryView.albumsAsList.collectAsState()
    val counted = albums?.let { count(it.size, "album") }
    val index: (Int) -> String? = { i -> list.getOrNull(i - 2)?.let { indexLetter(if (order == Order.Artist) it.artist else it.title) } }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val rail = Modifier.align(Alignment.CenterEnd).padding(bottom = padding.calculateBottomPadding())
        if (asList) {
            val state = rememberLazyListState()
            LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = padding) {
                item(key = "top") { top() }
                item(key = "line") { line(counted) }
                if (load.loading) items(8) { RowPlaceholder() }
                items(list, key = { it.key }) { AlbumRow(it) }
            }
            QuickScroll(state, list.size + 2, rail, index)
        } else {
            val state = rememberLazyGridState()
            LazyVerticalGrid(
                // The library can be phone-sized beside a temporary player pane.
                if (LocalNavRail.current && maxWidth < 340.dp) GridCells.Fixed(2)
                else GridCells.Adaptive(if (LocalFold.current != null) 110.dp else if (LocalNavRail.current) 136.dp else 150.dp),
                Modifier.fillMaxSize(),
                state = state,
                contentPadding = PaddingValues(start = Margin, end = Margin, top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding()),
                horizontalArrangement = Arrangement.spacedBy(gap),
                verticalArrangement = Arrangement.spacedBy(gap),
            ) {
                full("header") {
                    Column(Modifier.fullBleed()) {
                        top()
                        line(counted)
                    }
                }
                if (load.loading) items(6) { TilePlaceholder(shape = M3Corners.BigCover) }
                items(list.size, key = { list[it].key }) { i -> AlbumTile(list[i], shape = M3Corners.BigCover) }
                if (albums != null && list.isEmpty()) full("empty") { QuietLine("No albums yet.") }
            }
            QuickScroll(state, list.size + 1, rail) { index(it + 1) }
        }
    }
}

/** An album as a list row: its cover, name and artist; a long press opens its menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun AlbumRow(album: Album) {
    val nav = LocalNav.current
    val tile = rememberTileId()
    val origin = LocalAlbumOrigin.current
    var menu by remember { mutableStateOf(false) }
    val haptic = LocalHapticFeedback.current
    if (menu) AlbumMenu(album) { menu = false }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .clip(RoundedCornerShape(20.dp))
            .combinedClickable(onLongClickLabel = "More", onLongClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress); menu = true }) { origin?.select(tile, album.key); nav.open(Route.AlbumPage(album)) }
            .heightIn(min = LocalRows.current.height)
            .padding(horizontal = 12.dp, vertical = LocalRows.current.pad / 2),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Cover(album.artwork, album.title + album.artist, Modifier.albumHero(album.key, tile).size(LocalRows.current.cover), M3Corners.Thumb)
        Column(Modifier.weight(1f)) {
            Text(album.title.ifBlank { "Unknown album" }, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(listOfNotNull(album.artist.ifBlank { "Unknown artist" }, album.year.takeIf { it > 0 }?.toString()).joinToString(" · "), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Every artist in the order chosen: circles three across a phone, or rows. */
@Composable
fun ArtistsKind(padding: PaddingValues, top: @Composable () -> Unit = {}, line: @Composable (String?) -> Unit) {
    val more by NeedleApp.instance.more.collectAsState()
    val load = rememberLoaded(more.artistOrder, more.albumArtistsOnly, more.hideCompilationArtists) { artistsBy("", more.artistOrder, more.albumArtistsOnly) }
    val artists by load
    val list = artists.orEmpty()
    val gap = LocalRows.current.gap
    val asList by LibraryView.artistsAsList.collectAsState()
    val letters = remember(list) {
        val firsts = linkedMapOf<String, Int>()
        list.forEachIndexed { i, artist -> firsts.putIfAbsent(artist.letter, i) }
        firsts
    }
    val alphabetical = more.artistOrder == "name" && letters.size > 3
    val gutter = if (alphabetical) 32.dp else 0.dp
    val scope = rememberCoroutineScope()
    val counted = artists?.let { count(it.size, "artist") }
    val nav = LocalNav.current
    val index: (Int) -> String? = { i -> list.getOrNull(i - 2)?.let { indexLetter(it.name) } }
    Box(Modifier.fillMaxSize()) {
        val rail = Modifier.align(Alignment.CenterEnd).padding(bottom = padding.calculateBottomPadding())
        if (asList) {
            val state = rememberLazyListState()
            LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = padding) {
                item(key = "top") { top() }
                item(key = "line") { line(counted) }
                if (load.loading) items(8) { RowPlaceholder() }
                items(list, key = { "artist:" + it.name }) { a ->
                    val picture = rememberArtistPicture(a.name, a.artwork)
                    Row(
                        Modifier.fillMaxWidth().padding(end = gutter).padding(horizontal = 8.dp).clip(RoundedCornerShape(20.dp))
                            .combinedClickable(onClickLabel = "Open") { nav.open(Route.Artist(a.name)) }
                            .heightIn(min = LocalRows.current.height).padding(horizontal = 12.dp, vertical = LocalRows.current.pad / 2),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        ArtistPicture(picture, a.name, Modifier.size(LocalRows.current.cover))
                        Column(Modifier.weight(1f)) {
                            Text(a.name.ifBlank { "Unknown artist" }, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(listOf(count(a.albums.toInt(), "album"), count(a.songs.toInt(), "song")).joinToString(" · "), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
            if (alphabetical) {
                AlphabetBar(letters.keys.toList(), rail.padding(end = 4.dp)) { letter ->
                    letters[letter]?.let { scope.launch { state.scrollToItem(it + 2) } }
                }
            } else QuickScroll(state, list.size + 2, rail, index)
        } else {
            val state = rememberLazyGridState()
            LazyVerticalGrid(
                GridCells.Adaptive(104.dp),
                Modifier.fillMaxSize(),
                state = state,
                contentPadding = PaddingValues(start = Margin, end = Margin + gutter, top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding()),
                horizontalArrangement = Arrangement.spacedBy(gap),
                verticalArrangement = Arrangement.spacedBy(gap),
            ) {
                full("header") {
                    Column(Modifier.fullBleed(gutter)) {
                        top()
                        line(counted)
                    }
                }
                if (load.loading) items(9) { TilePlaceholder(shape = CircleShape) }
                items(list.size, key = { "artist:" + list[it].name }) { i -> ArtistTile(list[i]) }
                if (artists != null && list.isEmpty()) full("empty") { QuietLine("No artists yet.") }
            }
            if (alphabetical) {
                AlphabetBar(letters.keys.toList(), rail.padding(end = 4.dp)) { letter ->
                    letters[letter]?.let { scope.launch { state.scrollToItem(it + 1) } }
                }
            } else QuickScroll(state, list.size + 1, rail) { index(it + 1) }
        }
    }
}

/** Every song, by title or artist: a plain list, with Play and Shuffle above it. */
@Composable
fun SongsKind(padding: PaddingValues, order: Order, top: @Composable () -> Unit = {}, line: @Composable (String?) -> Unit) {
    val load = rememberLoaded { songs() }
    val songs by load
    val list = remember(songs, order) {
        songs.orEmpty().let { s -> if (order == Order.Artist) s.sortedBy { it.artist.lowercase() } else s.sortedBy { it.title.lowercase() } }
    }
    val playing = rememberPlayingId()
    val state = rememberLazyListState()
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = padding) {
            item(key = "top") { top() }
            item(key = "line") { line(songs?.let { count(it.size, "song") }) }
            if (list.isNotEmpty()) item(key = "play") { PlayShuffle({ playSongs(list.map { it.id }) }, { playSongs(list.map { it.id }.shuffled()) }) }
            if (load.loading) items(8) { RowPlaceholder() }
            items(list.size, key = { list[it].id }) { i ->
                val s = list[i]
                SongRow(s, playing = s.id == playing) { playSongs(list.map { it.id }, i) }
            }
            if (songs != null && list.isEmpty()) item { QuietLine("No songs yet.") }
        }
        QuickScroll(state, list.size + 3, Modifier.align(Alignment.CenterEnd).padding(bottom = padding.calculateBottomPadding())) { i ->
            list.getOrNull(i - 3)?.let { indexLetter(if (order == Order.Artist) it.artist else it.title) }
        }
    }
}

/** Your playlists: New playlist and New smart playlist first, then each as a row. */
@Composable
fun PlaylistsKind(padding: PaddingValues, top: @Composable () -> Unit = {}, line: @Composable (String?) -> Unit) {
    val load = rememberLoaded { playlists() }
    val playlists by load
    val list = playlists.orEmpty()
    val nav = LocalNav.current
    LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
        item(key = "top") { top() }
        item(key = "line") { line(playlists?.let { count(it.size, "playlist") }) }
        item(key = "new") {
            FlowRow(Modifier.padding(horizontal = Margin, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilledTonalButton(onClick = { Ui.sheet.value = Sheet.NewPlaylist(emptyList()) }, modifier = Modifier.heightIn(min = 48.dp), contentPadding = PaddingValues(horizontal = 10.dp)) {
                    Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null, Modifier.size(20.dp)); Spacer(Modifier.width(8.dp)); Text("New playlist")
                }
                androidx.compose.material3.OutlinedButton(onClick = { Ui.sheet.value = Sheet.NewPlaylist(emptyList(), smart = true) }, modifier = Modifier.heightIn(min = 48.dp), contentPadding = PaddingValues(horizontal = 10.dp)) {
                    Icon(Icons.Rounded.AutoAwesome, null, Modifier.size(20.dp)); Spacer(Modifier.width(8.dp)); Text("Smart playlist")
                }
            }
        }
        if (load.loading) items(6) { RowPlaceholder() }
        if (playlists != null && list.isEmpty()) item { QuietLine("No playlists yet. Make one with New playlist.") }
        items(list, key = { it.id }) { p ->
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 8.dp).clip(RoundedCornerShape(20.dp))
                    .combinedClickable(onClickLabel = "Open") { nav.open(Route.Playlist(p.id, p.name)) }
                    .heightIn(min = LocalRows.current.height).padding(horizontal = 12.dp, vertical = LocalRows.current.pad / 2),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                PlaylistCover(p, Modifier.size(LocalRows.current.cover), M3Corners.Thumb)
                Column(Modifier.weight(1f)) {
                    Text(p.name.ifBlank { "Playlist" }, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(playlistLine(p), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                }
            }
        }
    }
}

/** Play (filled, the area's one strong colour) and Shuffle (tonal), side by side. */
@Composable
fun PlayShuffle(onPlay: () -> Unit, onShuffle: () -> Unit, modifier: Modifier = Modifier, extra: (@Composable () -> Unit)? = null) {
    Row(modifier.widthIn(max = 512.dp).fillMaxWidth().padding(horizontal = Margin, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        androidx.compose.material3.Button(onClick = onPlay, contentPadding = PaddingValues(horizontal = 8.dp), modifier = Modifier.weight(1f).heightIn(min = 52.dp)) {
            Icon(Icons.Rounded.PlayArrow, null, Modifier.size(22.dp)); Spacer(Modifier.width(8.dp)); Text("Play", style = MaterialTheme.typography.titleSmall)
        }
        FilledTonalButton(onClick = onShuffle, contentPadding = PaddingValues(horizontal = 8.dp), modifier = Modifier.weight(1f).heightIn(min = 52.dp)) {
            Icon(Icons.Rounded.Shuffle, null, Modifier.size(22.dp)); Spacer(Modifier.width(8.dp)); Text("Shuffle", style = MaterialTheme.typography.titleSmall)
        }
        extra?.invoke()
    }
}

// ---------- The kinds as their own pages (from Home's See all, the side bar of old)

@Composable
fun PlaylistsScreen() = M3Page("Playlists") { p -> PlaylistsKind(p, line = { c -> CountLine(c, null, false, {}) {} }) }

@Composable
fun AlbumsScreen() {
    var order by rememberSaveable { mutableStateOf(Order.Recent) }
    var open by remember { mutableStateOf(false) }
    M3Page("Albums") { p ->
        AlbumsKind(p, order) { c ->
            CountLine(c, order.label, open, { open = it }) { close ->
                Order.entries.forEach { o -> Pick(o.label, o == order) { close(); order = o } }
                HorizontalDivider()
                ViewPicks(LibraryView.albumsAsList.collectAsState().value, close, LibraryView::setAlbums)
            }
        }
    }
}

@Composable
fun ArtistsScreen() {
    var open by remember { mutableStateOf(false) }
    val more by NeedleApp.instance.more.collectAsState()
    M3Page("Artists") { p ->
        ArtistsKind(p) { c ->
            CountLine(c, ArtistOrders.firstOrNull { it.first == more.artistOrder }?.second ?: "A–Z", open, { open = it }) { close ->
                ArtistOrderPicks(close)
                HorizontalDivider()
                ViewPicks(LibraryView.artistsAsList.collectAsState().value, close, LibraryView::setArtists)
            }
        }
    }
}

@Composable
fun SongsScreen() {
    var order by rememberSaveable { mutableStateOf(Order.Title) }
    var open by remember { mutableStateOf(false) }
    M3Page("Songs") { p ->
        SongsKind(p, order) { c ->
            CountLine(c, order.label, open, { open = it }) { close -> (Order.entries - Order.Recent).forEach { o -> Pick(o.label, o == order) { close(); order = o } } }
        }
    }
}

/** Route.Genres: each genre as a tile in its cover's colours; a tap opens its songs. */
@Composable
fun GenresScreen() {
    val load = rememberLoaded { genres() }
    val genres by load
    M3Page("Genres", subtitle = genres?.let { count(it.size, "genre") }) { p ->
        LazyVerticalGrid(
            GridCells.Adaptive(160.dp),
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = Margin, end = Margin, top = p.calculateTopPadding() + 4.dp, bottom = p.calculateBottomPadding()),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (load.loading) items(8) { Box(Modifier.fillMaxWidth().heightIn(min = 112.dp).clip(M3Corners.Cover).background(MaterialTheme.colorScheme.surfaceContainerHigh)) }
            items(genres.orEmpty().size, key = { genres!![it].name }) { i -> GenreTile(genres!![i]) }
            if (genres?.isEmpty() == true) full("empty") { QuietLine("No genres in your tags yet.") }
        }
    }
}

@Composable
fun GenreTile(genre: Genre, modifier: Modifier = Modifier, onClick: (() -> Unit)? = null) {
    val nav = LocalNav.current
    BrowseTile(genre.name.ifBlank { "No genre" }, genre.artwork, modifier.fillMaxWidth(), count(genre.songs.toInt(), "song")) {
        if (onClick != null) onClick() else nav.open(Route.Genre(genre.name))
    }
}

/** A folder row: its icon (or cover), name and grey line; a long press opens the folder menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun FolderRow(path: String, name: String, detail: String, artwork: String?, onClick: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val haptic = LocalHapticFeedback.current
    if (menu) FolderMenu(path, name) { menu = false }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .clip(RoundedCornerShape(20.dp))
            .combinedClickable(onLongClickLabel = "More for this folder", onLongClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress); menu = true }, onClick = onClick)
            .heightIn(min = LocalRows.current.height)
            .padding(horizontal = 12.dp, vertical = LocalRows.current.pad / 2),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (artwork != null) Cover(artwork, name, Modifier.size(48.dp), M3Corners.Thumb)
        else Box(Modifier.size(48.dp).clip(M3Corners.Thumb).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
            Icon(Icons.Rounded.Folder, null, tint = MaterialTheme.colorScheme.onSecondaryContainer)
        }
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (fyi.nnx.needle.ui.folderBusy(path)) androidx.compose.material3.CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
    }
}

/**
 * A grid's full-width row (the chips, the count line) out to the page's edges: the grid's own side
 * margin is taken back, so these rows line up with the same rows in the lists.
 */
private fun Modifier.fullBleed(endGutter: androidx.compose.ui.unit.Dp = 0.dp): Modifier = layout { measurable, constraints ->
    val margin = Margin.roundToPx()
    val extra = margin * 2 + endGutter.roundToPx()
    val wide = constraints.copy(minWidth = constraints.minWidth + extra, maxWidth = if (constraints.hasBoundedWidth) constraints.maxWidth + extra else constraints.maxWidth)
    val placeable = measurable.measure(wide)
    layout(constraints.constrainWidth(placeable.width - extra), placeable.height) { placeable.placeRelative(-margin, 0) }
}
