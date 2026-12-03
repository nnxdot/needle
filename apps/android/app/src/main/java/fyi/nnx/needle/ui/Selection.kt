package fyi.nnx.needle.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.QueuePlayNext
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Song
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch

/**
 * Many songs chosen at once, as on desktop: "Select" in a song's menu starts it, then a tap
 * on a row adds or takes it away, and a bar offers what to do with them all.
 */
object Selection {
    val songs = MutableStateFlow<List<Song>>(emptyList())

    val active get() = songs.value.isNotEmpty()

    fun start(song: Song) {
        songs.value = listOf(song)
    }

    fun toggle(song: Song) {
        val now = songs.value
        songs.value = if (now.any { it.id == song.id }) now.filterNot { it.id == song.id } else now + song
    }

    fun clear() {
        songs.value = emptyList()
    }
}

/** Songs from a music server have ids that start with this. */
fun Song.fromServer() = id.startsWith("src-")

/**
 * The bar over the tabs while songs are chosen: a glass bar in the dock's shape (DESIGN.md ›
 * Shapes), with Play as its one filled button.
 */
@Composable
fun SelectionBar() {
    val chosen by Selection.songs.collectAsState()
    // What was chosen, kept while the bar slides away, so it does not read "0 songs" as it goes.
    var shown by remember { mutableStateOf(chosen) }
    if (chosen.isNotEmpty()) shown = chosen
    val reduce = reduceMotion()
    AnimatedVisibility(
        chosen.isNotEmpty(),
        // Reduce motion: a fade alone.
        enter = if (reduce) fadeIn() else fadeIn() + slideInVertically { it },
        exit = if (reduce) fadeOut() else fadeOut() + slideOutVertically { it },
    ) {
        val ids = shown.map { it.id }
        var more by remember { mutableStateOf(false) }
        // Once only: the bar still takes taps while it slides away after one.
        fun once(work: () -> Unit) {
            if (Selection.active) {
                Selection.clear()
                work()
            }
        }
        androidx.compose.foundation.layout.Box(Modifier.fillMaxWidth().padding(vertical = 8.dp), contentAlignment = Alignment.Center) {
            Row(
                Modifier.widthIn(max = 640.dp).fillMaxWidth().glass(DockShape, shadow = 12.dp).height(60.dp).padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = Selection::clear) { Icon(Icons.Rounded.Close, contentDescription = "Stop choosing") }
                // Gives way to the buttons where large text leaves no room.
                Text(count(shown.size, "song"), style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(end = 8.dp))
                // Play: the bar's one filled button, round, as the mini player's.
                androidx.compose.material3.FilledIconButton(
                    onClick = { once { playSongs(ids) } },
                    shape = androidx.compose.foundation.shape.CircleShape,
                    colors = androidx.compose.material3.IconButtonDefaults.filledIconButtonColors(
                        containerColor = MaterialTheme.colorScheme.primary,
                        contentColor = MaterialTheme.colorScheme.onPrimary,
                    ),
                ) { Icon(Icons.Rounded.PlayArrow, contentDescription = "Play") }
                IconButton(onClick = { once { addToQueue(next = true) { ids } } }) {
                    Icon(Icons.Rounded.QueuePlayNext, contentDescription = "Play next")
                }
                IconButton(onClick = { once { Ui.sheet.value = Sheet.AddToPlaylist(ids) } }) {
                    Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, contentDescription = "Add to a playlist")
                }
                IconButton(onClick = { more = true }) { Icon(Icons.Rounded.MoreVert, contentDescription = "More") }
                GlassMenu(more, { more = false }) {
                    DropdownMenuItem(
                        text = { Text("Add to queue") },
                        leadingIcon = { Icon(Icons.AutoMirrored.Rounded.QueueMusic, null) },
                        onClick = { more = false; once { addToQueue(next = false) { ids } } },
                    )
                    DropdownMenuItem(
                        text = { Text("New playlist from these") },
                        leadingIcon = { Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null) },
                        onClick = { more = false; once { Ui.sheet.value = Sheet.NewPlaylist(ids) } },
                    )
                    val own = shown.filterNot { it.fromServer() }
                    if (own.isNotEmpty() && filesChangeable) DropdownMenuItem(
                        text = { Text("Edit tags") },
                        leadingIcon = { Icon(Icons.Rounded.Edit, null) },
                        onClick = { more = false; once { Ui.sheet.value = Sheet.EditTags(own.map { it.id }) } },
                    )
                    // Not a stream-only source's songs: the core says which may be kept.
                    val keepable by androidx.compose.runtime.produceState(emptySet<String>(), shown) {
                        val ids = shown.filter { it.fromServer() }.map { it.id }
                        value = offMain { core.songAbilities(ids) }.getOrNull()?.let { a -> ids.filterIndexed { i, _ -> a.getOrNull(i)?.keep == true }.toSet() } ?: emptySet()
                    }
                    val server = shown.filter { it.id in keepable }
                    if (server.isNotEmpty()) DropdownMenuItem(
                        text = { Text("Keep on this phone") },
                        leadingIcon = { Icon(Icons.Rounded.DownloadForOffline, null) },
                        onClick = {
                            more = false
                            once { keepOffline(server.map { it.id }, true) }
                        },
                    )
                }
            }
        }
    }
}

/** Downloads server songs to play without a connection (or lets them go), saying how it went. */
fun keepOffline(ids: List<String>, keep: Boolean) {
    showMessage(if (keep) "Keeping ${count(ids.size, "song")} on this phone…" else "Letting them go…")
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { core.keepOffline(ids, keep) }
            .onSuccess { showMessage(if (keep) "${count(it.toInt(), "song")} kept for listening offline" else "They play from the server again") }
            .onFailure { showMessage(it.message ?: "Could not keep them") }
    }
}

/** Saves server songs as files in the first music folder, where they join the library. */
fun saveToMusic(ids: List<String>) {
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        val folder = runCatching { core.folders().firstOrNull() }.getOrNull()
            ?: android.os.Environment.getExternalStoragePublicDirectory(android.os.Environment.DIRECTORY_MUSIC).path
        showMessage("Saving to your music…")
        runCatching { core.saveToMusic(ids, folder) }
            .onSuccess { showMessage("Saved ${count(it.toInt(), "song")} to ${folder.substringAfterLast('/')}") }
            .onFailure { showMessage(it.message ?: "Could not save them") }
    }
}
