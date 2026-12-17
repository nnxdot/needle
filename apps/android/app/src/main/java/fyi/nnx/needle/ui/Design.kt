package fyi.nnx.needle.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.IosShare
import androidx.compose.material.icons.rounded.SwapVert
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.SaveAlt
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.QueuePlayNext
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.RemoveCircleOutline
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MediumFlexibleTopAppBar
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.ui.semantics.selected
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.composed
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.runtime.collectAsState
import fyi.nnx.needle.core.Song
import kotlinx.coroutines.launch

/** The one shape for icons set in a shape (see DESIGN.md): a circle. */
@Composable
fun iconShape(): androidx.compose.ui.graphics.Shape = androidx.compose.foundation.shape.CircleShape

/** A control's name (and value) for TalkBack, where its words sit beside it, not in it. */
fun Modifier.named(name: String, value: String? = null): Modifier = semantics {
    contentDescription = name
    if (value != null) stateDescription = value
}

/**
 * The album whose page this is, if any: its menus need not offer to go to it. Told apart by its
 * key, not its title: two artists' "Greatest Hits" are two albums.
 */
val LocalAlbumHere = androidx.compose.runtime.compositionLocalOf<fyi.nnx.needle.core.Album?> { null }

/** The shape for artists: a circle, on every screen (DESIGN.md). */
@Composable
fun artistShape(): androidx.compose.ui.graphics.Shape = androidx.compose.foundation.shape.CircleShape

/**
 * Where a round artist picture is cut (A11): a wide picture to a square round its upper middle,
 * where a face is. The picture is always the artist's largest kept one, decoded at the tile's
 * own pixel size (Coil sizes it to the tile), never a small copy scaled up.
 */
val ArtistFace: Alignment = androidx.compose.ui.BiasAlignment(0f, -0.4f)

/**
 * Where a row sits in its list (see [segment]): its place, how many rows there are, and the id of
 * the song in the row under it, if any, so a row lit there takes the line between them away.
 */
@androidx.compose.runtime.Immutable
data class Place(val index: Int, val count: Int, val next: String? = null) {
    val first get() = index == 0
    val last get() = index == count - 1

    /** A row's own corners, for its touch and its tint when lit. */
    fun shape(): androidx.compose.ui.graphics.Shape = RowShape
}

/** Where song `index` of this list sits, with the song under it (see [Place]). */
fun List<fyi.nnx.needle.core.Song>.place(index: Int, count: Int = size): Place =
    Place(index, count, if (index + 1 < count) getOrNull(index + 1)?.id else null)

/** A lit row's corners (the song playing, a row chosen). */
val RowShape = RoundedCornerShape(10.dp)

/**
 * The gap between a bar of words' pill (the Library's and Search's bars, Browse's Genres |
 * Decades) and the light on its chosen word, the same all round: the light is the bar's height
 * less this above and below, and sits this far from the bar's ends, so the two pills are
 * concentric (the light's corner is the bar's less the gap) and the gap at the ends is the gap
 * at the top.
 */
val WordBarInset = 4.dp

/**
 * How high a bar of words' pill is drawn (the Library's and Search's bars, Browse's Genres |
 * Decades, the Genre map's views), in its 48 dp place to touch. One size for every bar, so they
 * all match, and no taller than its words need (FIXES-2.1.2 item 2: the bars were too tall).
 */
val WordBarHeight = 36.dp

/** The gap between chips, across and between their rows (see [ChipFlow]). */
val ChipGap = 8.dp

/**
 * Chips laid out at the size they are drawn. Material keeps a 48 dp box round each 32 dp chip, so
 * a row of chips took 48 dp and rows of them stood 24 dp apart (FIXES-2.1.2 item 2). Inside this,
 * a chip takes its own 32 dp. It is still 48 dp to touch: Compose widens a small control's touch
 * area to 48 dp by itself, and where two meet the nearer one takes the touch.
 */
@Composable
fun TightChips(content: @Composable () -> Unit) = androidx.compose.runtime.CompositionLocalProvider(
    androidx.compose.material3.LocalMinimumInteractiveComponentSize provides androidx.compose.ui.unit.Dp.Unspecified,
    content = content,
)

