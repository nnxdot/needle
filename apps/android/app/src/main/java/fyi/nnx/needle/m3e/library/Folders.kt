package fyi.nnx.needle.m3e.library

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.extras.FolderMenu
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.rememberLoaded

/**
 * Route.Folder: the music folders (path null), or one folder: its folders, then "Every song in
 * here" with Play and Shuffle. A folder's ⋯ (and a long press on a row) puts the whole folder
 * into a playlist.
 */
@Composable
fun FoldersScreen(route: Route.Folder) {
    val nav = LocalNav.current
    val path = route.path
    val rootsLoad = rememberLoaded { folders() }
    val roots by rootsLoad
    val subLoad = rememberLoaded(path) { if (path == null) emptyList() else subfolders(path) }
    val subfolders by subLoad
    val songsLoad = rememberLoaded(path) { if (path == null) emptyList() else folderSongs(path) }
    val songs by songsLoad
    val playing = rememberPlayingId()
    val title = path?.substringAfterLast('/')?.ifBlank { path } ?: "Folders"
    var menu by remember { mutableStateOf(false) }
    if (menu && path != null) FolderMenu(path, title) { menu = false }
    M3Page(title, subtitle = path, actions = { if (path != null) IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, "More for this folder") } }) { padding ->
        LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
            if (path == null) {
                val list = roots.orEmpty()
                if (rootsLoad.loading) items(4) { RowPlaceholder() }
                items(list.size) { i ->
                    val root = list[i]
                    FolderRow(root, root.substringAfterLast('/').ifBlank { root }, root, null) { nav.open(Route.Folder(root)) }
                }
                if (roots?.isEmpty() == true) item { QuietLine("No music folders yet. Add one in Settings, under Library.") }
            } else {
                val list = subfolders.orEmpty()
                if (subLoad.loading) items(4) { RowPlaceholder() }
                items(list.size, key = { list[it].path }) { i ->
                    val f = list[i]
                    FolderRow(f.path, f.name, count(f.songs.toInt(), "song"), f.artwork) { nav.open(Route.Folder(f.path)) }
                }
                val here = songs.orEmpty()
                if (here.isNotEmpty()) {
                    item { SectionTitle("Every song in here", detail = count(here.size, "song")) }
                    item { PlayShuffle({ playSongs(here.map { it.id }) }, { playSongs(here.map { it.id }.shuffled()) }) }
                    items(here.size, key = { here[it].id }) { i ->
                        val s = here[i]
                        SongRow(s, playing = s.id == playing) { playSongs(here.map { it.id }, i) }
                    }
                }
                if (subfolders?.isEmpty() == true && songs?.isEmpty() == true) item { QuietLine("No songs in this folder.") }
            }
        }
    }
}
