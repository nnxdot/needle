package fyi.nnx.needle.m3e.library

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.graphics.Color
import fyi.nnx.needle.m3e.LocalArtwork
import fyi.nnx.needle.m3e.rememberCoverScheme
import fyi.nnx.needle.ui.collectionGlow
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.songsAndLength

/** Route.Favorites: the songs you love (the heart, or four and five stars). */
@Composable
fun FavoritesScreen() {
    val load = rememberLoaded { favorites() }
    val songs by load
    SongsPage("Favorites", songs, load.loading, "Songs you mark with the heart, or rate four or five stars, show here.")
}

/** Route.RecentlyAdded: what came in over the last 30 days. */
@Composable
fun RecentlyAddedScreen() {
    val load = rememberLoaded { recentlyAdded() }
    val songs by load
    SongsPage("Recently added", songs, load.loading, "Nothing added in the last 30 days.")
}

/**
 * A page that is a list of songs (Favorites, Recently added, a genre, a rule's songs): the title
 * at 30 with the count and length under it, Play and Shuffle, then the songs.
 */
@Composable
fun SongsPage(title: String, songs: List<Song>?, loading: Boolean, empty: String, subtitle: String? = null) {
    val list = songs.orEmpty()
    val playing = rememberPlayingId()
    val policy = LocalArtwork.current
    val art = if (policy.covers && !policy.custom) list.asSequence().take(32).firstNotNullOfOrNull { it.artwork } else null
    val tint = rememberCoverScheme(art)?.primary
    val base = MaterialTheme.colorScheme.background
    M3Page(
        title,
        modifier = if (tint != null) Modifier.background(base).collectionGlow(tint) else Modifier,
        containerColor = if (tint != null) Color.Transparent else base,
        subtitle = subtitle ?: songs?.takeIf { it.isNotEmpty() }?.let { songsAndLength(it) },
    ) { padding ->
        LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
            if (list.isNotEmpty()) item(key = "play") { PlayShuffle({ playSongs(list.map { it.id }) }, { playSongs(list.map { it.id }.shuffled()) }) }
            if (loading) items(8) { RowPlaceholder() }
            if (songs != null && list.isEmpty()) item { QuietLine(empty) }
            items(list.size, key = { "$it-${list[it].id}" }) { i ->
                val s = list[i]
                SongRow(s, playing = s.id == playing) { playSongs(list.map { it.id }, i) }
            }
        }
    }
}
