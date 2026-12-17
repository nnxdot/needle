package fyi.nnx.needle.m3e.extras

import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.SourceMarks
import fyi.nnx.needle.ui.SourceItems
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.IosShare
import androidx.compose.material.icons.rounded.LibraryAdd
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.QueuePlayNext
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.RemoveCircleOutline
import androidx.compose.material.icons.rounded.SaveAlt
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material.icons.rounded.SwapVert
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import fyi.nnx.needle.m3e.adaptive.AdaptiveBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.CatalogueSong
import fyi.nnx.needle.core.PlaylistDetail
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.m3e.library.AddToPlaylistSheet
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.EditPlaylistSheet
import fyi.nnx.needle.m3e.library.EditTagsSheet
import fyi.nnx.needle.m3e.library.NewPlaylistSheet
import fyi.nnx.needle.m3e.player.PlayOnSheet
import fyi.nnx.needle.m3e.player.SleepTimerSheet
import fyi.nnx.needle.m3e.player.SpeedPitchSheet
import fyi.nnx.needle.ui.LocalAlbumHere
import fyi.nnx.needle.ui.LocalSourceAlbumHere
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Selection
import fyi.nnx.needle.ui.Sheet
import fyi.nnx.needle.ui.SourceSongs
import fyi.nnx.needle.ui.SourceVideoRows
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.items
import fyi.nnx.needle.ui.addSourceSongs
import fyi.nnx.needle.ui.addToQueue
import fyi.nnx.needle.ui.asCatalogueSong
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.fileRows
import fyi.nnx.needle.ui.filesChangeable
import fyi.nnx.needle.ui.fromServer
import fyi.nnx.needle.ui.isSourceRow
import fyi.nnx.needle.ui.keepAndSave
import fyi.nnx.needle.ui.keepOffline
import fyi.nnx.needle.ui.libraryWrite
import fyi.nnx.needle.ui.offMain
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.ui.openIn
import fyi.nnx.needle.ui.openInBrowser
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.playSourceSongs
import fyi.nnx.needle.ui.playSourceVideos
import fyi.nnx.needle.ui.queuePlaylist
import fyi.nnx.needle.ui.queueSourceSongs
import fyi.nnx.needle.ui.rememberNotInLibrary
import fyi.nnx.needle.ui.saveToMusic
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.shownCover
import fyi.nnx.needle.ui.songCommands
import fyi.nnx.needle.ui.sourceRadio
import fyi.nnx.needle.ui.startRadioFrom
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Today's seven sheets (`Ui.sheet`, set from anywhere): Add to playlist, New playlist, Edit
 * playlist, Play on, Edit tags, Sleep timer, Speed and pitch. One host over everything.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SheetsHost() {
    val sheet by Ui.sheet.collectAsState()
    val shown = sheet ?: return
    AdaptiveBottomSheet(onDismissRequest = { Ui.sheet.value = null }, containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column(Modifier.navigationBarsPadding()) {
            when (shown) {
                // Library helper: library/LibrarySheets.kt
                is Sheet.AddToPlaylist -> AddToPlaylistSheet(shown)
                is Sheet.NewPlaylist -> NewPlaylistSheet(shown)
                is Sheet.EditPlaylist -> EditPlaylistSheet(shown)
                is Sheet.EditTags -> EditTagsSheet(shown)
                // Player helper: player/PlayerSheets.kt
                Sheet.PlayOn -> PlayOnSheet()
                Sheet.SleepTimer -> SleepTimerSheet()
                Sheet.SpeedPitch -> SpeedPitchSheet()
            }
        }
    }
}

// ---------- The menus: one sheet look for songs, albums, playlists, folders

/**
 * A menu's action. `act { }` runs at once while the sheet slides away (Play next, Go to album);
 * `act.after { }` waits until it has gone, for what opens another sheet or a window.
 */
class MenuAct(private val run: (after: Boolean, work: () -> Unit) -> Unit) {
    operator fun invoke(work: () -> Unit) = run(false, work)
    fun after(work: () -> Unit) = run(true, work)
}

