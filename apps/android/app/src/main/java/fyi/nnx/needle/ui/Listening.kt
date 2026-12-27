package fyi.nnx.needle.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.ui.Alignment
import androidx.compose.ui.unit.sp
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.core.Ranked
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.core.Stats
import java.text.DateFormat
import java.util.Date

private fun play(songs: List<Song>, start: Int = 0) = playSongs(songs.map { it.id }, start)

/** "3 h 20 min", or "45 min". */
fun hoursMinutes(seconds: Double): String {
    if (seconds in 0.0..<60.0) return collectionLength(seconds, compact = true)
    val minutes = (seconds / 60).toLong()
    return if (minutes >= 60) "${minutes / 60} h ${minutes % 60} min" else "$minutes min"
}

// ---------- Songs lists with a title: favorites, recently added

@Composable
fun FavoritesScreen(open: (Route) -> Unit) {
    val songsLoad = rememberLoaded { favorites() }
    val songs by songsLoad
    TitledSongs("Favorites", songs, open, empty = "Songs you mark with the heart, or rate four or five stars, show here.", loading = songsLoad.loading)
}

@Composable
fun RecentlyAddedScreen(open: (Route) -> Unit) {
    val songsLoad = rememberLoaded { recentlyAdded() }
    val songs by songsLoad
    TitledSongs("Recently added", songs, open, empty = "Nothing added in the last 30 days.", loading = songsLoad.loading)
}

@Composable
fun TitledSongs(title: String, songs: List<Song>?, open: (Route) -> Unit, empty: String = "", loading: Boolean = false) {
    val playing = playingSongId()
    val list = songs.orEmpty()
    val wide = hasSideBar()
    val app by fyi.nnx.needle.NeedleApp.instance.app.collectAsState()
    val cover = if (app.coverColors) list.asSequence().take(32).firstNotNullOfOrNull { it.shownCover } else null
    val tint = if (cover != null) glassCover(cover) else null
    val backdrop = if (tint == null) Modifier else Modifier.collectionGlow(tint, 0.26f * tint.alpha, insetTop = !wide)
    androidx.compose.foundation.layout.Column(Modifier.fillMaxSize().then(backdrop)) {
        // Beside the side bar: the title and the buttons in one row, as on the Songs page.
        if (wide) ListHeader(title, list.takeIf { it.isNotEmpty() }?.let { songsAndLength(it) }, list)
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(bottom = 24.dp + LocalBottomInset.current)) {
            if (!wide) item { LargeTitle(title) }
            if (loading) items(8) { SongPlaceholder() }
            if (songs != null && list.isEmpty() && empty.isNotEmpty()) {
                item {
                    Text(empty, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = Edge, vertical = 8.dp))
                }
            }
            itemsIndexed(list, key = { i, s -> "$i-${s.id}" }) { i, song ->
                SongRow(song, playing == song.id, open, place = list.place(i)) { play(list, i) }
            }
        }
    }
}

// ---------- Folders

@Composable
fun FoldersScreen(path: String?, open: (Route) -> Unit) {
    // The music folders themselves, or the folders and songs inside one.
    val rootsLoad = rememberLoaded { folders() }
    val roots by rootsLoad
    val subfoldersLoad = rememberLoaded(path) { if (path == null) emptyList() else subfolders(path) }
    val subfolders by subfoldersLoad
    val songsLoad = rememberLoaded(path) { if (path == null) emptyList() else folderSongs(path) }
    val songs by songsLoad
    val playing = playingSongId()
    val title = path?.substringAfterLast('/')?.ifBlank { path } ?: "Folders"
    // Every song in this folder and the folders in it, so a whole folder can be played.
    val here = songs.orEmpty()
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp + LocalBottomInset.current)) {
        // A folder's own ⋯: the whole folder into a playlist.
        item { LargeTitle(title) { if (path != null) FolderMenuButton(path) } }
        if (path == null) {
            folderRoots(roots, open)
        } else {
            val list = subfolders.orEmpty()
            items(list.size, key = { list[it].path }) { i ->
                val folder = list[i]
                FolderRow(folder.path, folder.name, count(folder.songs.toInt(), "song"), folder.artwork, Place(i, list.size)) { open(Route.Folder(folder.path)) }
            }
            if (here.isNotEmpty()) {
                item { SectionHeader("Every song in here") }
                itemsIndexed(here, key = { _, s -> s.id }) { i, song ->
                    SongRow(song, playing == song.id, open, place = here.place(i)) { play(here, i) }
                }
            }
        }
        // Read, and nothing in it: say so rather than show a blank page.
        if (path != null && subfolders?.isEmpty() == true && songs?.isEmpty() == true) item {
            Text("No songs in this folder.", color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(Edge))
        }
    }
}

