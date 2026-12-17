package fyi.nnx.needle.m3e.player

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.QueuePlayNext
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxDefaults
import androidx.compose.material3.SwipeToDismissBoxState
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.RepeatMode
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.kit.CookieCover
import fyi.nnx.needle.m3e.kit.CoverImage
import fyi.nnx.needle.m3e.kit.SquareToggle
import fyi.nnx.needle.m3e.kit.ToolSheetHost
import fyi.nnx.needle.ui.Controls
import fyi.nnx.needle.ui.DragHandle
import fyi.nnx.needle.ui.LocalRows
import fyi.nnx.needle.ui.PcPrefix
import fyi.nnx.needle.ui.ServerSource
import fyi.nnx.needle.ui.SongMark
import fyi.nnx.needle.ui.WantCovers
import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.fromServer
import fyi.nnx.needle.ui.movingRow
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.ui.rememberReorder
import fyi.nnx.needle.ui.reorderRow
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.shownCover
import fyi.nnx.needle.ui.songKeys
import fyi.nnx.needle.ui.upNextLine
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val core get() = NeedleApp.instance.core

/** A song swiped out of Up next, kept a few seconds for Undo (M3E.md "Decisions"). */
private data class Removed(val at: Int, val song: Song, val stamp: Long = System.nanoTime())

/**
 * Up next (more "Up next" drawing): its name with what is in it ("12 songs · 48 minutes"),
 * Shuffle and Repeat as square toggles and Add songs; the playing song first as a tonal row with
 * its cookie; then the songs, moved by their handle, swiped away (with Undo in the list's place
 * for 5 s), held for a menu (Move up, Move down, Remove; TalkBack offers the same). The
 * computer's queue shows but is not changed from here. The first 200 are read.
 */