/**
 * Chips in lines ([TightChips]), [ChipGap] apart each way: the Genre map's More genres, History's
 * views and spans, and the like. 8 dp above and below hold the first and last lines' touch.
 */
@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun ChipFlow(modifier: Modifier = Modifier, content: @Composable androidx.compose.foundation.layout.FlowRowScope.() -> Unit) = TightChips {
    androidx.compose.foundation.layout.FlowRow(
        modifier.padding(vertical = ChipGap),
        horizontalArrangement = Arrangement.spacedBy(ChipGap),
        verticalArrangement = Arrangement.spacedBy(ChipGap),
        content = content,
    )
}

/**
 * Room under what floats at the foot, above Android's own bar: the dock, the floating player,
 * and the full player's bar of buttons, so they all end at one height. The dock floats as far
 * from the foot as from the sides.
 */
val FootGap = 10.dp

/**
 * One row of a plain list, as on the Mac: no filled group, a soft line under every row but the
 * last, starting where the row's words do (`lineStart`, from the row's own edge). A row lit
 * (playing, chosen) takes a soft tint with small corners; its ripple keeps them.
 */
fun Modifier.segment(
    place: Place,
    color: Color,
    inset: androidx.compose.ui.unit.Dp = 8.dp,
    lineStart: androidx.compose.ui.unit.Dp = 72.dp,
    /** The row under this one is lit: no line between them. */
    nextLit: Boolean = false,
): Modifier = this
    .padding(horizontal = inset)
    // A lit row's rounded tint has no line along its top or foot: a straight line would cut
    // across its corners.
    .then(if (place.last || nextLit || color.alpha > 0f) Modifier else Modifier.softLine(lineStart))
    .clip(RowShape)
    .then(if (color.alpha > 0f) Modifier.background(color) else Modifier)

/** A soft line along a row's foot, from `start` to its end: the only lines between rows. */
fun Modifier.softLine(start: androidx.compose.ui.unit.Dp = 0.dp, end: androidx.compose.ui.unit.Dp = 0.dp): Modifier = composed {
    val line = MaterialTheme.colorScheme.outlineVariant
    drawBehind {
        val y = size.height - 0.5.dp.toPx()
        val from = if (layoutDirection == androidx.compose.ui.unit.LayoutDirection.Ltr) start.toPx() else end.toPx()
        val to = size.width - if (layoutDirection == androidx.compose.ui.unit.LayoutDirection.Ltr) end.toPx() else start.toPx()
        drawLine(line, androidx.compose.ui.geometry.Offset(from, y), androidx.compose.ui.geometry.Offset(to, y), 1.dp.toPx() / 2f)
    }
}

/** No filled groups in the Needle look: rows sit on the page itself. */
@Composable
fun groupColor(): Color = Color.Transparent

/**
 * How far a page's list has run up under its top (0 at its top, 1 a little way in), for a page
 * whose list sits under a part of its own that stays (`Page(pinned = true)`): see [pinnedFade].
 */
val LocalPageUnder = androidx.compose.runtime.staticCompositionLocalOf<() -> Float> { { 0f } }

/**
 * The top of a list that runs under a pinned part of its page (Search's field and kinds, the
 * Library's bar of words): once it has scrolled, what goes up fades out into the page over its
 * first 20 dp, edge to edge, rather than being cut at a hard line under the pinned part.
 */
fun Modifier.pinnedFade(): Modifier = composed { topFade(LocalPageUnder.current) }

/**
 * The same for a list under a part of a page with no [Page] round it (History under its
 * Listens | Numbers chips): it fades as far as the list has scrolled, in its first 20 dp.
 */
fun Modifier.listTopFade(state: androidx.compose.foundation.lazy.LazyListState): Modifier = composed {
    val reach = with(androidx.compose.ui.platform.LocalDensity.current) { 20.dp.toPx() }
    topFade { if (state.firstVisibleItemIndex > 0) 1f else state.firstVisibleItemScrollOffset / reach }
}

