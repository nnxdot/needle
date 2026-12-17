package fyi.nnx.needle.m3e.pages

import fyi.nnx.needle.ui.entrance
import fyi.nnx.needle.ui.WantCovers
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.CataloguePlaylistRow
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.extras.PlaylistMenu
import fyi.nnx.needle.m3e.extras.SourcePlaylistMenu
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.PlaylistCover
import fyi.nnx.needle.m3e.library.RowPlaceholder
import fyi.nnx.needle.m3e.library.SongRow
import fyi.nnx.needle.m3e.library.rememberPlayingId
import fyi.nnx.needle.ui.DragHandle
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Selection
import fyi.nnx.needle.ui.Sheet
import fyi.nnx.needle.ui.SourceLoad
import fyi.nnx.needle.ui.SourceSongs
import fyi.nnx.needle.ui.SourceVideoRows
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.accountKey
import fyi.nnx.needle.ui.asRow
import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.isPlayingAs
import fyi.nnx.needle.ui.items
import fyi.nnx.needle.ui.libraryWrite
import fyi.nnx.needle.ui.number
import fyi.nnx.needle.ui.offMain
import fyi.nnx.needle.ui.pastPlaceholderTime
import fyi.nnx.needle.ui.pickedFile
import fyi.nnx.needle.ui.plainSourceError
import fyi.nnx.needle.ui.playPlaylist
import fyi.nnx.needle.ui.playSourceRows
import fyi.nnx.needle.ui.playlistItemsLine
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.rememberReorder
import fyi.nnx.needle.ui.rememberSourcePage
import fyi.nnx.needle.ui.reorderRow
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.shownText
import fyi.nnx.needle.ui.songKeys
import fyi.nnx.needle.ui.tellSaved
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * A playlist page, in its cover's colours (drawing pages-real "Playlist"): the four-cover picture
 * (or its own), "PLAYLIST" or "SMART PLAYLIST", the name, its description, "24 songs · 1 h 32
 * min", small chips for its rule and where it lives, Play / Shuffle / Edit, then its songs.
 */

/** A playlist's songs, or null once it is gone (a sync removed it): not a failure to tell. */
private fun fyi.nnx.needle.core.Needle.playlistOrGone(id: String): fyi.nnx.needle.core.PlaylistDetail? = try {
    playlistDetail(id)
} catch (error: Exception) {
    if (playlists().any { it.id == id }) throw error else null
}