/**
 * A menu as a sheet from the foot: the thing's cover and name at the top, then its actions in
 * short segmented groups (rule 6: the same rounded group as settings). [round]: an artist's
 * picture is a circle.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MenuSheet(
    art: String?,
    title: String,
    sub: String?,
    onDismiss: () -> Unit,
    seed: String = title,
    round: Boolean = false,
    head: (@Composable ColumnScope.() -> Unit)? = null,
    content: @Composable ColumnScope.(MenuAct) -> Unit,
) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    // Once only: rows still take taps while the sheet slides away.
    var acted by remember { mutableStateOf(false) }
    val act = MenuAct { after, work ->
        if (!acted) {
            acted = true
            if (!after) work()
            scope.launch { state.hide() }.invokeOnCompletion { onDismiss(); if (after) work() }
        }
    }
    AdaptiveBottomSheet(onDismissRequest = onDismiss, sheetState = state, containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(horizontal = 16.dp).padding(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.padding(horizontal = 4.dp)) {
                Cover(art, seed, Modifier.size(56.dp), if (round) CircleShape else M3Corners.Thumb)
                Column(Modifier.weight(1f)) {
                    Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (sub != null) Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            head?.invoke(this)
            content(act)
        }
    }
}

/** The rows a group holds, for [MenuGroup] to give each its corners. */
class MenuRows {
    internal data class Item(val icon: ImageVector, val label: String, val danger: Boolean, val checked: Boolean?, val onClick: () -> Unit)
    internal val rows = mutableListOf<Item>()
    fun choice(icon: ImageVector, label: String, checked: Boolean, onClick: () -> Unit) {
        rows += Item(icon, label, false, checked, onClick)
    }
    fun row(icon: ImageVector, label: String, danger: Boolean = false, onClick: () -> Unit) {
        rows += Item(icon, label, danger, null, onClick)
    }
}

/**
 * A short group of menu rows, segmented: 2 dp apart, the group's outer corners round (20 dp),
 * the inner ones small (rule 6). An empty group draws nothing.
 */
@Composable
fun MenuGroup(build: MenuRows.() -> Unit) {
    val rows = MenuRows().apply(build).rows
    if (rows.isEmpty()) return
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        rows.forEachIndexed { i, (icon, label, danger, checked, onClick) ->
            val top = if (i == 0) 20.dp else 6.dp
            val bottom = if (i == rows.lastIndex) 20.dp else 6.dp
            val shape = RoundedCornerShape(topStart = top, topEnd = top, bottomStart = bottom, bottomEnd = bottom)
            val color = if (checked == true) MaterialTheme.colorScheme.onPrimaryContainer else if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(if (checked == true) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh)
                    .semantics { if (checked != null) selected = checked }
                    .clickable(role = if (checked != null) Role.RadioButton else Role.Button, onClick = onClick)
                    .heightIn(min = 56.dp)
                    .padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Icon(icon, null, tint = if (danger || checked == true) color else MaterialTheme.colorScheme.onSurfaceVariant)
                Text(label, Modifier.weight(1f).padding(vertical = 10.dp), style = MaterialTheme.typography.bodyLarge, color = color)
                if (checked != null) androidx.compose.material3.RadioButton(selected = checked, onClick = null)
            }
        }
    }
}

/**
 * A song's five stars: a tap sets them, a tap on the same one clears them. They change at once;
 * a write that fails puts them back.
 */
@Composable
fun SongStars(song: Song, modifier: Modifier = Modifier) {
    val haptic = rememberHaptic()
    var stars by remember(song.id) { mutableIntStateOf(song.rating.toInt()) }
    LaunchedEffect(song.id) {
        withContext(Dispatchers.IO) { runCatching { core.rating(song.id).toInt() }.getOrNull() }?.let { stars = it }
    }
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) {
        (1..5).forEach { n ->
            IconButton(modifier = Modifier.semantics { selected = n == stars }, onClick = {
                Haptics.tick(haptic)
                val want = if (stars == n) 0 else n
                val was = stars
                stars = want
                libraryWrite({ core.rate(song.id, want.toUByte()) }, { stars = was; showMessage("Could not rate it: ${it.message}") }) {
                    showMessage(if (want == 0) "Stars taken off" else "Rated ${"★".repeat(want)}")
                }
            }) {
                Icon(
                    if (n <= stars) Icons.Rounded.Star else Icons.Rounded.StarBorder,
                    if (n == 1) "1 star" else "$n stars",
                    tint = if (n <= stars) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(30.dp),
                )
            }
        }
    }
}