/**
 * The fade of [pinnedFade] and [listTopFade]: `under` is how far the list has run under (0 to 1),
 * read only as it is drawn, so scrolling does not compose the page again.
 */
fun Modifier.topFade(under: () -> Float): Modifier = composed {
    // The Material style: the list goes under the pinned part plainly (material/Style.kt).
    if (materialStyle()) return@composed this
    this
        .graphicsLayer { compositingStrategy = androidx.compose.ui.graphics.CompositingStrategy.Offscreen }
        .drawWithContent {
            drawContent()
            val a = under().coerceIn(0f, 1f)
            if (a > 0f) {
                val h = 20.dp.toPx()
                drawRect(
                    androidx.compose.ui.graphics.Brush.verticalGradient(
                        0f to Color.Black.copy(alpha = 1f - a),
                        0.5f to Color.Black.copy(alpha = 1f - a * 0.4f),
                        1f to Color.Black,
                        startY = 0f,
                        endY = h,
                    ),
                    size = androidx.compose.ui.geometry.Size(size.width, h),
                    blendMode = androidx.compose.ui.graphics.BlendMode.DstIn,
                )
            }
        }
}

/**
 * A page: its bold title shrinks into a bar as the content scrolls, on the page's own colour.
 * `content` gets the padding and the scroll to hand to its list. `pinned`: the page keeps a part
 * of its own at the top (a field, a bar of words) over its list: no fade under the title bar,
 * which would lie on that part; the list fades under it instead ([pinnedFade]).
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Page(
    title: String,
    subtitle: String? = null,
    actions: @Composable RowScope.() -> Unit = {},
    navigation: @Composable () -> Unit = {},
    pinned: Boolean = false,
    hideHeading: Boolean = false,
    content: @Composable (padding: PaddingValues, scroll: Modifier) -> Unit,
) {
    val behavior = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        contentWindowInsets = WindowInsets(0),
        topBar = {
            if (!hideHeading) MediumFlexibleTopAppBar(
                // One bold title (DESIGN.md), the page's only large words.
                title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.Bold) },
                navigationIcon = { if (LocalCanGoBack.current) BackButton() else navigation() },
                subtitle = subtitle?.let { { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant) } },
                actions = actions,
                scrollBehavior = behavior,
                // The app's frame already keeps clear of the status bar.
                windowInsets = WindowInsets(0),
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.background,
                    // No band once scrolled: one quiet background, no lines between the parts.
                    // The Material style: Material's raised bar once scrolled, and no fade.
                    scrolledContainerColor = if (materialStyle()) materialScrolledBar() else MaterialTheme.colorScheme.background,
                ),
            )
        },
    ) { padding ->
        val under = remember(behavior) { { behavior.state.overlappedFraction } }
        androidx.compose.runtime.CompositionLocalProvider(LocalPageUnder provides under) {
            content(padding, Modifier.nestedScroll(behavior.nestedScrollConnection))
        }
        if (pinned || materialStyle()) return@Scaffold
        // Once the list runs under the bar, it fades into it rather than stopping at a hard line
        // (the soft scroll edge, as under the status bar: Root.kt). Read only as it is drawn, so
        // scrolling does not compose the page again.
        val page = MaterialTheme.colorScheme.background
        androidx.compose.foundation.layout.Box(
            Modifier
                .padding(top = padding.calculateTopPadding())
                .fillMaxWidth()
                .height(18.dp)
                .drawBehind {
                    val under = behavior.state.overlappedFraction.coerceIn(0f, 1f)
                    if (under > 0f) drawRect(androidx.compose.ui.graphics.Brush.verticalGradient(listOf(page.copy(alpha = under), page.copy(alpha = 0f))))
                },
        )
    }
}

/**
 * A song's menu, as a sheet from the bottom: the song and its stars at the top, then its
 * actions in rounded groups with gaps between them (Material 3 Expressive menus).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SongSheet(song: Song, open: ((Route) -> Unit)?, remove: (() -> Unit)?, onDismiss: () -> Unit) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    // Once only: rows still take taps while the sheet slides away.
    var acted by remember { mutableStateOf(false) }
    // Done at once while the sheet slides away (Play next, Go to album, …); only what opens
    // another sheet ([then]) waits until this one has gone.
    fun act(then: Boolean = false, work: () -> Unit) {
        if (acted) return
        acted = true
        if (!then) work()
        scope.launch { state.hide() }.invokeOnCompletion { onDismiss(); if (then) work() }
    }
    GlassSheet(onDismissRequest = onDismiss, sheetState = state, art = song.shownCover) {
        // Scrolled where it is taller than the screen (a phone on its side, a TV, large text).
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(horizontal = 16.dp).padding(bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.padding(horizontal = 4.dp)) {
                Cover(song.shownCover, Modifier.size(56.dp), SmallCoverShape)
                Column(Modifier.weight(1f)) {
                    Text(song.title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(song.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            // A source's song that is not in the library has the source's menu.
            // Also the playing song or a queued one from a source that is not a library row.
            val video = SourceVideoRows.of(song.id)
            val fromSource = if (video != null) null else if (song.isSourceRow()) SourceSongs.of(song.id) else if (rememberNotInLibrary(song)) song.asCatalogueSong() else null
            // A source's video row (a playlist's): play it, or add it to a playlist.
            if (video != null) SourceVideoMenuRows(video) { then, work -> act(then, work) }
            else if (fromSource != null) SourceSongMenuRows(fromSource, open) { then, work -> act(then, work) }
            else SongMenuRows(song, open, remove) { then, work -> act(then, work) }
        }
    }
}

/**
 * A song's menu below its name: its stars, then its actions in groups, in the song's own sheet.
 * (The big player's More sheet has its own order, from the same parts: [SongStars],
 * [startRadioFrom], [SongFileRows], [songCommands].) `act(then, work)`: see [SongSheet].
 */
