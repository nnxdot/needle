package fyi.nnx.needle.m3e.home

import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.FolderOpen
import fyi.nnx.needle.m3e.pages.isAlbumRun
import fyi.nnx.needle.ui.SourceHome
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.foundation.lazy.rememberLazyListState
import fyi.nnx.needle.m3e.library.MusicShelf
import fyi.nnx.needle.m3e.kit.FadingChipRow
import fyi.nnx.needle.m3e.kit.M3FilterChip
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.IconButton
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.foundation.layout.widthIn
import fyi.nnx.needle.m3e.adaptive.LocalNavRail
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.repeatOnLifecycle
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.Playlist
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.extras.AlbumMenu
import fyi.nnx.needle.m3e.extras.YearCard
import fyi.nnx.needle.m3e.kit.AvatarButton
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.PlayingBadge
import fyi.nnx.needle.m3e.kit.pressSquash
import fyi.nnx.needle.m3e.library.AlbumShelf
import fyi.nnx.needle.m3e.library.ArtistShelf
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.PlaylistCover
import fyi.nnx.needle.m3e.library.SectionTitle
import fyi.nnx.needle.m3e.library.TilePlaceholder
import fyi.nnx.needle.m3e.pages.sourceShelves
import fyi.nnx.needle.m3e.pages.sourceTroubles
import fyi.nnx.needle.m3e.radio.playMix
import fyi.nnx.needle.m3e.radio.startYourStationNow
import fyi.nnx.needle.m3e.library.MusicAccessCard
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.StartStation
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.playPlaylist
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.playingSongId
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.startedFrom
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Route.Home: the Home tab (drawings pages-real "Home, at the top", more "Home, light"). The
 * greeting at 30 with your picture (Settings, rule 7), three quick buttons (Shuffle all, Liked,
 * History), Start fast, the shelves (Recently played first), the year card in December, Made
 * from your music (your playlists), the rest of today's shelves, then each source's.
 */
internal val LocalSourceHome = compositionLocalOf<SourceHome> { error("Missing source Home") }