/**
 * A song's menu (today's `SongSheet`): stars; Play next, Add to queue, Start radio; Add to a
 * playlist, Remove from this playlist, Select; Keep on this phone / Save to my music / Edit
 * tags; Go to album, Go to artist, Time the lyrics; for the song playing, Speed and pitch and
 * Sleep timer; plugin commands. A source's song that is not in the library gets the source's
 * menu, a source's video its own.
 */
@Composable
fun SongMenu(song: Song, remove: (() -> Unit)? = null, onDismiss: () -> Unit) {
    val resolved = if (song.isSourceRow()) {
        val index by SourceMarks.index.collectAsState()
        val saved = SourceSongs.of(song.id)?.let(index::resolve)
        if (saved?.libraryId != null) saved.asSong() else song
    } else song
    ResolvedSongMenu(resolved, remove, onDismiss)
}

@Composable
private fun ResolvedSongMenu(song: Song, remove: (() -> Unit)?, onDismiss: () -> Unit) {
    val video = SourceVideoRows.of(song.id)
    val notInLibrary = rememberNotInLibrary(song)
    val fromSource = if (video != null) null else if (song.isSourceRow()) SourceSongs.of(song.id) else if (notInLibrary) song.asCatalogueSong() else null
    MenuSheet(song.shownCover, song.title.ifBlank { "Unknown song" }, song.artist.ifBlank { null }, onDismiss, seed = song.album.ifBlank { song.title }) { act ->
        when {
            video != null -> MenuGroup {
                row(Icons.Rounded.PlayArrow, "Play") { act { playSourceVideos(listOf(video), 0) } }
                row(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") {
                    act.after {
                        NeedleApp.instance.scope.launch {
                            offMain { core.catalogueKeepVideos(listOf(video)) }
                                .onSuccess { ids -> if (ids.isNotEmpty()) Ui.sheet.value = Sheet.AddToPlaylist(ids) }
                                .onFailure { showMessage(it.message ?: "Could not add it") }
                        }
                    }
                }
            }
            fromSource != null -> SourceSongRows(fromSource, act)
            else -> LibrarySongRows(song, remove, act)
        }
    }
}