@Composable
fun ColumnScope.SongMenuRows(song: Song, open: ((Route) -> Unit)?, remove: (() -> Unit)?, onAct: (Boolean, () -> Unit) -> Unit) {
    fun act(then: Boolean = false, work: () -> Unit) = onAct(then, work)
    SongStars(song, Modifier.fillMaxWidth())
    MenuGroup {
        MenuRow(Icons.Rounded.QueuePlayNext, "Play next") { act { addToQueue(next = true) { listOf(song.id) } } }
        MenuRow(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { addToQueue(next = false) { listOf(song.id) } } }
        MenuRow(Icons.Rounded.Radio, "Start radio") { act { startRadioFrom(song) } }
    }
    MenuGroup {
        MenuRow(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") { act(then = true) { Ui.sheet.value = Sheet.AddToPlaylist(listOf(song.id)) } }
        if (remove != null) MenuRow(Icons.Rounded.RemoveCircleOutline, "Remove from this playlist") { act(work = remove) }
        MenuRow(Icons.Rounded.CheckCircle, "Select") { act { Selection.start(song) } }
    }
    MenuGroup {
        SongFileRows(song, onAct) { icon, label, click -> MenuRow(icon, label, onClick = click) }
    }
    if (open != null) {
        MenuGroup {
            if (LocalAlbumHere.current?.title != song.album) MenuRow(Icons.Rounded.Album, "Go to album") { act { open(Route.AlbumOf(song.album, song.id)) } }
            MenuRow(Icons.Rounded.Person, "Go to artist") { act { open(Route.Artist(song.artist)) } }
            MenuRow(LyricsIcon, "Time the lyrics") { act { open(Route.Timing(song.id)) } }
        }
    }
    // The song playing: how it plays, and when the music stops.
    val playingNow = NeedleApp.instance.playback.collectAsState().value?.current?.id == song.id
    if (playingNow && !song.onComputer()) {
        MenuGroup {
            MenuRow(Icons.Rounded.Speed, "Speed and pitch") { act(then = true) { Ui.sheet.value = Sheet.SpeedPitch } }
            MenuRow(Icons.Rounded.Bedtime, "Sleep timer") { act(then = true) { Ui.sheet.value = Sheet.SleepTimer } }
        }
    }
    // Commands from plugins that act on songs.
    val commands = songCommands()
    if (commands.isNotEmpty()) {
        MenuGroup {
            commands.forEach { (plugin, command) ->
                MenuRow(Icons.Rounded.Extension, command.title) { act(then = true) { core.runPluginCommand(plugin, command.id, listOf(song.id)) } }
            }
        }
    }
}

/**
 * A song's five stars, in the accent where set: a tap sets them, a tap on the same one clears
 * them. `size`: the star's own; each keeps an icon button's room to tap.
 */
@Composable
fun SongStars(song: Song, modifier: Modifier = Modifier, size: androidx.compose.ui.unit.Dp = 30.dp, arrangement: Arrangement.Horizontal = Arrangement.Center) {
    val haptics = rememberHaptics()
    var stars by remember(song.id) { mutableIntStateOf(song.rating.toInt()) }
    // The library's own count, read off the main thread.
    androidx.compose.runtime.LaunchedEffect(song.id) {
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { core.rating(song.id).toInt() }.getOrNull() }?.let { stars = it }
    }
    Row(modifier, horizontalArrangement = arrangement) {
        (1..5).forEach { n ->
            IconButton(modifier = Modifier.semantics { selected = n == stars }, onClick = {
                haptics(false)
                val want = if (stars == n) 0 else n
                // The stars change at once; a write that fails puts them back.
                val was = stars
                stars = want
                libraryWrite({ core.rate(song.id, want.toUByte()) }, { stars = was; showMessage("Could not rate it: ${it.message}") }) {
                    showMessage(if (want == 0) "Stars taken off" else "Rated ${"★".repeat(want)}")
                }
            }) {
                Icon(
                    if (n <= stars) Icons.Rounded.Star else Icons.Rounded.StarBorder,
                    contentDescription = if (n == 1) "1 star" else "$n stars",
                    tint = if (n <= stars) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(size),
                )
            }
        }
    }
}