@Composable
fun UpNextBody(onDone: () -> Unit, modifier: Modifier = Modifier, compact: Boolean = false, showActions: Boolean = !compact) {
    val ui = LocalPlayerUi.current
    val playback = NowPlaying.rememberPlayback()
    val version = playback.value?.queueVersion ?: 0uL
    val count = playback.value?.upNext?.toInt() ?: 0
    var songs by remember { mutableStateOf<List<Song>?>(null) }
    LaunchedEffect(version) {
        withContext(Dispatchers.IO) { runCatching { Controls.upNextFirst(200) }.getOrNull() }?.let { songs = it }
    }
    var removed by remember(playback.value?.current?.id) { mutableStateOf<Removed?>(null) }
    LaunchedEffect(removed) {
        if (removed != null) {
            delay(5000)
            removed = null
        }
    }
    val list = songs.orEmpty()
    val computer = onComputer()
    // A change shows at once, before the player has taken it in and the list is read again.
    val move: (Int, Int) -> Unit = { from, to ->
        songs = songs?.toMutableList()?.apply { if (from in indices && to in indices) add(to, removeAt(from)) }
        runCatching { core.moveUpNext(from.toUInt(), to.toUInt()) }
    }
    val remove: (Int) -> Unit = { i ->
        val song = list.getOrNull(i)
        songs = songs?.toMutableList()?.apply { if (i in indices) removeAt(i) }
        runCatching { core.removeUpNext(i.toUInt()) }
        if (song != null) removed = Removed(i, song)
    }
    val undo: () -> Unit = {
        removed?.let { r ->
            removed = null
            val target = r.at.coerceIn(0, list.size)
            songs = songs?.toMutableList()?.apply { add(target, r.song) }
            NeedleApp.instance.scope.launch(Dispatchers.IO) {
                runCatching {
                    core.playNext(listOf(r.song.id))
                    if (target > 0) core.moveUpNext(0u, target.toUInt())
                }.onFailure { showMessage(it.message ?: "Could not put it back") }
            }
        }
    }
    val state = rememberLazyListState()
    if (!computer) WantCovers(state)
    val reorder = rememberReorder(list.size, state) { from, to -> move(from, to) }
    val current = playback.value?.current
    Column(modifier.fillMaxWidth().then(if (compact) Modifier else Modifier.fillMaxHeight(0.85f))) {
        if (showActions) UpNextHead(count, list, computer, compact) { onDone(); ui.adding = true }
        LazyColumn(
            // A short queue can wrap its rows when floating above the mini player.
            Modifier.fillMaxWidth(),
            state = state,
            contentPadding = PaddingValues(start = if (compact) 0.dp else 16.dp, end = if (compact) 0.dp else 16.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            if (current != null && !compact) item(key = "playing") {
                UpNextRow(
                    current,
                    Modifier.padding(bottom = 8.dp),
                    playing = true,
                    shape = RoundedCornerShape(20.dp),
                    onClick = { onDone(); ui.show() },
                ) {}
            }
            if (songs != null && list.isEmpty() && removed == null) item(key = "none") {
                Text(
                    "Nothing up next",
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(16.dp),
                )
            }
            val keys = songKeys(list)
            reorder.keys = keys
            itemsIndexed(list, key = { i, _ -> keys[i] }) { i, song ->
                // Undo, in the place the song left.
                val r = removed
                if (r != null && r.at == i) UndoRow(r.song, undo)
                // Fresh each time the queue's length changes: a key can pass to another copy of
                // the same song after one is taken out, and must not bring it swiped.
                // Lazy lists restore saveable state by row key. A restored dismissal would
                // immediately delete the same song again when Undo re-inserts its key.
                val threshold = SwipeToDismissBoxDefaults.positionalThreshold
                val dismiss = remember(list.size) {
                    SwipeToDismissBoxState(SwipeToDismissBoxValue.Settled, positionalThreshold = threshold)
                }
                LaunchedEffect(dismiss.currentValue) {
                    if (dismiss.currentValue != SwipeToDismissBoxValue.Settled && !computer) remove(i)
                }
                val shape = fyi.nnx.needle.m3e.player.rowShape(i, list.size)
                SwipeToDismissBox(
                    state = dismiss,
                    modifier = Modifier.movingRow(this, reorder).then(if (computer) Modifier else Modifier.reorderRow(reorder, i)),
                    enableDismissFromStartToEnd = !computer,
                    enableDismissFromEndToStart = !computer,
                    backgroundContent = {
                        if (dismiss.dismissDirection != SwipeToDismissBoxValue.Settled) Box(
                            Modifier.fillMaxSize().clip(shape).background(MaterialTheme.colorScheme.errorContainer).padding(horizontal = 20.dp),
                            contentAlignment = if (dismiss.dismissDirection == SwipeToDismissBoxValue.StartToEnd) Alignment.CenterStart else Alignment.CenterEnd,
                        ) { Text("Remove", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onErrorContainer) }
                    },
                ) {
                    var menu by remember { mutableStateOf(false) }
                    Box {
                        UpNextRow(
                            song,
                            Modifier.semantics {
                                if (!computer) customActions = listOfNotNull(
                                    if (i > 0) CustomAccessibilityAction("Move up") { move(i, i - 1); true } else null,
                                    if (i < list.size - 1) CustomAccessibilityAction("Move down") { move(i, i + 1); true } else null,
                                    CustomAccessibilityAction("Remove") { remove(i); true },
                                )
                            },
                            shape = shape,
                            onClick = { Controls.jump(i, song) },
                            onLongClick = if (computer) null else ({ menu = true }),
                        ) {
                            if (!computer) DragHandle(reorder, i, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        DropdownMenu(menu, { menu = false }) {
                            if (i > 0) DropdownMenuItem(text = { Text("Move up") }, onClick = { menu = false; move(i, i - 1) })
                            if (i < list.size - 1) DropdownMenuItem(text = { Text("Move down") }, onClick = { menu = false; move(i, i + 1) })
                            DropdownMenuItem(text = { Text("Remove") }, onClick = { menu = false; remove(i) })
                        }
                    }
                }
            }
            // Undo for the last song, whose place is now past the end.
            val r = removed
            if (r != null && r.at >= list.size) item(key = "undo-${r.stamp}") { UndoRow(r.song, undo) }
        }
    }
}

/** Up next's heading: its name and what is in it, then Shuffle, Repeat, and Add songs. */
@Composable
private fun ColumnScope.UpNextHead(count: Int, list: List<Song>, computer: Boolean, compact: Boolean, onAddSongs: () -> Unit) {
    val playback = NowPlaying.rememberPlayback()
    val more by NeedleApp.instance.more.collectAsState()
    val padding = if (compact) Modifier.padding(vertical = 4.dp) else Modifier.padding(start = 24.dp, end = 16.dp, bottom = 12.dp)
    Row(Modifier.fillMaxWidth().then(padding), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f)) {
            if (!compact) Text("Up next", style = MaterialTheme.typography.headlineSmall, modifier = Modifier.semantics { heading() })
            if (count > 0) Text(upNextLine(count, list), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        val stays = more.shuffleStays && !computer
        SquareToggle(
            checked = stays && playback.value?.shuffle == true,
            onCheckedChange = {
                Controls.shuffle()
                if (!stays) showMessage("Shuffled what is up next")
            },
            icon = Icons.Rounded.Shuffle,
            contentDescription = "Shuffle",
            size = 48.dp,
        )
        val repeat = playback.value?.repeat ?: RepeatMode.OFF
        SquareToggle(
            checked = repeat != RepeatMode.OFF,
            onCheckedChange = {
                Controls.setRepeat(
                    when (repeat) {
                        RepeatMode.OFF -> RepeatMode.ALL
                        RepeatMode.ALL -> RepeatMode.ONE
                        RepeatMode.ONE -> RepeatMode.OFF
                    },
                )
            },
            icon = if (repeat == RepeatMode.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
            contentDescription = when (repeat) {
                RepeatMode.OFF -> "Repeat"
                RepeatMode.ALL -> "Repeat all"
                RepeatMode.ONE -> "Repeat this song"
            },
            size = 48.dp,
        )
        if (compact) IconButton(onClick = onAddSongs) { Icon(Icons.Rounded.Add, "Add songs") }
    }
    if (!compact) FilledTonalButton(onClick = onAddSongs, modifier = Modifier.padding(start = 16.dp, bottom = 12.dp)) {
        Icon(Icons.Rounded.Add, null, Modifier.size(18.dp))
        Text("Add songs", Modifier.padding(start = 8.dp))
    }
}

/**
 * One row of Up next: the cover (the playing song's as its cookie, on a tonal row), its name
 * and artist, and at the end its handle.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun UpNextRow(
    song: Song,
    modifier: Modifier = Modifier,
    playing: Boolean = false,
    shape: androidx.compose.ui.graphics.Shape,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)? = null,
    trailing: @Composable () -> Unit,
) {
    val rows = LocalRows.current
    val inset = ((rows.height - 48.dp) / 2).coerceIn(0.dp, 8.dp)
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = rows.height)
            .clip(shape)
            .background(if (playing) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(start = 12.dp, end = 4.dp, top = inset, bottom = inset),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (playing) CookieCover(song.shownCover, Modifier.size(rows.cover))
        else CoverImage(song.shownCover, Modifier.size(rows.cover), M3Corners.Thumb)
        Column(Modifier.weight(1f)) {
            Text(
                song.shownTitle.ifEmpty { song.title },
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                color = if (playing) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurface,
            )
            Text(
                if (playing) "Playing now · ${song.artist}" else song.artist,
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                color = if (playing) MaterialTheme.colorScheme.onSecondaryContainer.copy(alpha = 0.8f) else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        SongMark(song.source ?: if (song.fromServer()) ServerSource else null)
        trailing()
    }
}

/** "Removed Song name · Undo", in the place the song left. */
@Composable
private fun UndoRow(song: Song, undo: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(MaterialTheme.colorScheme.inverseSurface)
            .padding(start = 16.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "Removed ${song.title}",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.inverseOnSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        TextButton(onClick = undo) { Text("Undo", color = MaterialTheme.colorScheme.inversePrimary) }
    }
}

/**
 * Add songs (today's player search): a search field, then each song found, which plays now when
 * tapped, or goes next or to the end by its two buttons. On the computer's player, the computer's
 * library is searched and its queue changed.
 */
@Composable
fun AddSongsSheet() {
    val ui = LocalPlayerUi.current
    val computer = onComputer()
    ToolSheetHost(onDismiss = { ui.adding = false }) {
        var query by remember { mutableStateOf("") }
        var found by remember { mutableStateOf<List<Song>>(emptyList()) }
        LaunchedEffect(query) {
            delay(250)
            found = if (query.isBlank()) emptyList() else withContext(Dispatchers.IO) {
                runCatching { if (computer) core.pcSearch(query).map { it.asSong() } else core.search(query) }.getOrDefault(emptyList())
            }
        }
        // The app snackbar is behind this modal. Keep confirmation and long-press help inside it.
        var notice by remember { mutableStateOf<String?>(null) }
        var stamp by remember { mutableStateOf(0) }
        fun report(text: String) {
            notice = text
            stamp++
        }
        LaunchedEffect(stamp) {
            if (notice != null) { delay(2800); notice = null }
        }
        fun act(song: Song, how: String) {
            val id = song.id.removePrefix(PcPrefix)
            NeedleApp.instance.scope.launch(Dispatchers.Main.immediate) {
                runCatching {
                    withContext(Dispatchers.IO) {
                        when {
                            computer && how == "now" -> core.pcPlay(listOf(id))
                            computer && how == "next" -> core.pcPlayNext(listOf(id))
                            computer -> core.pcEnqueue(listOf(id))
                            how == "now" -> core.play(listOf(id), 0u)
                            how == "next" -> core.playNext(listOf(id))
                            else -> core.enqueue(listOf(id))
                        }
                    }
                }.onSuccess {
                    report(
                        when (how) {
                            "now" -> "Playing ${song.title}"
                            "next" -> "${song.title} plays next"
                            else -> "Added ${song.title} to the queue"
                        },
                    )
                }.onFailure { report(it.message ?: "It did not work") }
            }
        }
        Column(Modifier.fillMaxWidth().fillMaxHeight(0.85f).padding(horizontal = 16.dp)) {
            Text(
                if (computer) "Add from your computer" else "Add songs",
                style = MaterialTheme.typography.headlineSmall,
                modifier = Modifier.padding(start = 8.dp, bottom = 12.dp).semantics { heading() },
            )
            TextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text("Songs, albums, artists") },
                leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null) },
                singleLine = true,
                shape = CircleShape,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                    focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                ),
                modifier = Modifier.fillMaxWidth(),
            )
            Row(
                Modifier.fillMaxWidth().padding(top = 8.dp).heightIn(min = 40.dp)
                    .background(MaterialTheme.colorScheme.secondaryContainer, RoundedCornerShape(16.dp))
                    .padding(horizontal = 12.dp, vertical = 6.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite },
                horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                val ink = MaterialTheme.colorScheme.onSecondaryContainer
                if (notice != null) {
                    Text(notice.orEmpty(), color = ink, style = MaterialTheme.typography.labelMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                } else {
                    Icon(Icons.Rounded.QueuePlayNext, null, Modifier.size(18.dp), tint = ink)
                    Text("Play next", Modifier.weight(1f), color = ink, style = MaterialTheme.typography.labelMedium)
                    Icon(Icons.AutoMirrored.Rounded.QueueMusic, null, Modifier.size(18.dp), tint = ink)
                    Text("Add to end", Modifier.weight(1f), color = ink, style = MaterialTheme.typography.labelMedium)
                }
            }
            LazyColumn(Modifier.fillMaxSize().padding(top = 8.dp).navigationBarsPadding()) {
                itemsIndexed(found, key = { i, s -> "$i-${s.id}" }) { _, song ->
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).clickable { act(song, "now") }.padding(horizontal = 8.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        CoverImage(song.shownCover, Modifier.size(48.dp), M3Corners.Thumb)
                        Column(Modifier.weight(1f)) {
                            Text(song.title, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(song.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        QueueAction("Play next", song, { report("Play next · after the current song") }, { act(song, "next") }) {
                            Icon(Icons.Rounded.QueuePlayNext, null)
                        }
                        QueueAction("Add to end", song, { report("Add to the end of Up next") }, { act(song, "end") }) {
                            Icon(Icons.AutoMirrored.Rounded.QueueMusic, null)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun QueueAction(label: String, song: Song, explain: () -> Unit, act: () -> Unit, icon: @Composable () -> Unit) {
    Box(
        Modifier.size(48.dp).clip(CircleShape)
            .combinedClickable(role = Role.Button, onClickLabel = label, onClick = act,
                onLongClickLabel = "Explain", onLongClick = explain)
            .semantics { contentDescription = "$label, ${song.title}" },
        contentAlignment = Alignment.Center,
    ) { icon() }
}
