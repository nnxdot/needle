package fyi.nnx.needle.m3e.pages

import fyi.nnx.needle.m3e.library.MusicShelf
import fyi.nnx.needle.ui.hoursMinutes
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.core.HistoryItem
import fyi.nnx.needle.core.Ranked
import fyi.nnx.needle.core.Stats
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.extras.YearCard
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.QuietLine
import fyi.nnx.needle.m3e.library.RowPlaceholder
import fyi.nnx.needle.m3e.library.SectionTitle
import fyi.nnx.needle.m3e.library.SongRow
import fyi.nnx.needle.m3e.library.rememberPlayingId
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.rememberLoaded
import java.text.DateFormat
import java.util.Calendar
import java.util.Date

/*
 * History (drawing pages-real "History"): the year card, Listens | Numbers, this week in three
 * numbers, then the listens by day; the playing song's row has its cover as the cookie (rule 2).
 */

/** Route.History. */
@Composable
fun HistoryScreen() {
    var view by rememberSaveable { mutableIntStateOf(0) }
    var span by rememberSaveable { mutableIntStateOf(30) }
    val historyLoad = rememberLoaded { history(0u, 300u) }
    val history by historyLoad
    val rows = androidx.compose.runtime.remember(history) { historyRows(history.orEmpty()) }
    val week by rememberLoaded { stats(7u) }
    val statsLoad = rememberLoaded(span) { stats(if (span == 0) null else span.toUInt()) }
    val stats by statsLoad
    val playing = rememberPlayingId()
    val nav = LocalNav.current
    M3Page("History") { padding ->
        LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
            item(key = "year") { YearCard("history", modifier = Modifier.padding(vertical = 4.dp)) }
            item(key = "views") {
                ConnectedGroup(listOf("Listens", "Numbers"), view, { view = it }, Modifier.padding(horizontal = Margin, vertical = 12.dp))
            }
            if (view == 0) {
                week?.let { w -> item(key = "week") { Figures(w, "This week") } }
                if (historyLoad.loading) items(8) { RowPlaceholder() }
                if (history != null && rows.isEmpty()) item(key = "none") { QuietLine("What you play shows here.") }
                listens(rows, playing)
            } else {
                item(key = "spans") {
                    val spans = listOf(7 to "Week", 30 to "Month", 365 to "Year", 0 to "All time")
                    ConnectedGroup(spans.map { it.second }, spans.indexOfFirst { it.first == span }.coerceAtLeast(0), { span = spans[it].first }, Modifier.padding(horizontal = Margin), fill = true, check = false)
                }
                if (statsLoad.loading && stats == null) items(4) { RowPlaceholder() }
                stats?.let { s -> statsItems(s) { nav.open(it) } }
            }
        }
    }
}

/** Group only adjacent repeats within the displayed minute. Leave the listening log and stats intact. */
internal data class ListenRow(val item: HistoryItem, val attempts: Int, val skips: Int) {
    val summary: String get() = when {
        attempts == 1 -> if (skips == 0) "" else " · skipped"
        attempts == skips -> " · skipped ×$skips"
        skips == 0 -> " · played ×$attempts"
        else -> " · ${attempts - skips} played · $skips skipped"
    }
}

internal fun historyRows(history: List<HistoryItem>): List<ListenRow> {
    val rows = mutableListOf<ListenRow>()
    fun HistoryItem.sameTrack(other: HistoryItem): Boolean =
        if (song != null || other.song != null) song?.id == other.song?.id
        else title == other.title && artist == other.artist && album == other.album
    history.distinct().forEach { item ->
        val last = rows.lastOrNull()
        val skipped = if (item.counted) 0 else 1
        if (last != null && last.item.startedAt / 60 == item.startedAt / 60 && last.item.sameTrack(item)) {
            rows[rows.lastIndex] = last.copy(attempts = last.attempts + 1, skips = last.skips + skipped)
        } else rows.add(ListenRow(item, 1, skipped))
    }
    return rows
}

/** A tap plays the visible rows from that point, skipping missing tracks. */
private fun LazyListScope.listens(list: List<ListenRow>, playing: String?) {
    val songs = list.mapNotNull { it.item.song?.id }
    val spots = run { var n = 0; list.map { if (it.item.song != null) n++ else -1 } }
    val current = list.indexOfFirst { playing != null && it.item.song?.id == playing }
    val time = DateFormat.getTimeInstance(DateFormat.SHORT)
    var lastDay = ""
    list.forEachIndexed { i, row ->
        val listen = row.item
        val day = dayName(listen.startedAt * 1000)
        if (day != lastDay) {
            lastDay = day
            item(key = "day-$i") { SectionTitle(day) }
        }
        item(key = "listen-$i") {
            val song = listen.song
            val detail = time.format(Date(listen.startedAt * 1000)) + row.summary
            if (song != null) {
                // The first listen of the playing song is the one playing now.
                val on = i == current
                SongRow(song, playing = on, cookie = true, subtitle = listOf(song.artist, detail).filter { it.isNotBlank() }.joinToString(" · ")) { playSongs(songs, spots[i]) }
            } else {
                GoneListen(listen.title, "${listen.artist} · $detail")
            }
        }
    }
}