/** Starts the radio from a song (a song's menu, the player's More). */
fun startRadioFrom(song: Song) {
    showMessage("Starting radio from ${song.title}…")
    NeedleApp.instance.scope.launch { runCatching { core.startRadio(song.id) }.onSuccess { startedFrom.value = null }.onFailure { showMessage(it.message ?: "Could not start the radio") } }
}

/**
 * The rows about a song's file, as `row(icon, words, onClick)`: for a server's song, Keep on this
 * phone (or Stop keeping) and Save to my music; for the phone's own, Edit tags.
 * `act(then, work)`: see [SongSheet].
 */
@Composable
fun SongFileRows(song: Song, act: (Boolean, () -> Unit) -> Unit, fromPlayer: Boolean = false, row: @Composable (ImageVector, String, () -> Unit) -> Unit) {
    if (song.fromServer()) {
        val kept by androidx.compose.runtime.produceState<Boolean?>(null, song.id) {
            value = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { core.isKept(song.id) }.getOrDefault(false) }
        }
        // A stream-only source's song may not be kept or saved: the core says so, and the rows
        // are not offered (none of Needle's own rule).
        val (keep, save) = keepAndSave(song.id) ?: (false to false)
        kept?.let { k ->
            fileRows(keep, save, k).forEach { label ->
                if (label == "Save to my music") row(Icons.Rounded.SaveAlt, label) { act(false) { saveToMusic(listOf(song.id)) } }
                else row(Icons.Rounded.DownloadForOffline, label) { act(false) { keepOffline(listOf(song.id), !k) } }
            }
        }
    } else if (filesChangeable) {
        // The player puts this beside playback tools. A stray tap should keep the menu open.
        var confirming by remember(song.id) { mutableStateOf(false) }
        fun edit() = act(true) { Ui.sheet.value = Sheet.EditTags(listOf(song.id)) }
        row(Icons.Rounded.Edit, "Edit tags") { if (fromPlayer) confirming = true else edit() }
        if (confirming) androidx.compose.material3.AlertDialog(
            onDismissRequest = { confirming = false },
            title = { Text("Edit tags?") },
            text = { Text(song.title.ifBlank { "Unknown song" } + " · " + song.artist.ifBlank { "Unknown artist" }) },
            dismissButton = {
                androidx.compose.material3.TextButton(onClick = { confirming = false }) { Text("Cancel") }
            },
            confirmButton = {
                androidx.compose.material3.TextButton(onClick = { confirming = false; edit() }) { Text("Open editor") }
            },
        )
    }
}

