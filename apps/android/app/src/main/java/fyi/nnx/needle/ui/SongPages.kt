package fyi.nnx.needle.ui

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.core.SongIndexEntry
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.withContext

internal class SongIndex(entries: List<SongIndexEntry>) {
    val ids = entries.map { it.id }
    val letters = entries.map { indexLetter(it.label) }
}

@Composable
internal fun rememberSongIndex(byArtist: Boolean) =
    rememberLoaded(byArtist, cache = false, changes = NeedleApp.instance.songOrderVersion) {
        SongIndex(songIndex(byArtist))
    }

private const val PageSize = 64

/** Include a page either side of the visible rows for smooth scrolling. */
internal fun songWindow(first: Int, last: Int, size: Int): IntRange {
    // LazyListState may still report positions from a longer list during a refresh.
    val visible = first.coerceIn(0, size)
    val start = ((visible / PageSize - 1) * PageSize).coerceAtLeast(0)
    val end = ((last.coerceIn(visible, size) / PageSize + 2) * PageSize).coerceAtMost(size)
    return start until end
}

/** Reuse rows still in the window. A single rating edit needs only its own row. */
internal fun songRefreshIds(
    wanted: List<String>,
    loaded: Set<String>,
    before: Long,
    change: NeedleApp.RatingChange,
): List<String> {
    val edits = change.revision - before
    if (edits > 1 || (edits == 1L && change.id == null)) return wanted
    return wanted.filter { it !in loaded || (edits == 1L && it == change.id) }
}

@Composable
internal fun rememberSongRows(index: SongIndex?, state: LazyListState, headers: Int): Map<String, Song> {
    var rows by remember(index) { mutableStateOf<Map<String, Song>>(emptyMap()) }
    LaunchedEffect(index, state, headers) {
        if (index == null) return@LaunchedEffect
        val changes = NeedleApp.instance.ratingChange
        var revision = changes.value.revision
        var previous = emptyList<String>()
        snapshotFlow {
            val visible = state.layoutInfo.visibleItemsInfo
            songWindow((visible.firstOrNull()?.index ?: 0) - headers, (visible.lastOrNull()?.index ?: 0) - headers, index.ids.size)
        }.combine(changes) { range, edit -> range to edit }.conflate().collect { (range, edit) ->
            val wanted = index.ids.subList(range.first, range.last + 1)
            val fetch = songRefreshIds(wanted, rows.keys, revision, edit)
            if (fetch.isNotEmpty() || wanted != previous) {
                val page = withContext(Dispatchers.IO) {
                    if (fetch.isEmpty()) emptyList() else runCatching { core.songsByIds(fetch) }
                        .getOrElse { showMessage(it.message ?: "Could not read songs"); return@withContext null }
                } ?: return@collect
                val next = HashMap<String, Song>()
                for (id in wanted) rows[id]?.let { next[id] = it }
                for (id in fetch) next.remove(id)
                for (song in page) next[song.id] = song
                rows = next
                previous = wanted
            }
            revision = edit.revision
        }
    }
    return rows
}