@Composable
private fun LibrarySongRows(song: Song, remove: (() -> Unit)?, act: MenuAct) {
    val nav = LocalNav.current
    SongStars(song)
    MenuGroup {
        row(Icons.Rounded.QueuePlayNext, "Play next") { act { addToQueue(next = true) { listOf(song.id) } } }
        row(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { addToQueue(next = false) { listOf(song.id) } } }
        row(Icons.Rounded.Radio, "Start radio") { act { startRadioFrom(song) } }
    }
    MenuGroup {
        row(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") { act.after { Ui.sheet.value = Sheet.AddToPlaylist(listOf(song.id)) } }
        if (remove != null) row(Icons.Rounded.RemoveCircleOutline, "Remove from this playlist") { act(remove) }
        row(Icons.Rounded.CheckCircle, "Select") { act { Selection.start(song) } }
    }
    // The file rows: a server's song may be kept or saved (as the core says); the phone's own
    // songs' tags may be changed.
    val kept by produceState<Boolean?>(null, song.id) {
        value = if (song.fromServer()) withContext(Dispatchers.IO) { runCatching { core.isKept(song.id) }.getOrDefault(false) } else false
    }
    val abilities = if (song.fromServer()) keepAndSave(song.id) else null
    MenuGroup {
        if (song.fromServer()) {
            val (keep, save) = abilities ?: (false to false)
            kept?.let { k ->
                fileRows(keep, save, k).forEach { label ->
                    if (label == "Save to my music") row(Icons.Rounded.SaveAlt, label) { act { saveToMusic(listOf(song.id)) } }
                    else row(Icons.Rounded.DownloadForOffline, label) { act { keepOffline(listOf(song.id), !k) } }
                }
            }
        } else if (filesChangeable && !song.onComputer()) {
            row(Icons.Rounded.Edit, "Edit tags") { act.after { Ui.sheet.value = Sheet.EditTags(listOf(song.id)) } }
        }
    }
    val albumHere = LocalAlbumHere.current?.title == song.album
    MenuGroup {
        if (!albumHere && song.album.isNotBlank()) row(Icons.Rounded.Album, "Go to album") { act { nav.open(Route.AlbumOf(song.album, song.id)) } }
        row(Icons.Rounded.Person, "Go to artist") { act { nav.open(Route.Artist(song.artist)) } }
        row(Icons.Rounded.Lyrics, "Time the lyrics") { act { nav.open(Route.Timing(song.id)) } }
    }
    val playingNow = NeedleApp.instance.playingId.collectAsState().value == song.id
    if (playingNow && !song.onComputer()) MenuGroup {
        row(Icons.Rounded.Speed, "Speed and pitch") { act.after { Ui.sheet.value = Sheet.SpeedPitch } }
        row(Icons.Rounded.Bedtime, "Sleep timer") { act.after { Ui.sheet.value = Sheet.SleepTimer } }
    }
    val commands = songCommands()
    MenuGroup {
        commands.forEach { (plugin, command) ->
            row(Icons.Rounded.Extension, command.title) { act.after { core.runPluginCommand(plugin, command.id, listOf(song.id)) } }
        }
    }
}

/** A source's song not in the library: Play, Play next, Add to queue, Add to library, its radio, its album and artist, Open in. */
@Composable
private fun SourceSongRows(song: CatalogueSong, act: MenuAct) {
    val nav = LocalNav.current
    val source = Sources.named(song.source.id)
    MenuGroup {
        if (song.playable) {
            row(Icons.Rounded.PlayArrow, "Play") { act { playSourceSongs(listOf(song)) } }
            row(Icons.Rounded.QueuePlayNext, "Play next") { act { queueSourceSongs(listOf(song), next = true) } }
            row(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { queueSourceSongs(listOf(song), next = false) } }
            row(Icons.Rounded.LibraryAdd, "Add to library") { act { addSourceSongs(listOf(song)) } }
        }
        if (source?.canRadio == true) row(Icons.Rounded.Radio, "Start radio") { act { sourceRadio(song.source.id, "song", song.id, song.title) } }
    }
    val albumHere = LocalSourceAlbumHere.current == song.albumId
    MenuGroup {
        if (song.albumId.isNotEmpty() && !albumHere) row(Icons.Rounded.Album, "Go to album") {
            act { nav.open(Route.SourceAlbum(song.source.id, song.albumId, song.album, song.artist, song.cover)) }
        }
        if (song.artistId.isNotEmpty()) row(Icons.Rounded.Person, "Go to artist") { act { nav.open(Route.SourceArtist(song.source.id, song.artistId, song.artist)) } }
    }
    val playing = NeedleApp.instance.currentSong.collectAsState().value?.takeIf { it.source?.id == song.source.id && it.sourceItemId == song.id }
    if (playing != null) MenuGroup { row(Icons.Rounded.Lyrics, "Time the lyrics") { act { nav.open(Route.Timing(playing.id)) } } }
    openIn(song.source.name, song.webUrl)?.let { (label, url) ->
        MenuGroup { row(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } } }
    }
}