@Composable
fun HomeScreen() {
    val nav = LocalNav.current
    val homeLoad = rememberLoaded {
        val shelves = homeShelves(20u)
        val lists = playlists()
        HomeData(shelves, quickStarts(shelves, lists), lists.filter { it.songs > 0u || it.smart }.take(12))
    }
    val home by homeLoad
    val songCount by rememberLoaded { songCount() }
    val scan by NeedleApp.instance.scan.collectAsState()
    val days by rememberLoaded { onThisDay(java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000, 12u) }
    val playlists = home?.playlists
    val sourceHome = LocalSourceHome.current
    val hasLibrary = (songCount ?: 0u) > 0u
    val filters = sourceHome.sources.size > 1 || (sourceHome.on && hasLibrary)
    var filter by rememberSaveable { mutableStateOf<String?>(null) }
    val selected = filter?.takeIf { id -> filters && (id.isEmpty() && hasLibrary || sourceHome.sources.any { it.id == id }) }
    val showLocal = hasLibrary && selected.isNullOrEmpty()
    val streams = sourceHome.on && selected != ""
    val available = sourceHome.shelves.filter { selected == null || it.first.id == selected }
    // A streaming-only book already shows this release with Play and Shuffle on the right.
    val featured = if (nav.listPane && nav.detail == null && songCount == 0u && selected == null &&
        available.size > 1 && NowPlaying.rememberSong() == null
    ) available.indexOfFirst { (_, shelf) -> shelf.songs.any { it.playable } } else -1
    val shelves = available.filterIndexed { i, (_, shelf) -> i != featured || !shelf.isAlbumRun() || shelf.songs.any { !it.playable } }
    val issues = sourceHome.troubles.filter { selected == null || it.source.id == selected }
    val state = rememberLazyListState()
    fun select(id: String?) {
        filter = id
        state.requestScrollToItem(0)
    }
    M3Page(
        greeting(),
        actions = {
            if (sourceHome.on || !hasLibrary) IconButton(onClick = sourceHome.retry, enabled = !sourceHome.loading) {
                Icon(Icons.Rounded.Refresh, "Refresh streaming Home")
            }
            if (!LocalNavRail.current) AvatarButton({ nav.open(Route.Settings) }, Modifier.padding(end = 8.dp))
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(top = padding.calculateTopPadding())) {
            if (filters) {
                FadingChipRow {
                    M3FilterChip("All", selected == null, { select(null) })
                    if (hasLibrary) M3FilterChip("Your library", selected == "", { select("") })
                    sourceHome.sources.forEach { source ->
                        M3FilterChip(source.name, selected == source.id, { select(source.id) })
                    }
                }
            }
            LazyColumn(Modifier.weight(1f).fillMaxWidth(), state = state,
                contentPadding = PaddingValues(bottom = padding.calculateBottomPadding())) {
                item(key = "home-top") {
                    if (showLocal && !streams) QuickButtons() else Spacer(Modifier.height(4.dp))
                }
                // Streaming has its own loading and retry states, independent of local scans.
                val lead = if (showLocal && home != null) shelves.take(1) else shelves
                if (streams) {
                    sourceShelves(lead, showSource = selected == null)
                    sourceTroubles(issues, sourceHome.retry)
                    if (shelves.isEmpty() && issues.isEmpty()) {
                        if (sourceHome.loading) item(key = "source-loading") { ShelfPlaceholder() }
                        else item(key = "source-empty") {
                            Row(Modifier.fillMaxWidth().padding(start = Margin, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                                Text("No recommendations yet", style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                                TextButton(onClick = { nav.open(Route.Plugins) }) { Text("Sources") }
                                TextButton(onClick = sourceHome.retry) { Text("Retry") }
                            }
                        }
                    }
                }
                if (!showLocal) {
                    when {
                        streams && songCount == 0u -> item(key = "add-own") { AddOwnMusicRow(scan.running) }
                        streams -> Unit
                        sourceHome.loading || songCount == null -> item { ShelfPlaceholder() }
                        else -> item { HomeEmpty(scan.running, scan.scanned) }
                    }
                    return@LazyColumn
                }
                item(key = "start") { StartFast(home?.starts) }
                val h = home?.shelves
                if (h == null) {
                    item { SectionTitle("Recently played") }
                    item { ShelfPlaceholder() }
                    return@LazyColumn
                }
                if (h.recent.isNotEmpty()) {
                    item(key = "recent-title") { SectionTitle("Recently played", onMore = { nav.open(Route.History) }) }
                    item(key = "recent") { AlbumShelf(h.recent) }
                }
                // December: the year card (none from January to November).
                item(key = "year") { YearCard("home", home = true, modifier = Modifier.padding(top = 16.dp)) }
                playlists?.takeIf { it.isNotEmpty() }?.let { list ->
                    item(key = "made-title") { SectionTitle("Made from your music", onMore = { nav.open(Route.Playlists) }) }
                    item(key = "made") { MadeShelf(list) }
                }
                if (h.added.isNotEmpty()) {
                    item(key = "added-title") { SectionTitle("New in your library", onMore = { nav.open(Route.RecentlyAdded) }) }
                    item(key = "added") { AlbumShelf(h.added) }
                }
                if (h.mostPlayed.isNotEmpty()) {
                    item(key = "repeat-title") { SectionTitle("On repeat", detail = "Your most played albums") }
                    item(key = "repeat") { AlbumShelf(h.mostPlayed) }
                }
                days.orEmpty().forEach { day ->
                    if (day.albums.isNotEmpty()) {
                        item(key = "day-title/${day.yearsAgo}") { SectionTitle("On this day", detail = if (day.yearsAgo == 1) "A year ago" else "${day.yearsAgo} years ago") }
                        item(key = "day/${day.yearsAgo}") { AlbumShelf(day.albums) }
                    }
                }
                if (h.favorites.isNotEmpty()) {
                    item(key = "fav-title") { SectionTitle("Favorites", detail = "Albums with the songs you love", onMore = { nav.open(Route.Favorites) }) }
                    item(key = "fav") { AlbumShelf(h.favorites) }
                }
                if (h.artists.size >= 2) {
                    item(key = "artists-title") { SectionTitle("Artists you play most", onMore = { nav.open(Route.Artists) }) }
                    item(key = "artists") { ArtistShelf(h.artists) }
                }
                if (streams) sourceShelves(shelves.drop(lead.size), lead)
            }
        }
    }
}

/**
 * Home's title: a greeting for the hour (5-11 morning, 12-17 afternoon, 18-21 evening, else
 * night), read again each minute while Home shows.
 */
@Composable
private fun greeting(): String {
    var hour by remember { mutableIntStateOf(java.time.LocalTime.now().hour) }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            while (true) {
                hour = java.time.LocalTime.now().hour
                delay(60_000)
            }
        }
    }
    return when (hour) {
        in 5..11 -> "Good morning"
        in 12..17 -> "Good afternoon"
        in 18..21 -> "Good evening"
        else -> "Good night"
    }
}