/** The commands of the plugins turned on that act on songs, as (plugin, command), read off the main thread. */
@Composable
fun songCommands(): List<Pair<String, fyi.nnx.needle.core.PluginCommand>> {
    val commands by androidx.compose.runtime.produceState(emptyList<Pair<String, fyi.nnx.needle.core.PluginCommand>>()) {
        value = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            runCatching { core.plugins() }.getOrDefault(emptyList()).filter { it.enabled }
                .flatMap { p -> p.commands.filter { it.forSongs }.map { p.id to it } }
        }
    }
    return commands
}

/** Menu rows on the sheet itself; a soft line sets each group off from the one above. */
@Composable
fun MenuGroup(content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        androidx.compose.material3.HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant, modifier = Modifier.padding(horizontal = 8.dp))
        Column(Modifier.fillMaxWidth().padding(vertical = 4.dp), content = content)
    }
}

@Composable
fun MenuRow(icon: ImageVector, label: String, tint: Color = MaterialTheme.colorScheme.onSurface, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = LocalRows.current.height - 8.dp).clip(RowShape).clickable(role = androidx.compose.ui.semantics.Role.Button, onClick = onClick).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(label, style = MaterialTheme.typography.bodyLarge, color = tint)
    }
}

/** An icon set in the one icon shape, for tiles and empty states. */
@Composable
fun ShapedIcon(
    icon: ImageVector,
    size: Int = 48,
    container: Color = MaterialTheme.colorScheme.primaryContainer,
    content: Color = MaterialTheme.colorScheme.onPrimaryContainer,
) {
    androidx.compose.foundation.layout.Box(
        Modifier.size(size.dp).clip(iconShape()).background(container),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, contentDescription = null, tint = content, modifier = Modifier.size((size * 0.46).dp)) }
}

/**
 * A sheet from the bottom in the song menu's style: a cover and a name at the top, then groups
 * of actions. `act` closes the sheet, then does the work.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ActionSheet(
    art: String?,
    title: String,
    sub: String?,
    onDismiss: () -> Unit,
    content: @Composable ColumnScope.(act: SheetAct) -> Unit,
) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    // Once only: rows still take taps while the sheet slides away.
    var acted by remember { mutableStateOf(false) }
    val act = SheetAct { after, work ->
        if (!acted) {
            acted = true
            if (!after) work()
            scope.launch { state.hide() }.invokeOnCompletion { onDismiss(); if (after) work() }
        }
    }
    GlassSheet(onDismissRequest = onDismiss, sheetState = state, art = art) {
        // Scrolled where it is taller than the screen (a phone on its side, a TV, large text).
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(horizontal = 16.dp).padding(bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.padding(horizontal = 4.dp, vertical = 4.dp)) {
                Cover(art, Modifier.size(56.dp), SmallCoverShape)
                Column(Modifier.weight(1f)) {
                    Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (sub != null) Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            content(act)
        }
    }
}

/**
 * A sheet's action. `act { }` is done at once while the sheet slides away (Play next, Go to
 * album, …); `act.after { }` waits until the sheet has gone, for what opens another sheet or
 * window, which this one's closing would otherwise close or cover.
 */
class SheetAct(private val run: (after: Boolean, work: () -> Unit) -> Unit) {
    operator fun invoke(work: () -> Unit) = run(false, work)
    fun after(work: () -> Unit) = run(true, work)
}

