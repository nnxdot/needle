package fyi.nnx.needle.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/**
 * A whole folder (and the folders in it) into a playlist, by the core's rules
 * (`add_folder_to_playlist`, `new_playlist_from_folder`): off the main thread, and while it
 * works the folder's row has a small progress sign.
 */
object FolderWork {
    /** The folders being put into a playlist now. */
    val busy = MutableStateFlow<Set<String>>(emptySet())

    /** Every library song of `path` at the end of the playlist, then one plain line. */
    fun addTo(path: String, playlistId: String, playlistName: String) {
        busy.update { it + path }
        libraryWrite(
            { core.addFolderToPlaylist(playlistId, path) },
            { busy.update { b -> b - path }; showMessage(it.message ?: "Could not add the folder") },
        ) { r ->
            busy.update { it - path }
            tellSaved(playlistId, r.saved, folderAddedLine(r.added.toInt(), r.already.toInt(), r.missing.toInt(), playlistName))
        }
    }

    /** A new playlist of the folder's songs; `follow` makes it one that takes new files by itself. */
    fun make(path: String, name: String, follow: Boolean, failed: () -> Unit, done: () -> Unit) {
        busy.update { it + path }
        libraryWrite(
            { core.newPlaylistFromFolder(path, name, follow) },
            { busy.update { b -> b - path }; failed(); showMessage(it.message ?: "Could not make the playlist") },
        ) {
            busy.update { it - path }
            showMessage("Made $name")
            done()
        }
    }
}

/** "Added 240 songs to Mix, 12 were already in it, 3 files are missing." (the counts only when not 0). */
fun folderAddedLine(added: Int, already: Int, missing: Int, playlist: String): String = buildString {
    append(if (added == 0) "Added no songs" else "Added ${count(added, "song")}")
    append(" to ").append(playlist)
    if (already > 0) append(if (already == 1) ", 1 was already in it" else ", ${number(already.toLong())} were already in it")
    if (missing > 0) append(if (missing == 1) ", 1 file is missing" else ", ${number(missing.toLong())} files are missing")
    append('.')
}

/** A folder's own name, from its path ("/storage/emulated/0/Music/Jazz/" is "Jazz"). */
fun folderName(path: String): String = path.trimEnd('/', '\\').substringAfterLast('/').substringAfterLast('\\').ifBlank { path }

/** What a folder offers (a row's long press, the folder page's ⋯). */
@Composable
fun FolderMenu(path: String, expanded: Boolean, dismiss: () -> Unit) {
    GlassMenu(expanded, dismiss) {
        DropdownMenuItem(
            text = { Text("Add to playlist…") },
            leadingIcon = { Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, contentDescription = null) },
            onClick = { dismiss(); Ui.sheet.value = Sheet.AddToPlaylist(emptyList(), folder = path) },
        )
        DropdownMenuItem(
            text = { Text("New playlist from this folder") },
            leadingIcon = { Icon(Icons.Rounded.CreateNewFolder, contentDescription = null) },
            onClick = { dismiss(); Ui.sheet.value = Sheet.NewPlaylist(emptyList(), folder = path) },
        )
    }
}

/** Whether `path` is being put into a playlist now. */
@Composable
fun folderBusy(path: String): Boolean = FolderWork.busy.collectAsState().value.contains(path)

/** The small progress sign of a folder at work, in a button's place. */
@Composable
fun FolderBusySign(modifier: Modifier = Modifier) {
    Box(modifier.size(48.dp), contentAlignment = Alignment.Center) {
        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.primary)
    }
}

/** The folder page's ⋯ (its progress sign while it works). */
@Composable
fun FolderMenuButton(path: String) {
    if (folderBusy(path)) return FolderBusySign()
    var menu by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { menu = true }) {
            Icon(Icons.Rounded.MoreVert, contentDescription = "More for this folder", tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        FolderMenu(path, menu) { menu = false }
    }
}