/** The three quick buttons under the greeting: Shuffle all (tonal), Liked, and History. */
@Composable
private fun QuickButtons() {
    val nav = LocalNav.current
    Row(
        Modifier.padding(horizontal = Margin, vertical = 4.dp).widthIn(max = 452.dp).fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FilledTonalButton(onClick = { playMix { searchSongIds("") } }, modifier = Modifier.weight(1.18f).heightIn(min = 50.dp), contentPadding = PaddingValues(horizontal = 8.dp)) {
            Icon(Icons.Rounded.Shuffle, null, Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
            Text("Shuffle all", maxLines = 1)
        }
        FilledTonalButton(
            onClick = { nav.open(Route.Favorites) },
            modifier = Modifier.weight(1f).heightIn(min = 50.dp),
            contentPadding = PaddingValues(horizontal = 8.dp),
            colors = ButtonDefaults.filledTonalButtonColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh, contentColor = MaterialTheme.colorScheme.onSurface),
        ) {
            Icon(Icons.Rounded.FavoriteBorder, null, Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
            Text("Favorites", maxLines = 1)
        }
        FilledTonalIconButton(
            onClick = { nav.open(Route.History) },
            modifier = Modifier.size(50.dp),
            colors = IconButtonDefaults.filledTonalIconButtonColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh, contentColor = MaterialTheme.colorScheme.onSurface),
        ) {
            Icon(Icons.Rounded.History, "History")
        }
    }
}

/** One of Start fast's tiles: Favorites, your station, an album or a playlist; [ids] tell when it plays. */
private class QuickStart(
    val key: String,
    val name: String,
    val album: Album? = null,
    val playlist: Playlist? = null,
    val ids: Set<String> = emptySet(),
)

private class HomeData(val shelves: fyi.nnx.needle.core.HomeShelves, val starts: List<QuickStart>, val playlists: List<Playlist>)

/**
 * Start fast, as today: Favorites (with a loved song), your station, the two albums played most,
 * the first two playlists with songs, then albums played last. An even number, six at most;
 * fewer than two, none.
 */
private fun fyi.nnx.needle.core.Needle.quickStarts(h: fyi.nnx.needle.core.HomeShelves, playlists: List<Playlist>): List<QuickStart> {
    val list = mutableListOf<QuickStart>()
    val loved = runCatching { searchSongIds("rating >= 4 order by title") }.getOrDefault(emptyList())
    if (loved.isNotEmpty()) list += QuickStart("favorites", "Favorites", ids = loved.toSet())
    list += QuickStart(StartStation, "Your station")
    fun album(a: Album) = QuickStart(
        "album/${a.key}",
        a.title.ifBlank { "Unknown album" },
        album = a,
        ids = runCatching { albumSongIds(a.key).toSet() }.getOrDefault(emptySet()),
    )
    h.mostPlayed.take(2).forEach { list += album(it) }
    playlists.asSequence().take(8)
        .map { p -> p to runCatching { playlistSongIds(p.id).toSet() }.getOrDefault(emptySet()) }
        .filter { it.second.isNotEmpty() }
        .take(2)
        .forEach { (p, ids) -> list += QuickStart("playlist/${p.id}", p.name.ifBlank { "Playlist" }, playlist = p, ids = ids) }
    h.recent.forEach { a -> if (list.size < 6 && list.none { it.key == "album/${a.key}" }) list += album(a) }
    val shown = list.take(6).let { it.take(it.size / 2 * 2) }
    return if (shown.size < 2) emptyList() else shown
}

private fun playQuick(q: QuickStart) {
    if (q.key == StartStation) return startYourStationNow()
    if (q.playlist != null) return playPlaylist(q.playlist.id, q.playlist.name) { startedFrom.value = q.key }
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        val ids = runCatching { if (q.album != null) core.albumSongIds(q.album.key) else core.searchSongIds("rating >= 4 order by title").shuffled() }
            .getOrElse { showMessage(it.message ?: "Could not play these songs"); return@launch }
        if (ids.isEmpty()) return@launch showMessage("Nothing to play yet")
        playSongs(ids)
        startedFrom.value = q.key
    }
}