/** Route.Playlist. */
@Composable
fun PlaylistScreen(route: Route.Playlist) {
    // Null once it is gone (a sync removed it while the page was open).
    val detailLoad = rememberLoaded(route.id) { playlistOrGone(route.id) }
    val detail by detailLoad
    val gone = detail == null && !detailLoad.loading && !detailLoad.failed
    // The page says so a moment, then goes back, never showing an empty or a wrong list.
    LaunchedEffect(gone) {
        if (gone) {
            delay(1500)
            Selection.clear()
            Ui.leavePlaylist.tryEmit(route.id)
        }
    }
    val summary by rememberLoaded(route.id) { playlists().firstOrNull { it.id == route.id } }
    val playing = rememberPlayingId()
    val state = rememberLazyListState()
    // An account playlist listed but not read yet: its songs are read now ("Loading songs…").
    val waiting = summary?.songsWaiting == true
    var reading by remember(route.id) { mutableStateOf(false) }
    var readLine by remember(route.id) { mutableStateOf<String?>(null) }
    var readTry by remember(route.id) { mutableIntStateOf(0) }
    LaunchedEffect(route.id, waiting, readTry) {
        if (!waiting) return@LaunchedEffect
        reading = true
        readLine = null
        offMain { core.readServerPlaylist(route.id) }
            .onSuccess { NeedleApp.instance.libraryChanged() }
            .onFailure { readLine = it.message?.ifBlank { null } ?: "Its songs could not be read now." }
        reading = false
    }
    var deleting by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    val d = detail
    // One the server lets you only read: its name and songs stay as the server has them.
    val readOnly = d?.readOnly == true
    // A song dragged to a new place stays there until the list is read again.
    var moved by remember(d) { mutableStateOf<List<Song>?>(null) }
    val list = moved ?: d?.songs.orEmpty()
    val context = androidx.compose.ui.platform.LocalContext.current
    val picture = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
        pickedFile(context, uri, { core.setPlaylistPicture(route.id, it) }) { NeedleApp.instance.libraryChanged() }
    }
    val export = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.CreateDocument("audio/x-mpegurl")) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching {
                val file = java.io.File(context.cacheDir, "export.m3u8")
                core.exportPlaylist(route.id, file.absolutePath)
                context.contentResolver.openOutputStream(uri)!!.use { out -> file.inputStream().use { it.copyTo(out) } }
                file.delete()
            }.onSuccess { showMessage("Exported") }.onFailure { showMessage(it.message ?: "Could not export it") }
        }
    }
    // One change at a time: until the list is read again, its places are the old ones.
    var writing by remember { mutableStateOf(false) }
    LaunchedEffect(d) { writing = false }
    LaunchedEffect(writing) {
        if (writing) {
            delay(10_000)
            writing = false
            moved = null
        }
    }
    // Told when it did not go just as asked; a change that went to a copy opens the copy.
    val written: (fyi.nnx.needle.core.PlaylistSaved) -> Unit = { tellSaved(route.id, it, null) }
    // Put in order: each row gets a handle to drag it by.
    var arranging by remember { mutableStateOf(false) }
    val reorder = rememberReorder(list.size, state) { from, to ->
        val positions = d?.positions.orEmpty()
        if (!writing && from in positions.indices && to in positions.indices) {
            writing = true
            moved = list.toMutableList().apply { if (from in indices && to in indices) add(to, removeAt(from)) }
            val song = d?.songs?.getOrNull(from)?.id.orEmpty()
            libraryWrite({ core.moveInPlaylist(route.id, positions[from], positions[to], song) }, { writing = false; moved = null; showMessage(it.message ?: "Could not reorder it") }, written)
        }
    }
    val art = summary?.artwork ?: list.firstNotNullOfOrNull { it.artwork }
    val name = d?.name ?: route.name
    val smart = d?.rule != null
    val canPlay = d != null && (list.isNotEmpty() || waiting)
    val canRemove = d != null && !smart && !readOnly && d.canRemoveSongs
    val canArrange = d != null && !smart && !readOnly && d.canReorder && list.size > 1
    val keys = songKeys(list)
    reorder.keys = keys
    WantCovers(state)
    DetailPage(art, name, seed = name, state = state, onPlay = if (canPlay) ({ playPlaylist(route.id, name, false) }) else null, onMenu = if (d != null) ({ menu = true }) else null) {
        item(key = "head") {
            DetailHead(
                cover = { m -> PlaylistCover(summary?.mosaic.orEmpty(), summary?.artwork, name, m, M3Corners.BigCover) },
                title = name,
                kicker = if (smart) "Smart playlist" else "Playlist",
                sub = d?.description?.ifBlank { null },
                facts = listOfNotNull(
                    // Waiting: the count its list gave (none when it gave none).
                    if (waiting) summary?.listedCount?.takeIf { it > 0u }?.let { count(it.toInt(), "song") } else d?.let { count(list.size, "song") },
                    d?.takeIf { list.isNotEmpty() }?.let { minutesOf(list) },
                ).joinToString(" · ").ifBlank { null },
                buttons = if (!canPlay) null else ({
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        PlaylistChips(d?.rule, d?.server == true, readOnly)
                        PlayButtons({ playPlaylist(route.id, name, false) }, { playPlaylist(route.id, name, true) }) {
                            if (d != null && !readOnly && d.canRename) RoundButton(Icons.Rounded.Edit, "Edit") { Ui.sheet.value = Sheet.EditPlaylist(d.id) }
                        }
                    }
                }),
            )
        }
        item(key = "head-gap") { Gap(12.dp) }
        if (arranging) item(key = "arranging") {
            Row(Modifier.fillMaxWidth().padding(start = Margin + 4.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Drag the handles to put songs in order", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                TextButton(onClick = { arranging = false }) { Text("Done") }
            }
        }
        if (detailLoad.loading) items(6) { RowPlaceholder() }
        if (gone) item(key = "gone") { PageNote("This playlist was removed.") }
        if (d != null && list.isEmpty() && waiting) {
            item(key = "waiting") {
                Row(Modifier.fillMaxWidth().padding(start = Margin + 4.dp, end = 8.dp, top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(if (reading || readLine == null) "Loading songs…" else readLine!!, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                    if (!reading && readLine != null) TextButton(onClick = { readTry++ }) { Text("Try again") }
                }
            }
        } else if (d != null && list.isEmpty()) {
            item(key = "empty") {
                Column(Modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(Modifier.size(72.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
                        Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null, Modifier.size(32.dp), tint = MaterialTheme.colorScheme.onSecondaryContainer)
                    }
                    Text(
                        when {
                            smart -> "No songs match its rule yet."
                            readOnly -> "No songs in it on the server yet."
                            else -> "Add songs from any song's menu: Add to a playlist."
                        },
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.padding(top = 16.dp),
                    )
                }
            }
        }
        itemsIndexed(list, key = { i, _ -> keys[i] }) { i, song ->
            val remove: (() -> Unit)? = if (!canRemove) null else ({
                if (!writing) d?.positions?.getOrNull(i)?.let { position ->
                    writing = true
                    libraryWrite({ core.removeFromPlaylist(route.id, position, song.id) }, { writing = false; showMessage(it.message ?: "Could not remove it") }, written)
                }
            })
            val handle = arranging && canArrange
            SongRow(
                song,
                modifier = Modifier.entrance(i).then(if (handle) Modifier.reorderRow(reorder, i) else Modifier),
                playing = song.id == playing,
                remove = remove,
                menu = !handle,
                trailing = if (handle) ({ DragHandle(reorder, i) }) else null,
            ) { playPlaylistFrom(route.id, name, list, i) }
        }
    }
    if (menu && d != null) PlaylistMenu(
        d, art,
        onDelete = { deleting = true },
        onPicture = { tryOpen("file picker") { picture.launch(arrayOf("image/*")) } },
        onCovers = { libraryWrite({ core.setPlaylistPicture(d.id, null) }) },
        onExport = { tryOpen("file picker") { export.launch("${d.name}.m3u8") } },
        onArrange = if (canArrange) ({ arranging = true }) else null,
    ) { menu = false }
    if (deleting && d != null && !readOnly) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            title = { Text("Delete ${d.name}?") },
            text = { Text(if (d.server) "The playlist goes, here and on your music server. Its songs stay." else "The playlist goes. Its songs stay in your library.") },
            confirmButton = {
                TextButton(onClick = {
                    deleting = false
                    NeedleApp.instance.scope.launch(Dispatchers.Main) {
                        withContext(Dispatchers.IO) { runCatching { core.deletePlaylist(d.id) } }
                            .onSuccess {
                                // Away from the page first; the lists are told once it has gone.
                                Selection.clear()
                                Ui.leavePlaylist.tryEmit(d.id)
                                delay(400)
                                NeedleApp.instance.libraryChanged()
                                showMessage("Deleted ${d.name}")
                            }
                            .onFailure { showMessage("Could not delete it: ${it.message}") }
                    }
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { deleting = false }) { Text("Cancel") } },
        )
    }
}