/** An album's menu: from a long press on its cover, or the More button on its page. */
@Composable
fun AlbumSheet(album: fyi.nnx.needle.core.Album, open: ((Route) -> Unit)?, onDismiss: () -> Unit) {
    fun ids() = runCatching { core.albumSongs(album.key).map { it.id } }.getOrDefault(emptyList())
    // The album's songs found off the main thread, then used on it.
    fun withIds(then: (List<String>) -> Unit) {
        NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.Main) {
            then(kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { ids() })
        }
    }
    fun start(list: List<String>) {
        if (list.isEmpty()) return
        playSongs(list)
    }
    ActionSheet(album.artwork, album.title.ifBlank { "Unknown album" }, album.artist, onDismiss) { act ->
        MenuGroup {
            MenuRow(Icons.Rounded.PlayArrow, "Play") { act { withIds { start(it) } } }
            MenuRow(Icons.Rounded.Shuffle, "Shuffle") { act { withIds { start(it.shuffled()) } } }
        }
        MenuGroup {
            MenuRow(Icons.Rounded.QueuePlayNext, "Play next") { act { addToQueue(next = true) { ids() } } }
            MenuRow(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { addToQueue(next = false) { ids() } } }
            MenuRow(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") { act.after { withIds { Ui.sheet.value = Sheet.AddToPlaylist(it) } } }
        }
        if (open != null) {
            MenuGroup {
                if (LocalAlbumHere.current?.key != album.key) MenuRow(Icons.Rounded.Album, "Go to album") { act { open(Route.AlbumPage(album)) } }
                MenuRow(Icons.Rounded.Person, "Go to artist") { act { open(Route.Artist(album.artist)) } }
            }
        }
    }
}

/** A playlist's menu, from the More button on its page. */
@Composable
fun PlaylistSheet(
    detail: fyi.nnx.needle.core.PlaylistDetail,
    art: String?,
    onDelete: () -> Unit,
    onPicture: () -> Unit = {},
    onCovers: () -> Unit = {},
    onExport: () -> Unit = {},
    onArrange: (() -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    val ids = detail.songs.map { it.id }
    val kind = if (detail.rule != null) "Smart playlist" else count(ids.size, "song")
    ActionSheet(art, detail.name, if (detail.readOnly) "Read-only on the server · $kind" else kind, onDismiss) { act ->
        // By the core: a waiting account playlist is read first (its songs are not here yet).
        if (ids.isNotEmpty() || detail.server) {
            MenuGroup {
                MenuRow(Icons.Rounded.QueuePlayNext, "Play next") { act { queuePlaylist(detail.id, next = true) } }
                MenuRow(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") { act { queuePlaylist(detail.id, next = false) } }
            }
        }
        // One the server lets you only read keeps its name and songs: no Edit, order, or Delete.
        if (!detail.readOnly && (detail.canRename || onArrange != null)) MenuGroup {
            if (detail.canRename) MenuRow(Icons.Rounded.Edit, "Edit") { act.after { Ui.sheet.value = Sheet.EditPlaylist(detail.id) } }
            if (onArrange != null) MenuRow(Icons.Rounded.SwapVert, "Put in order") { act(onArrange) }
        }
        MenuGroup {
            MenuRow(Icons.Rounded.Image, "Choose a picture") { act(onPicture) }
            MenuRow(Icons.Rounded.GridView, "Use its songs' covers") { act(onCovers) }
            MenuRow(Icons.Rounded.IosShare, "Export as a playlist file") { act(onExport) }
        }
        if (!detail.readOnly && detail.canDelete) MenuGroup {
            MenuRow(Icons.Rounded.Delete, "Delete playlist", tint = MaterialTheme.colorScheme.error) { act(onDelete) }
        }
    }
}

/** Leave the search field and results in place when a landscape keyboard takes most of the window. */
@Composable
internal fun compactSearchInput(): Boolean {
    val density = androidx.compose.ui.platform.LocalDensity.current
    val keyboard = WindowInsets.ime.getBottom(density)
    val height = androidx.compose.ui.platform.LocalConfiguration.current.screenHeightDp.dp
    return keyboard > 0 && height - with(density) { keyboard.toDp() } < 280.dp
}