/**
 * The music folders themselves, as rows: the Folders page's first level, and the Library's
 * Folders. Read, and none: says so rather than show a blank page.
 */
fun androidx.compose.foundation.lazy.LazyListScope.folderRoots(roots: List<String>?, open: (Route) -> Unit) {
    val list = roots.orEmpty()
    items(list.size) { i ->
        val root = list[i]
        FolderRow(root, root.substringAfterLast('/').ifBlank { root }, root, null, Place(i, list.size)) { open(Route.Folder(root)) }
    }
    if (roots?.isEmpty() == true) item {
        Text(
            "No music folders yet. Add one in Settings, under Library.",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(Edge),
        )
    }
}

@Composable
private fun FolderRow(path: String, name: String, detail: String, artwork: String?, place: Place, onClick: () -> Unit) {
    // A long press: the whole folder into a playlist (FolderMenu); while that works, a small
    // progress sign at the row's end.
    var menu by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val busy = folderBusy(path)
    Box {
    FolderMenu(path, menu) { menu = false }
    Column(
        Modifier.fillMaxWidth().segment(place, groupColor(), lineStart = 76.dp)
            .combinedClickable(onClick = onClick, onLongClickLabel = "More for this folder", onLongClick = { haptics(true); menu = true }),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = LocalRows.current.height + 4.dp).padding(horizontal = 14.dp, vertical = LocalRows.current.pad / 1.5f),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            if (artwork != null) {
                Cover(artwork, Modifier.size(48.dp), SmallCoverShape)
            } else {
                Box(Modifier.size(48.dp).clip(SmallCoverShape).background(MaterialTheme.colorScheme.surfaceContainerHigh), contentAlignment = Alignment.Center) {
                    Icon(Icons.Rounded.Folder, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                }
            }
            Column(Modifier.weight(1f)) {
                Text(name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (busy) FolderBusySign()
        }
    }
    }
}

// ---------- History and its numbers

@Composable
fun HistoryScreen(open: (Route) -> Unit) {
    var view by rememberSaveable { mutableStateOf("Listens") }
    Column(Modifier.fillMaxSize()) {
        LargeTitle("History")
        YearCard("history")
        ChipFlow(Modifier.padding(horizontal = Edge)) {
            listOf("Listens", "Numbers").forEach { FilterChip(selected = view == it, onClick = { view = it }, label = { Text(it) }) }
        }
        if (view == "Listens") Listens(open) else Numbers(open)
    }
}

@Composable
private fun Listens(open: (Route) -> Unit) {
    val historyLoad = rememberLoaded { history(0u, 300u) }
    val history by historyLoad
    val format = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT)
    val list = history.orEmpty()
    val playing = playingSongId()
    // Under the chips, the rows fade out as they go up rather than stop at a hard line.
    val state = androidx.compose.foundation.lazy.rememberLazyListState()
    LazyColumn(Modifier.fillMaxSize().listTopFade(state), state = state, contentPadding = PaddingValues(bottom = 24.dp + LocalBottomInset.current)) {
        if (historyLoad.loading) items(8) { SongPlaceholder() }
        if (history != null && list.isEmpty()) {
            item { Text("What you play shows here.", color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(Edge)) }
        }
        // The same rows as every list of songs: a tap plays from there on, the menu, the song
        // playing marked. A song no longer in the library keeps a plain row, with nothing to play.
        val songs = list.mapNotNull { it.song }
        val spots = run { var n = 0; list.map { if (it.song != null) n++ else -1 } }
        itemsIndexed(list) { i, listen ->
            val song = listen.song
            val detail = format.format(Date(listen.startedAt * 1000)) + if (listen.counted) "" else " · skipped"
            val place = Place(i, list.size, list.getOrNull(i + 1)?.song?.id)
            if (song != null) {
                SongRow(song, playing == song.id, open, place = place, detail = detail) { play(songs, spots[i]) }
            } else {
                GoneListen(listen.title, "${listen.artist} · $detail", place)
            }
        }
    }
}