/** A tap on a playlist's song: the playlist from that song, as the core plays playlists. */
private fun playPlaylistFrom(id: String, name: String, list: List<Song>, i: Int) =
    fyi.nnx.needle.ui.playSongs(list.map { it.id }, i)

/** Small chips under a playlist's facts: its rule, "On your server", "Read-only". */
@Composable
private fun PlaylistChips(rule: String?, server: Boolean, readOnly: Boolean) {
    val chips = buildList {
        if (rule != null) add(Icons.Rounded.AutoAwesome to rule.ifBlank { "Every song" })
        if (server) add(Icons.Rounded.Dns to "On your server")
        if (readOnly) add(Icons.Rounded.Lock to "Read-only")
    }
    if (chips.isEmpty()) return
    Row(
        Modifier.horizontalScroll(rememberScrollState()).padding(bottom = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) { chips.forEach { (icon, label) -> SmallChip(icon, label) } }
}

@Composable
private fun SmallChip(icon: ImageVector, label: String) {
    Row(
        Modifier.clip(M3Corners.Thumb).background(MaterialTheme.colorScheme.secondaryContainer).padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(icon, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSecondaryContainer)
        Text(label, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSecondaryContainer, maxLines = 1)
    }
}

/** Route.SourcePlaylist: a source's playlist (Apple Music, a plugin), in the same page. */
@Composable
fun SourcePlaylistScreen(route: Route.SourcePlaylist) {
    val page = rememberSourcePage(route, accountKey(route.source)) { Sources.api.playlist(route.source, route.id, 0u) }
    val load = page.load
    val first = (load as? SourceLoad.Came)?.value
    // Later pages come at the end, so nothing shown moves.
    var later by remember(first) { mutableStateOf(emptyList<CataloguePlaylistRow>()) }
    var complete by remember(first) { mutableStateOf(first?.more == false) }
    var unavailable by remember(first) { mutableStateOf(first?.unavailable ?: 0u) }
    LaunchedEffect(first) {
        var more = first?.more == true
        var at = 1u
        while (more && at < 20u) {
            val next = offMain { Sources.api.playlist(route.source, route.id, at) }.getOrNull() ?: break
            later = later + next.items()
            if (next.unavailable > 0u) unavailable = next.unavailable
            more = next.more
            complete = !more
            at++
        }
    }
    // One list in the playlist's own order: a video is a row like a song.
    val items = first?.items().orEmpty() + later
    val songs = remember(items) { items.mapNotNull { (it as? CataloguePlaylistRow.Song)?.song } }
    val videos = remember(items) { items.mapNotNull { (it as? CataloguePlaylistRow.Video)?.video } }
    val rows = remember(items) {
        items.map { item ->
            when (item) {
                is CataloguePlaylistRow.Song -> item.song.asSong()
                is CataloguePlaylistRow.Video -> item.video.asRow()
            }
        }
    }
    val playlist = first?.playlist
    val name = Sources.named(route.source)?.name ?: playlist?.source?.name ?: route.source
    val title = (playlist?.title ?: route.title).ifBlank { "Playlist" }
    val art = (playlist?.cover ?: route.cover).ifEmpty { null } ?: rows.firstNotNullOfOrNull { it.artwork }
    val playingNow = NeedleApp.instance.currentSong.collectAsState().value
    var menu by remember { mutableStateOf(false) }
    val canPlay = songs.any { it.playable } || videos.isNotEmpty()
    if (menu && playlist != null) SourcePlaylistMenu(playlist, items.takeIf { complete }) { menu = false }
    DetailPage(art, title, seed = title, onPlay = if (canPlay) ({ playSourceRows(items) }) else null, onMenu = if (playlist != null) ({ menu = true }) else null) {
        item(key = "head") {
            DetailHead(
                cover = { m -> HeadCover(art, title, m) },
                title = title,
                kicker = "Playlist",
                sub = shownText(playlist?.owner),
                facts = first?.let { playlistItemsLine(items) },
                note = name,
                buttons = if (!canPlay) null else ({ PlayButtons({ playSourceRows(items) }, { playSourceRows(items.shuffled()) }) }),
            )
        }
        item(key = "head-gap") { Gap(12.dp) }
        when (load) {
            is SourceLoad.Out -> item(key = "wait") { if (pastPlaceholderTime(load.since)) Column { repeat(6) { RowPlaceholder() } } }
            is SourceLoad.Failed -> item(key = "failed") { SourceLine(plainSourceError(name, load.sentence), page.retry) }
            is SourceLoad.Came -> if (items.isEmpty()) {
                item(key = "none") { SourceLine("$name gave nothing for this playlist.", null) }
            } else {
                itemsIndexed(rows, key = { i, r -> "r$i-${r.id}" }) { i, row ->
                    val on = playingNow != null && (
                        SourceVideoRows.of(row.id)?.let { v -> playingNow.isVideo && playingNow.title == v.title && playingNow.artist == v.artist }
                            ?: SourceSongs.of(row.id)?.let { playingNow.isPlayingAs(it) }
                            ?: (playingNow.id == row.id)
                        )
                    SongRow(row, playing = on) { playSourceRows(items, i) }
                }
                if (unavailable > 0u) item(key = "unavailable") {
                    PageNote(if (unavailable == 1u) "1 item is not available" else "${number(unavailable.toLong())} items are not available")
                }
            }
        }
    }
}