/** An album's menu (a long press on its cover, its page's ⋯): Play, Shuffle, Play next, Add to queue, Add to a playlist, Go to album, Go to artist. */
@Composable
fun AlbumMenu(album: Album, onDismiss: () -> Unit) {
    val source = SourceItems.album(album.key)
    if (source != null) {
        SourceAlbumMenu(source, null, onDismiss)
        return
    }
    val nav = LocalNav.current
    fun ids() = runCatching { core.albumSongs(album.key).map { it.id } }.getOrDefault(emptyList())
    fun withIds(then: (List<String>) -> Unit) {
        NeedleApp.instance.scope.launch(Dispatchers.Main) { then(withContext(Dispatchers.IO) { ids() }) }
    }
    val here = LocalAlbumHere.current?.key == album.key
    MenuSheet(album.artwork, album.title.ifBlank { "Unknown album" }, album.artist.ifBlank { null }, onDismiss, seed = album.title + album.artist) { act ->
        MenuGroup {
            row(Icons.Rounded.PlayArrow, "Play") { act { withIds { if (it.isNotEmpty()) playSongs(it) } } }
            row(Icons.Rounded.Shuffle, "Shuffle") { act { withIds { if (it.isNotEmpty()) playSongs(it.shuffled()) } } }
        }
        MenuGroup {
            row(Icons.Rounded.QueuePlayNext, "Play next") { act { addToQueue(next = true) { ids() } } }
            row(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { addToQueue(next = false) { ids() } } }
            row(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") { act.after { withIds { Ui.sheet.value = Sheet.AddToPlaylist(it) } } }
        }
        MenuGroup {
            if (!here) row(Icons.Rounded.Album, "Go to album") { act { nav.open(Route.AlbumPage(album)) } }
            row(Icons.Rounded.Person, "Go to artist") { act { nav.open(Route.Artist(album.artist)) } }
        }
    }
}

/**
 * A playlist's menu (its page's ⋯): Play next, Add to queue; Edit, Put in order; Choose a
 * picture, Use its songs' covers, Export as a playlist file; Delete playlist (red).
 */
@Composable
fun PlaylistMenu(
    detail: PlaylistDetail,
    art: String?,
    onDelete: () -> Unit,
    onPicture: () -> Unit,
    onCovers: () -> Unit,
    onExport: () -> Unit,
    onArrange: (() -> Unit)?,
    onDismiss: () -> Unit,
) {
    val ids = detail.songs.map { it.id }
    val kind = if (detail.rule != null) "Smart playlist" else count(ids.size, "song")
    MenuSheet(art, detail.name, if (detail.readOnly) "Read-only on the server · $kind" else kind, onDismiss) { act ->
        if (ids.isNotEmpty() || detail.server) MenuGroup {
            row(Icons.Rounded.QueuePlayNext, "Play next") { act { queuePlaylist(detail.id, next = true) } }
            row(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { queuePlaylist(detail.id, next = false) } }
        }
        if (!detail.readOnly) MenuGroup {
            if (detail.canRename) row(Icons.Rounded.Edit, "Edit") { act.after { Ui.sheet.value = Sheet.EditPlaylist(detail.id) } }
            if (onArrange != null) row(Icons.Rounded.SwapVert, "Put in order") { act(onArrange) }
        }
        MenuGroup {
            row(Icons.Rounded.Image, "Choose a picture") { act.after(onPicture) }
            row(Icons.Rounded.GridView, "Use its songs' covers") { act(onCovers) }
            row(Icons.Rounded.IosShare, "Export as a playlist file") { act.after(onExport) }
        }
        if (!detail.readOnly && detail.canDelete) MenuGroup {
            row(Icons.Rounded.Delete, "Delete playlist", danger = true) { act.after(onDelete) }
        }
    }
}

/** A folder's menu (a long press on its row, its page's ⋯): Add to playlist…, New playlist from this folder. */
@Composable
fun FolderMenu(path: String, name: String, onDismiss: () -> Unit) {
    MenuSheet(null, name, path, onDismiss) { act ->
        MenuGroup {
            row(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to playlist…") { act.after { Ui.sheet.value = Sheet.AddToPlaylist(emptyList(), folder = path) } }
            row(Icons.Rounded.CreateNewFolder, "New playlist from this folder") { act.after { Ui.sheet.value = Sheet.NewPlaylist(emptyList(), folder = path) } }
        }
    }
}


/** A source album's menu (its page's ⋯, a long press on its tile): Play, Shuffle; Play next, Add to queue, Add to library; Go to artist; Open in <source>. */
@Composable
fun SourceAlbumMenu(album: fyi.nnx.needle.core.CatalogueAlbum, songs: List<fyi.nnx.needle.core.CatalogueSong>?, onDismiss: () -> Unit) {
    val nav = LocalNav.current
    fun withSongs(then: (List<fyi.nnx.needle.core.CatalogueSong>) -> Unit) {
        if (songs != null) return then(songs)
        NeedleApp.instance.scope.launch {
            offMain { fyi.nnx.needle.ui.Sources.api.album(album.source.id, album.id).songs }
                .onSuccess(then).onFailure { showMessage(fyi.nnx.needle.ui.plainSourceError(album.source.name, it.message ?: "")) }
        }
    }
    MenuSheet(album.cover.ifEmpty { null }, album.title.ifBlank { "Unknown album" }, album.artist.ifBlank { null }, onDismiss, seed = album.title + album.artist) { act ->
        MenuGroup {
            row(Icons.Rounded.PlayArrow, "Play") { act { withSongs { playSourceSongs(it) } } }
            row(Icons.Rounded.Shuffle, "Shuffle") { act { withSongs { playSourceSongs(it.filter { s -> s.playable }.shuffled()) } } }
        }
        MenuGroup {
            row(Icons.Rounded.QueuePlayNext, "Play next") { act { withSongs { queueSourceSongs(it, next = true) } } }
            row(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { withSongs { queueSourceSongs(it, next = false) } } }
            if (songs == null || songs.any { it.libraryId == null && it.playable }) {
                row(Icons.Rounded.LibraryAdd, "Add to library") { act { withSongs { list ->
                    val missing = list.filter { it.libraryId == null && it.playable }
                    if (missing.isEmpty()) showMessage("Already in your library") else fyi.nnx.needle.ui.addSourceSongs(missing)
                } } }
            }
        }
        if (album.artistId.isNotEmpty()) MenuGroup {
            row(Icons.Rounded.Person, "Go to artist") { act { nav.open(Route.SourceArtist(album.source.id, album.artistId, album.artist)) } }
        }
        openIn(album.source.name, album.webUrl)?.let { (label, url) ->
            MenuGroup { row(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } } }
        }
    }
}

/** A source playlist's menu: Play, Shuffle, Play next, Add to queue, Add its songs to library; Open in <source>. */
@Composable
fun SourcePlaylistMenu(playlist: fyi.nnx.needle.core.CataloguePlaylist, rows: List<fyi.nnx.needle.core.CataloguePlaylistRow>?, onDismiss: () -> Unit) {
    fun withRows(then: (List<fyi.nnx.needle.core.CataloguePlaylistRow>) -> Unit) {
        if (rows != null) return then(rows)
        NeedleApp.instance.scope.launch {
            offMain { fyi.nnx.needle.ui.Sources.api.playlist(playlist.source.id, playlist.id, 0u) }.map { it.items() }
                .onSuccess(then).onFailure { showMessage(fyi.nnx.needle.ui.plainSourceError(playlist.source.name, it.message ?: "")) }
        }
    }
    fun songsOf(list: List<fyi.nnx.needle.core.CataloguePlaylistRow>) = list.mapNotNull { (it as? fyi.nnx.needle.core.CataloguePlaylistRow.Song)?.song }
    MenuSheet(playlist.cover.ifEmpty { null }, playlist.title.ifBlank { "Playlist" }, fyi.nnx.needle.ui.shownText(playlist.owner), onDismiss) { act ->
        MenuGroup {
            row(Icons.Rounded.PlayArrow, "Play") { act { withRows { fyi.nnx.needle.ui.playSourceRows(it) } } }
            row(Icons.Rounded.Shuffle, "Shuffle") { act { withRows { fyi.nnx.needle.ui.playSourceRows(it.shuffled()) } } }
        }
        MenuGroup {
            row(Icons.Rounded.QueuePlayNext, "Play next") { act { withRows { fyi.nnx.needle.ui.queueSourceRows(it, next = true) } } }
            row(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { withRows { fyi.nnx.needle.ui.queueSourceRows(it, next = false) } } }
            row(Icons.Rounded.LibraryAdd, "Add its songs to library") { act { withRows { fyi.nnx.needle.ui.addSourceSongs(songsOf(it).filter { s -> s.libraryId == null && s.playable }) } } }
        }
        openIn(playlist.source.name, playlist.webUrl)?.let { (label, url) ->
            MenuGroup { row(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } } }
        }
    }
}

/** A source artist's menu: Add their songs to library; Open in <source>. */
@Composable
fun SourceArtistMenu(artist: fyi.nnx.needle.core.CatalogueArtist, onDismiss: () -> Unit) {
    MenuSheet(artist.cover.ifEmpty { null }, artist.name.ifBlank { "Unknown artist" }, artist.source.name, onDismiss, round = true) { act ->
        MenuGroup {
            row(Icons.Rounded.LibraryAdd, "Add their songs to library") {
                act {
                    NeedleApp.instance.scope.launch {
                        offMain { fyi.nnx.needle.ui.Sources.api.artistSongs(artist.source.id, artist.id) }
                            .onSuccess { fyi.nnx.needle.ui.addSourceSongs(it.filter { s -> s.libraryId == null && s.playable }) }
                            .onFailure { showMessage(fyi.nnx.needle.ui.plainSourceError(artist.source.name, it.message ?: "")) }
                    }
                }
            }
        }
        openIn(artist.source.name, artist.webUrl)?.let { (label, url) ->
            MenuGroup { row(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } } }
        }
    }
}