/** Start fast: up to six tiles, two across; the one that holds what plays is marked. Quiet tiles hold its place while it is read. */
@Composable
private fun StartFast(starts: List<QuickStart>?) {
    val current = playingSongId()
    val from by startedFrom.collectAsState()
    val lit = remember(starts, current, from) {
        val list = starts.orEmpty()
        val chosen = list.firstOrNull { it.key == from }
        when {
            current == null -> null
            chosen != null && (chosen.key == StartStation || current in chosen.ids) -> chosen.key
            else -> list.firstOrNull { it.album != null && current in it.ids }?.key
        }
    }
    val count = starts?.size ?: 6
    if (count == 0) return
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val columns = when {
            count == 6 && maxWidth >= 980.dp -> 6
            count == 4 && maxWidth >= 700.dp -> 4
            count == 6 && maxWidth >= 540.dp -> 3
            else -> 2
        }
        Column(Modifier.padding(start = Margin, end = Margin, top = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            (0 until count).chunked(columns).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    row.forEach { i ->
                        if (starts == null) Box(Modifier.weight(1f).height(56.dp).clip(RoundedCornerShape(16.dp)).background(MaterialTheme.colorScheme.surfaceContainer))
                        else key(starts[i].key) { QuickTile(starts[i], starts[i].key == lit, Modifier.weight(1f)) }
                    }
                    repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun QuickTile(q: QuickStart, lit: Boolean, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val playing = NowPlaying.rememberPlaying()
    val haptic = LocalHapticFeedback.current
    var menu by remember { mutableStateOf(false) }
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    q.album?.let { a -> if (menu) AlbumMenu(a) { menu = false } }
    Row(
        modifier
            .height(56.dp)
            .pressSquash(interaction)
            .clip(RoundedCornerShape(16.dp))
            .background(if (lit) scheme.secondaryContainer else scheme.surfaceContainer)
            .semantics {
                contentDescription = "Play ${q.name}"
                if (lit) stateDescription = if (playing) "Playing" else "Paused"
            }
            .combinedClickable(
                interactionSource = interaction,
                indication = androidx.compose.material3.ripple(),
                onLongClickLabel = if (q.album != null) "More" else null,
                onLongClick = if (q.album != null) ({ haptic.performHapticFeedback(HapticFeedbackType.LongPress); menu = true }) else null,
                onClick = { playQuick(q) },
            ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box {
            val cover = Modifier.size(56.dp)
            when {
                q.album != null -> Cover(q.album.artwork, q.album.title + q.album.artist, cover, RoundedCornerShape(16.dp))
                q.playlist != null -> PlaylistCover(q.playlist, cover, RoundedCornerShape(16.dp))
                else -> {
                    val station = q.key == StartStation
                    Box(cover.clip(RoundedCornerShape(16.dp)).background(if (station) scheme.tertiaryContainer else scheme.primaryContainer), contentAlignment = Alignment.Center) {
                        Icon(if (station) Icons.Rounded.Radio else Icons.Rounded.Favorite, null, tint = if (station) scheme.onTertiaryContainer else scheme.onPrimaryContainer)
                    }
                }
            }
            if (lit) PlayingBadge(Modifier.align(Alignment.BottomEnd).padding(2.dp).size(22.dp))
        }
        Text(
            q.name,
            style = MaterialTheme.typography.labelLarge,
            color = if (lit) scheme.primary else scheme.onSurface,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(horizontal = 10.dp),
        )
    }
}

/**
 * Made from your music: your playlists (smart ones too) as wide tiles, the name on the picture
 * (drawing "Made from your music"). A tap opens the playlist.
 */
@Composable
private fun MadeShelf(list: List<Playlist>) {
    val nav = LocalNav.current
    MusicShelf { side ->
        items(list, key = { it.id }) { p ->
            val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
            Box(
                Modifier
                    .width(side)
                    .aspectRatio(1.5f)
                    .pressSquash(interaction, 0.03f)
                    .clip(M3Corners.Cover)
                    .combinedClickable(interactionSource = interaction, indication = androidx.compose.material3.ripple(), onClickLabel = "Open ${p.name}") {
                        nav.open(Route.Playlist(p.id, p.name))
                    },
            ) {
                PlaylistCover(p, Modifier.fillMaxSize(), androidx.compose.ui.graphics.RectangleShape)
                Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.35f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.6f))))
                Text(
                    p.name.ifBlank { "Playlist" },
                    style = MaterialTheme.typography.titleSmall,
                    color = Color.White,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.align(Alignment.BottomStart).padding(10.dp),
                )
            }
        }
    }
}