/** "Today", "Yesterday", or the day's name and date. */
private fun dayName(ms: Long): String {
    val then = Calendar.getInstance().apply { timeInMillis = ms }
    val now = Calendar.getInstance()
    fun same(a: Calendar, b: Calendar) = a.get(Calendar.YEAR) == b.get(Calendar.YEAR) && a.get(Calendar.DAY_OF_YEAR) == b.get(Calendar.DAY_OF_YEAR)
    if (same(then, now)) return "Today"
    now.add(Calendar.DAY_OF_YEAR, -1)
    if (same(then, now)) return "Yesterday"
    val pattern = if (then.get(Calendar.YEAR) == Calendar.getInstance().get(Calendar.YEAR)) "EEEE d MMMM" else "d MMMM yyyy"
    return java.text.SimpleDateFormat(android.text.format.DateFormat.getBestDateTimePattern(java.util.Locale.getDefault(), pattern), java.util.Locale.getDefault()).format(Date(ms))
}

/** A listen whose song is no longer in the library: a quiet row, with nothing to play. */
@Composable
private fun GoneListen(title: String, line: String) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = Margin, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Cover(null, title, Modifier.size(48.dp), M3Corners.Thumb)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** "3 h 20 min", or "45 min". */

/** Three numbers side by side in tonal boxes: time listened, songs, artists. */
@Composable
private fun Figures(s: Stats, label: String? = null) {
    Column(Modifier.padding(horizontal = Margin, vertical = 4.dp)) {
        if (label != null) Text(label, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 4.dp, bottom = 8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val hours = (s.seconds / 3600).toLong()
            Figure(if (hours >= 1) "$hours h" else hoursMinutes(s.seconds), "listening", Modifier.weight(1f))
            Figure("${s.songs}", "songs", Modifier.weight(1f))
            Figure("${s.artists}", "artists", Modifier.weight(1f))
        }
    }
}

@Composable
private fun Figure(value: String, label: String, modifier: Modifier) {
    Column(
        modifier.clip(M3Corners.Cover).background(MaterialTheme.colorScheme.surfaceContainerHigh).padding(horizontal = 14.dp, vertical = 12.dp),
    ) {
        Text(value, style = MaterialTheme.typography.headlineSmall.tabular, maxLines = 1, autoSize = TextAutoSize.StepBased(minFontSize = 12.sp, maxFontSize = 24.sp), color = MaterialTheme.colorScheme.primary)
        Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Your listening in a span: the three numbers, by hour, top songs, artists and albums. */
fun LazyListScope.statsItems(s: Stats, open: (Route) -> Unit) {
    item(key = "figures") { Box(Modifier.padding(top = 12.dp)) { Figures(s) } }
    item(key = "plays") { QuietLine("${count(s.plays.toInt(), "play")} · ${hoursMinutes(s.seconds)} of music") }
    item(key = "hours-title") { SectionTitle("By hour") }
    item(key = "hours") { HourBars(s.hours) }
    if (s.topSongs.isNotEmpty()) {
        item(key = "songs-title") { SectionTitle("Top songs") }
        items(s.topSongs.take(10)) { RankedRow(it) }
    }
    if (s.topArtists.isNotEmpty()) {
        item(key = "artists-title") { SectionTitle("Top artists") }
        items(s.topArtists.take(10), key = { "a-" + it.artist }) { r -> RankedRow(r, round = true) { open(Route.Artist(r.artist)) } }
    }
    if (s.topAlbums.isNotEmpty()) {
        item(key = "albums-title") { SectionTitle("Top albums") }
        item(key = "albums") {
            MusicShelf { side ->
                items(s.topAlbums.take(10)) { r ->
                    Column(Modifier.width(side).clip(M3Corners.Cover).clickable(enabled = r.songId != null) { r.songId?.let { open(Route.AlbumOf(r.album, it)) } }) {
                        Cover(r.artwork, r.album + r.artist, Modifier.size(side))
                        Text(r.album, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
                        Text(count(r.plays.toInt(), "play"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
    }
}

/** Plays by hour of the day: 24 rounded bars, the busiest in full colour. */
@Composable
private fun HourBars(hours: List<Double>) {
    val most = (hours.maxOrNull() ?: 0.0).coerceAtLeast(1.0)
    // TalkBack hears what the bars show, not the hour marks under them.
    val busiest = hours.indices.maxByOrNull { hours[it] }
    Column(Modifier.padding(horizontal = Margin).clearAndSetSemantics {
        contentDescription = if (busiest == null || hours[busiest] <= 0.0) "No plays by hour yet" else "Played most around $busiest:00"
    }) {
        Row(Modifier.fillMaxWidth().height(96.dp), horizontalArrangement = Arrangement.spacedBy(3.dp), verticalAlignment = Alignment.Bottom) {
            hours.forEach { h ->
                Box(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight((h / most).toFloat().coerceIn(0.04f, 1f))
                        .clip(RoundedCornerShape(4.dp))
                        .background(MaterialTheme.colorScheme.primary.copy(alpha = if (h == most) 1f else 0.45f)),
                )
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = 4.dp)) {
            listOf("0", "6", "12", "18", "23").forEachIndexed { i, label ->
                Text(label, style = MaterialTheme.typography.labelSmall.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (i < 4) Spacer(Modifier.weight(1f))
            }
        }
    }
}

/** A ranked song or artist: the cover (a circle for an artist), the names, the plays. */
@Composable
private fun RankedRow(r: Ranked, round: Boolean = false, onClick: (() -> Unit)? = null) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(enabled = onClick != null || r.songId != null) {
                if (onClick != null) onClick() else r.songId?.let { playSongs(listOf(it)) }
            }
            .heightIn(min = 64.dp)
            .padding(horizontal = Margin, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Cover(r.artwork, r.title + r.artist, Modifier.size(48.dp), if (round) androidx.compose.foundation.shape.CircleShape else M3Corners.Thumb)
        Column(Modifier.weight(1f)) {
            Text(r.title.ifBlank { r.artist }, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (r.title.isNotBlank()) Text(r.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(count(r.plays.toInt(), "play"), style = MaterialTheme.typography.labelMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