/** A listen whose song is no longer in the library: as a song row, with nothing to play. */
@Composable
private fun GoneListen(title: String, line: String, place: Place) {
    val rows = LocalRows.current
    Row(
        Modifier
            .fillMaxWidth()
            .segment(place, groupColor(), lineStart = 14.dp + rows.cover + rows.gap)
            .heightIn(min = rows.height)
            .padding(start = 14.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(rows.gap),
    ) {
        Cover(null, Modifier.size(rows.cover), SmallCoverShape)
        Column(Modifier.weight(1f).padding(vertical = if (rows.height < 56.dp) 4.dp else 8.dp)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun Numbers(open: (Route) -> Unit) {
    var span by rememberSaveable { mutableStateOf(30) }
    val statsLoad = rememberLoaded(span) { stats(if (span == 0) null else span.toUInt()) }
    val stats by statsLoad
    val state = androidx.compose.foundation.lazy.rememberLazyListState()
    LazyColumn(Modifier.fillMaxSize().listTopFade(state), state = state, contentPadding = PaddingValues(bottom = 24.dp + LocalBottomInset.current)) {
        item {
            // Onto a second line with large text on a narrow phone, rather than squeezed.
            ChipFlow(Modifier.padding(horizontal = Edge)) {
                listOf(7 to "Week", 30 to "Month", 365 to "Year", 0 to "All time").forEach { (days, label) ->
                    FilterChip(selected = span == days, onClick = { span = days }, label = { Text(label) })
                }
            }
        }
        stats?.let { s -> statsItems(s, open) }
    }
}

fun androidx.compose.foundation.lazy.LazyListScope.statsItems(s: Stats, open: (Route) -> Unit) {
    item {
        Row(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Figure(hoursMinutes(s.seconds), "listening", Modifier.weight(1f))
            Figure(s.plays.toString(), "plays", Modifier.weight(1f))
            Figure(s.artists.toString(), "artists", Modifier.weight(1f))
        }
    }
    item { SectionHeader("By hour") }
    item { HourBars(s.hours) }
    if (s.topSongs.isNotEmpty()) {
        item { SectionHeader("Top songs") }
        items(s.topSongs.take(10)) { RankedRow(it) }
    }
    if (s.topArtists.isNotEmpty()) {
        item { SectionHeader("Top artists") }
        items(s.topArtists.take(10)) { r -> RankedRow(r) { open(Route.Artist(r.artist)) } }
    }
    if (s.topAlbums.isNotEmpty()) {
        item { SectionHeader("Top albums") }
        item {
            LazyRow(contentPadding = PaddingValues(horizontal = Edge), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                items(s.topAlbums.take(10)) { r ->
                    Column(Modifier.width(140.dp).clickable { r.songId?.let { open(Route.AlbumOf(r.album, it)) } }) {
                        Cover(r.artwork, Modifier.size(140.dp))
                        Text(r.album, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
                        Text(count(r.plays.toInt(), "play"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
    }
}

@Composable
fun Figure(value: String, label: String, modifier: Modifier = Modifier) {
    // A number and its name, plain on the page (DESIGN.md: no tiles).
    Column(modifier.padding(vertical = 8.dp)) {
        // Smaller where three share a narrow row ("12 h 30 min"), rather than cut short.
        Text(
            value,
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
            softWrap = false,
            autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = 12.sp, maxFontSize = MaterialTheme.typography.titleLarge.fontSize),
        )
        Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun HourBars(hours: List<Double>) {
    val most = (hours.maxOrNull() ?: 0.0).coerceAtLeast(1.0)
    // TalkBack hears what the bars show, not the hour marks under them.
    val busiest = hours.indices.maxByOrNull { hours[it] }
    Column(Modifier.clearAndSetSemantics {
        contentDescription = if (busiest == null || hours[busiest] <= 0.0) "No plays by hour yet" else "Played most around $busiest:00"
    }) {
    Row(
        Modifier.fillMaxWidth().height(96.dp).padding(horizontal = Edge),
        horizontalArrangement = Arrangement.spacedBy(3.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        hours.forEach { h ->
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxHeight((h / most).toFloat().coerceIn(0.03f, 1f))
                    .clip(RoundedCornerShape(topStart = 3.dp, topEnd = 3.dp))
                    .background(MaterialTheme.colorScheme.primary.copy(alpha = if (h == most) 1f else 0.55f)),
            )
        }
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 4.dp)) {
        listOf("0", "6", "12", "18", "23").forEachIndexed { i, label ->
            Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (i < 4) Spacer(Modifier.weight(1f))
        }
    }
    }
}

@Composable
private fun RankedRow(r: Ranked, onClick: (() -> Unit)? = null) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(enabled = onClick != null || r.songId != null) {
                if (onClick != null) onClick() else r.songId?.let { playSongs(listOf(it)) }
            }
            .padding(horizontal = Edge, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Cover(r.artwork, Modifier.size(44.dp), SmallCoverShape)
        Column(Modifier.weight(1f)) {
            Text(r.title.ifBlank { r.artist }, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (r.title.isNotBlank()) Text(r.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(count(r.plays.toInt(), "play"), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
