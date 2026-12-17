package fyi.nnx.needle.m3e.extras

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.ui.Selection
import fyi.nnx.needle.ui.Sheet
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.addToQueue
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.filesChangeable
import fyi.nnx.needle.ui.fromServer
import fyi.nnx.needle.ui.keepOffline
import fyi.nnx.needle.ui.offMain
import fyi.nnx.needle.ui.playSongs

/**
 * Choosing songs (today's ui/Selection.kt, the same `Selection` state): while songs are chosen,
 * a floating bar over the morphing bar offers Play (its one strong colour), Play next, Add to a
 * playlist, and More (Add to queue, New playlist from these, Edit tags, Keep on this phone).
 * Back stops choosing first (the root's Back).
 */
@Composable
fun SelectionBar(modifier: Modifier = Modifier) {
    val chosen by Selection.songs.collectAsState()
    var shown by remember { mutableStateOf(chosen) }
    if (chosen.isNotEmpty()) shown = chosen
    val reduce = LocalReduceMotion.current
    AnimatedVisibility(
        chosen.isNotEmpty(),
        modifier,
        enter = if (reduce) fadeIn() else fadeIn() + slideInVertically { it },
        exit = if (reduce) fadeOut() else fadeOut() + slideOutVertically { it },
    ) {
        val ids = shown.map { it.id }
        var more by remember { mutableStateOf(false) }
        fun once(work: () -> Unit) {
            if (Selection.active) {
                Selection.clear()
                work()
            }
        }
        Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), contentAlignment = Alignment.Center) {
            Surface(
                Modifier.widthIn(max = 640.dp).fillMaxWidth().height(64.dp),
                shape = RoundedCornerShape(32.dp),
                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                shadowElevation = 6.dp,
            ) {
                Row(Modifier.padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = Selection::clear) { Icon(Icons.Rounded.Close, "Stop choosing") }
                    Text(
                        count(shown.size, "song"),
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f).padding(end = 8.dp),
                    )
                    FilledIconButton(
                        onClick = { once { playSongs(ids) } },
                        shape = CircleShape,
                        colors = IconButtonDefaults.filledIconButtonColors(
                            containerColor = MaterialTheme.colorScheme.primary,
                            contentColor = MaterialTheme.colorScheme.onPrimary,
                        ),
                    ) { Icon(Icons.Rounded.PlayArrow, "Play") }
                    IconButton(onClick = { once { addToQueue(next = true) { ids } } }) { Icon(Icons.Rounded.QueuePlayNext, "Play next") }
                    IconButton(onClick = { once { Ui.sheet.value = Sheet.AddToPlaylist(ids) } }) {
                        Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist")
                    }
                    Box {
                        IconButton(onClick = { more = true }) { Icon(Icons.Rounded.MoreVert, "More") }
                        DropdownMenu(more, { more = false }) {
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
                            // Only songs the core says may be kept (not a stream-only source's).
                            val keepable by produceState(emptySet<String>(), shown) {
                                val server = shown.filter { it.fromServer() }.map { it.id }
                                value = offMain { NeedleApp.instance.core.songAbilities(server) }.getOrNull()
                                    ?.let { a -> server.filterIndexed { i, _ -> a.getOrNull(i)?.keep == true }.toSet() } ?: emptySet()
                            }
                            val keep = shown.filter { it.id in keepable }
                            if (keep.isNotEmpty()) DropdownMenuItem(
                                text = { Text("Keep on this phone") },
                                leadingIcon = { Icon(Icons.Rounded.DownloadForOffline, null) },
                                onClick = { more = false; once { keepOffline(keep.map { it.id }, true) } },
                            )
                        }
                    }
                }
            }
        }
    }
}