@Composable
private fun ShelfPlaceholder() {
    MusicShelf(scroll = false) { side ->
        items(8) { TilePlaceholder(Modifier.width(side)) }
    }
}

/** One quiet row when only a source has music: add your own. */
@Composable
private fun AddOwnMusicRow(scanning: Boolean) {
    val pick = rememberPickMusicFolder()
    if (scanning) {
        Text("Reading your music…", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(Margin))
    } else {
        FilledTonalButton(onClick = pick, modifier = Modifier.padding(Margin).widthIn(max = 440.dp).fillMaxWidth().heightIn(min = 48.dp)) {
            Icon(Icons.Rounded.FolderOpen, null, Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
            Text("Choose a music folder")
        }
    }
}

/** Home with no music of its own and no source's: what to do first. */
@Composable
private fun HomeEmpty(scanning: Boolean, read: UInt) {
    val pick = rememberPickMusicFolder()
    Column(Modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 40.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        MusicAccessCard(Modifier.padding(bottom = 24.dp))
        Box(Modifier.size(72.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer), contentAlignment = Alignment.Center) {
            Icon(Icons.Rounded.AutoAwesome, null, Modifier.size(32.dp), tint = MaterialTheme.colorScheme.onPrimaryContainer)
        }
        Text(
            if (scanning) "Reading your music…" else "Your music, on your phone",
            style = MaterialTheme.typography.headlineSmall,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 20.dp),
        )
        Text(
            if (scanning) "Your songs show here once Needle has read them all. ${if (read > 0u) count(read.toInt(), "file") + " read so far." else ""}".trim()
            else "Choose the folder your music is in. Needle reads it and keeps it up to date.",
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 8.dp, bottom = 24.dp),
        )
        val nav = LocalNav.current
        val action = Modifier.widthIn(max = 360.dp).fillMaxWidth().heightIn(min = 56.dp)
        if (!scanning) {
            Button(onClick = pick, modifier = action) {
                Icon(Icons.Rounded.FolderOpen, null, Modifier.size(22.dp))
                Spacer(Modifier.width(10.dp))
                Text("Choose a music folder", textAlign = TextAlign.Center)
            }
            Spacer(Modifier.height(10.dp))
        }
        FilledTonalButton(onClick = { nav.open(Route.Plugins) }, modifier = action) {
            Icon(Icons.Rounded.Extension, null, Modifier.size(22.dp))
            Spacer(Modifier.width(10.dp))
            Text("Sources and plugins", textAlign = TextAlign.Center)
        }
    }
}

/**
 * "Choose a music folder": the phone's folder picker straight away (one tap less than Settings),
 * opened in the Music folder; then Needle reads the folder. A place it cannot read (a cloud drive) opens Settings › Library,
 * where the Music and Downloads rows are.
 */
@Composable
private fun rememberPickMusicFolder(): () -> Unit {
    val nav = LocalNav.current
    val picker = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val path = fyi.nnx.needle.ui.treePath(uri)
        if (path == null) {
            nav.open(Route.SettingsPage(fyi.nnx.needle.ui.SettingsSection.Library))
            return@rememberLauncherForActivityResult
        }
        val app = NeedleApp.instance
        app.scope.launch(app.saves) {
            runCatching { app.core.addFolder(path) }
                .onSuccess {
                    app.libraryChanged()
                    // A small folder is read between two looks of the app's scan watch: the lists
                    // load again once the reading has ended, whatever that watch saw.
                    kotlinx.coroutines.delay(500)
                    while (runCatching { app.core.scanStatus().running }.getOrDefault(false)) kotlinx.coroutines.delay(500)
                    app.libraryChanged()
                }
                .onFailure { fyi.nnx.needle.ui.showMessage(it.message ?: "Could not add that folder") }
        }
    }
    // It opens in the phone's Music folder, where music usually is.
    val music = remember { android.provider.DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Music") }
    return { runCatching { picker.launch(music) }.onFailure { nav.open(Route.SettingsPage(fyi.nnx.needle.ui.SettingsSection.Library)) } }
}
