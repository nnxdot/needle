package fyi.nnx.needle.ui

import androidx.compose.runtime.mutableIntStateOf
import kotlinx.coroutines.flow.distinctUntilChanged

import androidx.compose.foundation.background
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.runtime.derivedStateOf
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Contrast
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.foundation.border
import androidx.compose.material3.ButtonShapes
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.carousel.HorizontalMultiBrowseCarousel
import androidx.compose.material3.carousel.rememberCarouselState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.combinedClickable
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.Modifier
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.coerceIn
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.Song
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private fun play(songs: List<Song>, start: Int = 0) = playSongs(songs.map { it.id }, start)

@Composable
private fun playingId(): String? = playingSongId()

// ---------- Shared: album, playlist, and artist pages

/**
 * An album, playlist, or artist page: all of it in the cover's colours, the page running up
 * under the status bar. A bar with the name fades in once the top has scrolled away.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun DetailFrame(art: String?, title: String, scrolled: () -> Float, menu: (() -> Unit)?, content: @Composable () -> Unit) {
    val app by NeedleApp.instance.app.collectAsState()
    CoverTheme(if (app.coverColors) art else null) {
        Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
            content()
            DetailTopBar(title, scrolled, menu)
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun DetailTopBar(title: String, scrolled: () -> Float, menu: (() -> Unit)?) {
    // The header folds into the bar: as the big title scrolls away, the bar fills and its
    // title rises into place with the scroll (Reduce motion: a plain fade at one point).
    val density = androidx.compose.ui.platform.LocalDensity.current
    val start = with(density) { 240.dp.toPx() }
    val span = with(density) { 110.dp.toPx() }
    val rise = with(density) { 14.dp.toPx() }
    val reduce = reduceMotion()
    val solid by remember { derivedStateOf { scrolled() > start + span } }
    val faded = animateFloatAsState(if (solid) 1f else 0f, tween(220), label = "bar")
    val folded = remember { derivedStateOf { ((scrolled() - start) / span).coerceIn(0f, 1f) } }
    val fillState = if (reduce) faded else folded
    val back = androidx.activity.compose.LocalOnBackPressedDispatcherOwner.current
    val scheme = MaterialTheme.colorScheme
    // Glass: the bar is the page's own colour (no band), and the rows going up under it
    // fade into it over 18 dp rather than stop at a hard line (as under a Page's title
    // bar). The Material style: its raised bar, plainly.
    val glassLook = !materialStyle()
    val barColor = if (glassLook) scheme.background else scheme.surfaceContainer
    if (glassLook) {
        val fadeBrush = remember(barColor) { Brush.verticalGradient(listOf(barColor, barColor.copy(alpha = 0f))) }
        Box(
            Modifier
                .statusBarsPadding()
                .padding(top = 56.dp)
                .fillMaxWidth()
                .height(18.dp)
                .drawBehind {
                    val f = fillState.value
                    if (f > 0f) drawRect(fadeBrush, alpha = f)
                },
        )
    }
    Row(
        Modifier
            .fillMaxWidth()
            .drawBehind {
                val f = fillState.value
                if (f > 0f) drawRect(barColor, alpha = f)
            }
            .statusBarsPadding()
            .height(56.dp)
            .padding(horizontal = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Over the cover, the buttons sit on soft circles so they always read.
        // Quantized to 5% steps so button colors do not recompose on every single scroll pixel.
        val buttonStep by remember(fillState) { derivedStateOf { (kotlin.math.round(fillState.value * 20f) / 20f) } }
        val round = IconButtonDefaults.filledTonalIconButtonColors(
            containerColor = scheme.surfaceContainerHighest.copy(alpha = 0.55f * (1f - buttonStep)),
            contentColor = scheme.onSurface,
        )
        FilledTonalIconButton(onClick = { back?.onBackPressedDispatcher?.onBackPressed() }, colors = round, shapes = IconButtonDefaults.shapes()) {
            Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Back")
        }
        Text(
            title,
            style = MaterialTheme.typography.titleLarge,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(horizontal = 8.dp).graphicsLayer {
                val f = fillState.value
                alpha = f
                translationY = if (reduce) 0f else (1f - f) * rise
            },
        )
        if (menu != null) {
            FilledTonalIconButton(onClick = menu, colors = round, shapes = IconButtonDefaults.shapes()) {
                Icon(Icons.Rounded.MoreVert, contentDescription = "More")
            }
        }
    }
}

/**
 * The top of an album or playlist page: the cover drifting on its own blurred self, then the
 * name large and narrow. As the page scrolls, the cover moves slower than the page and shrinks
 * back, and the name grows narrower.
 */
@Composable
fun DetailHeader(
    art: String?,
    title: String,
    sub: String?,
    meta: List<String>,
    scrolled: () -> Float,
    onSub: (() -> Unit)? = null,
    key: String? = null,
    mosaic: List<String> = emptyList(),
    /** The page's buttons, beside the cover on a tablet (on a phone they follow the header). */
    buttons: (@Composable () -> Unit)? = null,
    /** A song of the album, whose moving cover moves over the still one (an album's page). */
    moving: Song? = null,
    /** Where it is from (a source's mark before the facts); none for the phone's own. */
    source: fyi.nnx.needle.core.SongSource? = null,
) {
    val density = androidx.compose.ui.platform.LocalDensity.current
    val squeeze by remember { derivedStateOf { (scrolled() / with(density) { 260.dp.toPx() }).coerceIn(0f, 1f) } }
    if (isWide()) {
        WideDetailHeader(art, title, sub, meta, squeeze, onSub, key, mosaic, buttons, moving, source)
        return
    }
    Box(Modifier.fillMaxWidth()) {
        CoverBackdrop(art, Modifier.matchParentSize())
        Column(
            Modifier.fillMaxWidth().statusBarsPadding().padding(top = 56.dp, start = Edge, end = Edge, bottom = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            HeaderCover(
                mosaic,
                art,
                moving,
                Modifier
                    .fillMaxWidth(0.72f)
                    .aspectRatio(1f)
                    .graphicsLayer {
                        // Shrinks toward its top and fades, so it leaves ahead of the name.
                        val s = scrolled().coerceAtMost(2000f)
                        val k = (1f - s / 1600f).coerceAtLeast(0.6f)
                        transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0.5f, 0f)
                        scaleX = k
                        scaleY = k
                        alpha = 1f - (s / 900f).coerceIn(0f, 1f)
                    }
                    .then(if (key != null) Modifier.sharedCover(key) else Modifier)
                    .shadow(28.dp, CoverShape, ambientColor = Color.Black, spotColor = Color.Black),
                seed = title,
            )
            // As it narrows with the scroll it keeps the lines it had, so the rows under the finger
            // do not jump when a long name goes from two lines to one.
            var lines by remember(title) { mutableIntStateOf(1) }
            Text(
                title,
                style = MaterialTheme.typography.displaySmall.copy(fontFamily = titleFamily(0.3f + squeeze * 0.7f)),
                textAlign = TextAlign.Center,
                minLines = lines,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                onTextLayout = { if (it.lineCount > lines) lines = it.lineCount },
                modifier = Modifier.padding(top = 24.dp).semantics { heading() },
            )
            if (sub != null) {
                Text(
                    sub,
                    style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.primary,
                    textAlign = TextAlign.Center,
                    // A full finger's height to tap, and a button to TalkBack.
                    modifier = Modifier
                        .then(if (onSub != null) Modifier.heightIn(min = 48.dp) else Modifier.padding(top = 2.dp))
                        // Rounded, not a circle: a description of three lines keeps its corners.
                        .clip(RoundedCornerShape(24.dp))
                        .then(if (onSub != null) Modifier.clickable(role = androidx.compose.ui.semantics.Role.Button, onClick = onSub) else Modifier)
                        .wrapContentHeight()
                        .padding(horizontal = 10.dp, vertical = 4.dp),
                )
            }
            if (meta.isNotEmpty()) MetaLine(meta, Modifier.padding(top = 6.dp), source)
        }
    }
}

/**
 * A page's big cover; on an album's page, its moving cover over it (Settings › Appearance ›
 * Moving covers, not with Reduce motion; the same rules as the player's), the still one
 * showing until the moving one is ready.
 */
@Composable
private fun HeaderCover(mosaic: List<String>, art: String?, moving: Song?, modifier: Modifier, seed: String) {
    val app by NeedleApp.instance.app.collectAsState()
    Box(modifier) {
        Mosaic(mosaic, art, Modifier.matchParentSize(), seed = seed)
        moving?.let { song ->
            movingCover(song, app.animatedCovers && !reduceMotion())?.let { path ->
                MovingCover(path, shade = null, modifier = Modifier.matchParentSize().clip(CoverShape))
            }
        }
    }
}

/**
 * The top of an album or playlist page on a tablet, as Apple Music shows it there: the cover at
 * the left, and the name, the facts, and the buttons beside it, rather than a cover the width of
 * the screen.
 */
@Composable
private fun WideDetailHeader(
    art: String?,
    title: String,
    sub: String?,
    meta: List<String>,
    squeeze: Float,
    onSub: (() -> Unit)?,
    key: String?,
    mosaic: List<String>,
    buttons: (@Composable () -> Unit)?,
    moving: Song?,
    source: fyi.nnx.needle.core.SongSource?,
) {
    val cover = (LocalPageWidth.current * 0.28f).coerceIn(200.dp, 320.dp)
    Box(Modifier.fillMaxWidth()) {
        CoverBackdrop(art, Modifier.matchParentSize())
        Row(
            Modifier.fillMaxWidth().statusBarsPadding().padding(top = 64.dp, start = Edge + 8.dp, end = Edge, bottom = 8.dp),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(32.dp),
        ) {
            HeaderCover(
                mosaic,
                art,
                moving,
                Modifier
                    .size(cover)
                    .then(if (key != null) Modifier.sharedCover(key) else Modifier)
                    .shadow(28.dp, CoverShape, ambientColor = Color.Black, spotColor = Color.Black),
                seed = title,
            )
            Column(Modifier.weight(1f)) {
                // Keeps the lines it had as it narrows (see DetailHeader).
                var lines by remember(title) { mutableIntStateOf(1) }
                Text(
                    title,
                    style = MaterialTheme.typography.displayMedium.copy(fontFamily = titleFamily(0.3f + squeeze * 0.7f)),
                    minLines = lines,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    onTextLayout = { if (it.lineCount > lines) lines = it.lineCount },
                    modifier = Modifier.semantics { heading() },
                )
                if (sub != null) {
                    Text(
                        sub,
                        style = MaterialTheme.typography.titleLarge,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier
                            .then(if (onSub != null) Modifier.heightIn(min = 48.dp) else Modifier.padding(top = 4.dp))
                            .offset(x = (-10).dp)
                            .clip(RoundedCornerShape(24.dp))
                            .then(if (onSub != null) Modifier.clickable(role = androidx.compose.ui.semantics.Role.Button, onClick = onSub) else Modifier)
                            .wrapContentHeight()
                            .padding(horizontal = 10.dp, vertical = 4.dp),
                    )
                }
                if (meta.isNotEmpty()) MetaLine(meta, Modifier.padding(top = 6.dp), source)
                buttons?.invoke()
            }
        }
    }
}

/** Small facts in a row: "Album · 2026 · 16 min". */
@Composable
fun MetaLine(parts: List<String>, modifier: Modifier = Modifier, source: fyi.nnx.needle.core.SongSource? = null) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        // Where it is from, as the songs' rows show it (Settings › Mark where songs are from).
        if (source != null && marksOn()) SourceMark(source, 16.dp)
        parts.forEachIndexed { i, part ->
            if (i > 0) Box(Modifier.size(3.dp).clip(CircleShape).background(MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f)))
            Text(part, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/**
 * The page's buttons, calm as on the Mac: a filled Play pill in the page's colour, a glass
 * Shuffle pill beside it, and the page's own button (if any) as a round glass button.
 */
@Composable
fun PlayRow(songs: List<Song>, inline: Boolean = false, onPlay: ((shuffle: Boolean) -> Unit)? = null, side: (@Composable () -> Unit)? = null) {
    val haptics = rememberHaptics()
    Row(
        // Inline: under the name beside a tablet's cover, from its left edge.
        if (inline) Modifier.padding(top = 20.dp) else Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 16.dp),
        horizontalArrangement = if (inline) Arrangement.spacedBy(12.dp) else Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // A source's page plays its songs from the source (onPlay); the library's, its rows.
        PlayPill(Modifier.weight(1f, fill = false).firstFocus()) { haptics(false); onPlay?.invoke(false) ?: play(songs) }
        ShufflePill(Modifier.weight(1f, fill = false)) { haptics(false); onPlay?.invoke(true) ?: play(songs.shuffled()) }
        side?.invoke()
    }
}

/**
 * A song list's header beside the side bar: one row, with the title and its count at the left,
 * in line with the covers, and Play and Shuffle at the right end, in line with the rows' edge.
 * It stays while the list scrolls. Where the bar leaves a narrow page, round buttons leave the
 * title its room. Phones keep [Page] and [PlayRow].
 */
@Composable
fun ListHeader(title: String, subtitle: String?, songs: List<Song>) {
    val haptics = rememberHaptics()
    val back = LocalCanGoBack.current
    Row(
        Modifier.fillMaxWidth().heightIn(min = 72.dp).padding(start = if (back) 6.dp else 22.dp, end = 8.dp, top = 4.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (back) BackButton(Modifier.padding(end = 4.dp))
        Column(Modifier.weight(1f)) {
            Text(
                title,
                style = MaterialTheme.typography.headlineMedium,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
            if (subtitle != null) {
                Text(subtitle, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (songs.isNotEmpty()) {
            Row(Modifier.padding(start = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                if (LocalPageWidth.current >= 500.dp) {
                    PlayPill(Modifier.firstFocus()) { haptics(false); play(songs) }
                    ShufflePill { haptics(false); play(songs.shuffled()) }
                } else {
                    androidx.compose.material3.FilledIconButton(
                        onClick = { haptics(false); play(songs) },
                        shape = CircleShape,
                        modifier = Modifier.size(50.dp).firstFocus(),
                    ) { Icon(Icons.Rounded.PlayArrow, contentDescription = "Play", modifier = Modifier.size(24.dp)) }
                    RoundAction(Icons.Rounded.Shuffle, "Shuffle") { haptics(false); play(songs.shuffled()) }
                }
            }
        }
    }
}

/** The page's one main button: Play, a pill filled in the page's colour. */
@Composable
fun PlayPill(modifier: Modifier = Modifier, onClick: () -> Unit) {
    Button(
        onClick = onClick,
        shape = CircleShape,
        contentPadding = PaddingValues(horizontal = 24.dp),
        modifier = modifier.height(50.dp).widthIn(min = 120.dp, max = 180.dp),
    ) {
        Icon(Icons.Rounded.PlayArrow, contentDescription = null, modifier = Modifier.size(24.dp))
        Spacer(Modifier.width(6.dp))
        Text("Play", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
    }
}

/** Shuffle beside Play: a pill of glass, the page showing through it. */
@Composable
fun ShufflePill(modifier: Modifier = Modifier, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    androidx.compose.material3.OutlinedButton(
        onClick = onClick,
        shape = CircleShape,
        colors = ButtonDefaults.outlinedButtonColors(containerColor = scheme.onSurface.copy(alpha = 0.08f), contentColor = scheme.onSurface),
        border = androidx.compose.foundation.BorderStroke(0.5.dp, scheme.onSurface.copy(alpha = 0.14f)),
        // Less room at the sides on a narrow page (half a foldable), so the word stays whole.
        contentPadding = PaddingValues(horizontal = 16.dp),
        modifier = modifier.height(50.dp).widthIn(min = 120.dp, max = 180.dp),
    ) {
        Icon(Icons.Rounded.Shuffle, contentDescription = null, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(6.dp))
        Text("Shuffle", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
    }
}

/** A round glass button beside the pills, for the page's own action. */
@Composable
fun RoundAction(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    FilledTonalIconButton(
        onClick = onClick,
        shape = CircleShape,
        colors = IconButtonDefaults.filledTonalIconButtonColors(containerColor = scheme.onSurface.copy(alpha = 0.08f), contentColor = scheme.onSurface),
        modifier = Modifier.size(50.dp).border(0.5.dp, scheme.onSurface.copy(alpha = 0.14f), CircleShape),
    ) {
        Icon(icon, contentDescription = label, modifier = Modifier.size(22.dp))
    }
}

internal fun LazyListScope.songList(
    list: List<Song>,
    playing: String?,
    open: (Route) -> Unit,
    numbered: Boolean,
    remove: ((Int) -> Unit)? = null,
    reorder: Reorder? = null,
    /** A source's rows: what a tap plays, and whether a row is the song playing. */
    onPlay: ((Int) -> Unit)? = null,
    isPlaying: ((Song) -> Boolean)? = null,
) {
    // Keys that follow each song, so a row moved with a remote keeps its focus as it moves.
    val keys = songKeys(list)
    reorder?.keys = keys
    // One width for the whole list's numbers: a 3-digit track 126 must not wrap (2.1.0 report).
    // A song without a track number shows its place in the list: the list's length counts too.
    val digits = if (numbered) (list.maxOfOrNull { it.trackNumber } ?: 0).let { top -> if (list.any { it.trackNumber <= 0 }) maxOf(top, list.size.toLong()) else top }.toString().length else 2
    itemsIndexed(list, key = { i, _ -> keys[i] }) { i, song ->
        // A list that changes in place (a playlist's): its rows slide when one goes or moves.
        val moving = if (reorder != null || remove != null) Modifier.movingRow(this, reorder) else Modifier
        Box(moving.entrance(i).then(if (reorder != null) Modifier.reorderRow(reorder, i) else Modifier)) {
            SongRow(
                song, isPlaying?.invoke(song) ?: (playing == song.id), open,
                number = numbered,
                numberDigits = digits,
                remove = remove?.let { r -> { r(i) } },
                trailing = reorder?.let { r -> { DragHandle(r, i) } },
                place = list.place(i),
            ) { onPlay?.invoke(i) ?: play(list, i) }
        }
    }
}

/** Minutes, as the top of a page says them; nothing while a length is not known. */
private fun length(songs: List<Song>): String? {
    if (songs.any { it.duration <= 0 }) return null
    val minutes = (songs.sumOf { it.duration } / 60).toInt()
    return if (minutes >= 60) "${minutes / 60} h ${minutes % 60} min" else "$minutes min"
}

// ---------- Album

@Composable
fun AlbumScreen(album: Album, open: (Route) -> Unit) {
    // Its menus, and its songs' menus, know they are on this album already.
    CompositionLocalProvider(LocalAlbumHere provides album) { AlbumPage(album, open) }
}

@Composable
private fun AlbumPage(album: Album, open: (Route) -> Unit) {
    val songsLoad = rememberLoaded(album.key) { albumSongs(album.key) }
    val songs by songsLoad
    val othersLoad = rememberLoaded(album.artist) { artistAlbums(album.artist) }
    val others by othersLoad
    val list = songs.orEmpty()
    val playing = playingId()
    val state = rememberLazyListState()
    var menu by remember { mutableStateOf(false) }
    if (menu) AlbumSheet(album, open) { menu = false }
    // No cover: look for one online (Cover Art Archive), when online lookups are on.
    LaunchedEffect(album.key, list.isNotEmpty()) {
        val first = list.firstOrNull() ?: return@LaunchedEffect
        if (album.artwork == null && list.all { it.artwork == null }) {
            val found = withContext(Dispatchers.IO) {
                runCatching { if (core.playbackSettings().onlineMedia) core.fetchCover(first.id) else 0u }.getOrDefault(0u)
            }
            if (found > 0u) NeedleApp.instance.libraryChanged()
        }
    }
    val art = album.artwork ?: list.firstNotNullOfOrNull { it.artwork }
    val title = album.title.ifBlank { "Unknown album" }
    val wide = isWide()
    // An album whose songs came from a source and are only partly in the library: the source's
    // whole album, the missing songs in their place (DESIGN part 10). Its rows wait for it (at
    // most 1.5 s) so the list is drawn once, whole.
    val whole = rememberWholeAlbum(album, songs)
    val shownList = whole?.rows ?: list
    val holding = whole?.holding == true
    val buttons: (@Composable () -> Unit)? = if (list.isEmpty()) null else {
        {
            PlayRow(shownList, inline = wide, onPlay = whole?.let { w -> { shuffle -> w.play(shuffle) } }) {
                RoundAction(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") { Ui.sheet.value = Sheet.AddToPlaylist(list.map { it.id }) }
            }
        }
    }
    DetailFrame(art, title, { state.headerScroll() }, { menu = true }) {
        LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
            item {
                DetailHeader(
                    art, title, album.artist,
                    listOfNotNull(if (list.size in 2..6) "EP" else "Album", album.year.takeIf { it > 0 }?.toString(), songs?.let { length(shownList) }),
                    { state.headerScroll() },
                    onSub = { open(Route.Artist(album.artist)) },
                    key = "album-${album.key}",
                    buttons = buttons?.takeIf { wide },
                    moving = list.firstOrNull(),
                    source = whole?.source ?: albumSource(album),
                )
            }
            if (!wide && buttons != null) item { buttons() }
            if (songsLoad.loading || holding) items(6) { SongPlaceholder() }
            // Its songs were given another album name (in their tags), or taken out.
            if (songs != null && list.isEmpty()) item { GoneNote("This album is no longer in your library.") }
            // No cover found: it may be a picture in the album's folder that Needle may not see yet.
            if (art == null && list.isNotEmpty()) item { FolderCoversAccess(Modifier.padding(horizontal = Edge, vertical = 8.dp)) }
            if (!holding) {
                if (whole != null) {
                    songList(shownList, playing, open, numbered = true, onPlay = { i -> whole.playFrom(i) }, isPlaying = whole.isPlaying)
                    whole.restLine(this)
                } else {
                    songList(list, playing, open, numbered = true)
                }
            }
            if (list.isNotEmpty() && !holding) {
                item {
                    val year = album.year.takeIf { it > 0 }?.let { "Released $it\n" } ?: ""
                    Text(
                        year + songsAndLength(shownList),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = Edge, vertical = 20.dp),
                    )
                }
            }
            val more = others.orEmpty().filter { it.key != album.key }
            if (more.isNotEmpty()) {
                item { SectionHeader("More by ${album.artist}", onMore = { open(Route.Artist(album.artist)) }) }
                item {
                    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        items(more, key = { it.key }) { a -> AlbumTile(a, Modifier.width(150.dp), open) { open(Route.AlbumPage(a)) } }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AlbumOfScreen(route: Route.AlbumOf, open: (Route) -> Unit) {
    val albumLoad = rememberLoaded(route.songId) { albumOf(route.songId) }
    val album by albumLoad
    album?.let { AlbumScreen(it, open) }
    // While it is found, and if there is none: the way back, and a word on what is happening.
    if (album == null) Column(Modifier.fillMaxSize().statusBarsPadding()) {
        LargeTitle(route.title.ifBlank { "Album" })
        if (albumLoad.loading) {
            androidx.compose.material3.LoadingIndicator(Modifier.align(Alignment.CenterHorizontally).padding(top = 32.dp))
        } else if (!albumLoad.failed) {
            Text("This song has no album in the library.", color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(Edge))
        }
    }
}

// ---------- Playlist

@Composable
fun PlaylistScreen(route: Route.Playlist, open: (Route) -> Unit) {
    // Null once it is gone (a sync removed it while the page was open): not a failure to tell.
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
    val summaryLoad = rememberLoaded(route.id) { playlists().firstOrNull { it.id == route.id } }
    val summary by summaryLoad
    val playing = playingId()
    val state = rememberLazyListState()
    // An account playlist listed but not read yet: its songs are read now, as it opens
    // ("Loading songs…"); then the lists are read again. An error is its plain line.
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
    // A song dragged to a new place stays there until the list is read again, rather than
    // going back to its old place for a moment.
    var moved by remember(d) { mutableStateOf<List<Song>?>(null) }
    val list = moved ?: d?.songs.orEmpty()
    val context = androidx.compose.ui.platform.LocalContext.current
    val picture = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
        pickedFile(context, uri, { core.setPlaylistPicture(route.id, it) }) {
            NeedleApp.instance.libraryChanged()
        }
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
    // A change on its way to the library: the list's places are the old ones until it is read
    // again, so no other change goes until then (or a moment, if it reads the same).
    var writing by remember { mutableStateOf(false) }
    LaunchedEffect(d) { writing = false }
    // Should the list not come back changed (it could not be read), the page goes back to the
    // order it has, with its places, after a while: the two always agree.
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
        // One change at a time: until the list is read again, its places are the old ones.
        if (!writing && from in positions.indices && to in positions.indices) {
            writing = true
            moved = list.toMutableList().apply { if (from in indices && to in indices) add(to, removeAt(from)) }
            val song = d?.songs?.getOrNull(from)?.id.orEmpty()
            libraryWrite({ core.moveInPlaylist(route.id, positions[from], positions[to], song) }, { writing = false; moved = null; showMessage(it.message ?: "Could not reorder it") }, written)
        }
    }
    WantCovers(state)
    val art = summary?.artwork ?: list.firstNotNullOfOrNull { it.artwork }
    val name = d?.name ?: route.name
    val wide = isWide()
    // No Play or Shuffle for a playlist with nothing in it (its menu still edits it).
    // Play and Shuffle by the core (a waiting account playlist is read first).
    val buttons: (@Composable () -> Unit)? = if (d == null || (list.isEmpty() && !waiting)) null else {
        { PlayRow(list, inline = wide, onPlay = { shuffle -> playPlaylist(route.id, d.name, shuffle) }) { if (!readOnly && d.canRename) RoundAction(Icons.Rounded.Edit, "Edit") { Ui.sheet.value = Sheet.EditPlaylist(d.id) } } }
    }
    DetailFrame(art, name, { state.headerScroll() }, { menu = true }) {
        LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
            item {
                DetailHeader(
                    art, name, d?.description?.ifBlank { null },
                    listOfNotNull(
                        if (d?.rule != null) "Smart playlist" else "Playlist",
                        // Waiting: the count its list gave (none when it gave none).
                        if (waiting) summary?.listedCount?.takeIf { it > 0u }?.let { count(it.toInt(), "song") } else d?.let { count(list.size, "song") },
                        d?.takeIf { list.isNotEmpty() }?.let { length(list) },
                    ),
                    { state.headerScroll() },
                    mosaic = summary?.mosaic.orEmpty(),
                    buttons = buttons?.takeIf { wide },
                )
            }
            if (d != null) {
                if (!wide && buttons != null) item { buttons() }
                if (arranging) item {
                    Row(Modifier.fillMaxWidth().padding(horizontal = Edge), verticalAlignment = Alignment.CenterVertically) {
                        Text("Drag the handles to put songs in order", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                        TextButton(onClick = { arranging = false }) { Text("Done") }
                    }
                }
            }
            if (readOnly) item { ReadOnlyNote() }
            if (detailLoad.loading) items(6) { SongPlaceholder() }
            if (gone) item { GoneNote("This playlist was removed.") }
            if (d != null && list.isEmpty() && waiting) {
                item {
                    Row(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 20.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(if (reading || readLine == null) "Loading songs…" else readLine!!, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                        if (!reading && readLine != null) TextButton(onClick = { readTry++ }) { Text("Try again") }
                    }
                }
            } else if (d != null && list.isEmpty()) {
                item {
                    Column(Modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        ShapedIcon(Icons.AutoMirrored.Rounded.PlaylistAdd, 64)
                        Text(
                            when {
                                d.rule != null -> "No songs match its rule yet."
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
            // A playlist on a service: only what the service allows (Apple Music takes adds only).
            songList(list, playing, open, numbered = false, remove = if (d?.rule == null && !readOnly && d?.canRemoveSongs != false) { i ->
                if (!writing) d?.positions?.getOrNull(i)?.let { position ->
                    writing = true
                    val song = d.songs.getOrNull(i)?.id.orEmpty()
                    libraryWrite({ core.removeFromPlaylist(route.id, position, song) }, { writing = false; showMessage(it.message ?: "Could not remove it") }, written)
                }
            } else null, reorder = if (d?.rule == null && !readOnly && d?.canReorder != false && arranging) reorder else null)
        }
        if (menu && d != null) PlaylistSheet(
            d, art,
            onDelete = { deleting = true },
            onPicture = { tryOpen("file picker") { picture.launch(arrayOf("image/*")) } },
            onCovers = { libraryWrite({ core.setPlaylistPicture(d.id, null) }) },
            onExport = { tryOpen("file picker") { export.launch("${d.name}.m3u8") } },
            onArrange = if (d.rule == null && !readOnly && d.canReorder && list.size > 1) ({ arranging = true }) else null,
        ) { menu = false }
    }
    if (deleting && d != null && !readOnly) {
        GlassAlertDialog(
            onDismissRequest = { deleting = false },
            title = { Text("Delete ${d.name}?") },
            text = { Text(if (d.server) "The playlist goes, here and on your music server. Its songs stay." else "The playlist goes. Its songs stay in your library.") },
            confirmButton = {
                TextButton(onClick = {
                    deleting = false
                    NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.Main) {
                        withContext(Dispatchers.IO) { runCatching { core.deletePlaylist(d.id) } }
                            .onSuccess {
                                // Away from the page first, and the lists told only once it has
                                // gone: a playlist that is gone has nothing to show, and would say so.
                                // Songs chosen on the page would take the Back for themselves.
                                Selection.clear()
                                Ui.leavePlaylist.tryEmit(d.id)
                                delay(400)
                                NeedleApp.instance.libraryChanged()
                                showMessage("Deleted ${d.name}")
                            }
                            .onFailure { showMessage("Could not delete it: ${it.message}") }
                    }
                }) { Text("Delete") }
            },
            dismissButton = { TextButton(onClick = { deleting = false }) { Text("Cancel") } },
        )
    }
}

// ---------- Artist

/**
 * An artist: their photo across the whole top, their name large over its foot, as Apple Music
 * and Spotify show artists. Then top songs and albums.
 */
@Composable
fun ArtistScreen(name: String, open: (Route) -> Unit) {
    val albumsLoad = rememberLoaded(name) { artistAlbums(name) }
    val albums by albumsLoad
    val topLoad = rememberLoaded(name) { artistSongs(name) }
    val top by topLoad
    // Read again when a picture of theirs is chosen or reset.
    var pictureVersion by remember { androidx.compose.runtime.mutableIntStateOf(0) }
    val photoLoad = rememberLoaded(name, pictureVersion) { artistPhoto(name) }
    val photo by photoLoad
    // Songs without an artist: nothing to look up online for them.
    val real = name.isNotBlank() && name != "Unknown artist"
    // A wide picture of them and their logo: the one chosen, then fanart.tv's (online lookups on,
    // with a key), then the files in their folder (fanart.jpg, backdrop.jpg, banner.jpg; logo.png, clearlogo.png).
    val bannerLoad = rememberLoaded(name, "banner", pictureVersion) { if (real) artistBanner(name) else null }
    val banner by bannerLoad
    val logoLoad = rememberLoaded(name, "logo", pictureVersion) { if (real) artistLogo(name) else null }
    val logo by logoLoad
    val playing = playingId()
    val songs = top.orEmpty()
    val art = banner ?: photo ?: albums?.firstNotNullOfOrNull { it.artwork }
    // The newest album with a year, for its own box under the buttons.
    val latest = albums?.filter { it.year > 0 }?.maxWithOrNull(compareBy({ it.year }, { it.title }))
    var pictures by remember { mutableStateOf(false) }
    ArtistPictures(name, pictures, { pictures = it }) { pictureVersion++ }
    // The rest of the artist from each source their library songs came from (DESIGN part 10):
    // "More from <source>" under the library's own parts.
    val more = rememberMoreFromSources(name, top, albums)
    ArtistLayout(
        name = name,
        art = art,
        logo = logo,
        albumCount = albums?.size,
        top = songs,
        isPlaying = { it.id == playing },
        playTop = { i -> play(songs, i) },
        buttons = if (songs.isEmpty()) null else ArtistActions(
            onPlay = { play(songs, 0) },
            onShuffle = { play(songs.shuffled(), 0) },
            onRadio = {
                showMessage("Starting radio from $name…")
                NeedleApp.instance.scope.launch { runCatching { core.startArtistRadio(name) }.onFailure { showMessage(it.message ?: "Could not start the radio") } }
            },
            blend = true,
        ),
        latest = latest,
        albums = albums.orEmpty(),
        openAlbum = { open(Route.AlbumPage(it)) },
        // Their pictures can be chosen (More › Pictures), not for songs with no artist.
        menu = if (real) ({ pictures = true }) else null,
        open = open,
        source = artistSource(name, songs.size),
        // Not for songs with no artist in their tags: their page is simply empty.
        gone = name.isNotBlank() && top != null && albums != null && songs.isEmpty() && albums.orEmpty().isEmpty() && more.isEmpty(),
        after = { moreFromSources(more, open) },
    )
}

/** An artist page's buttons: Play, Shuffle, a round Radio, and (the library's) a Blend. */
class ArtistActions(val onPlay: () -> Unit, val onShuffle: () -> Unit, val onRadio: (() -> Unit)?, val blend: Boolean)

/**
 * An artist page, for an artist of the library and for a source's artist alike: their picture
 * and name, the buttons, their latest release, top songs, albums; then what the page adds
 * ([after]: a source's singles and "Appears on", or "More from <source>").
 */
@Composable
internal fun ArtistLayout(
    name: String,
    art: String?,
    logo: String?,
    albumCount: Int?,
    top: List<Song>,
    isPlaying: (Song) -> Boolean,
    playTop: (Int) -> Unit,
    buttons: ArtistActions?,
    latest: Album?,
    albums: List<Album>,
    openAlbum: (Album) -> Unit,
    menu: (() -> Unit)?,
    open: (Route) -> Unit,
    source: fyi.nnx.needle.core.SongSource? = null,
    gone: Boolean = false,
    /** Shown in place of the songs and albums (a source's page still loading, or failed). */
    instead: (@Composable () -> Unit)? = null,
    after: LazyGridScope.() -> Unit = {},
) {
    val state = rememberLazyGridState()
    val shown = name.ifBlank { "Unknown artist" }
    DetailFrame(art, shown, { state.headerScroll() }, menu) {
        // Two covers across on a phone, more on a tablet; the rows and the photo run to the edges.
        KeepTop(state) {
        LazyVerticalGrid(
            columns = gridColumns(180.dp),
            state = state,
            contentPadding = PaddingValues(start = Edge, end = Edge, bottom = 32.dp + LocalBottomInset.current),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            verticalArrangement = Arrangement.spacedBy(LocalRows.current.grid),
            modifier = Modifier.fillMaxSize(),
        ) {
            edgeToEdge(Edge) {
                ArtistHero(art, logo, shown, albumCount, top.size, { state.headerScroll() }, source) {
                    if (buttons != null) ArtistButtons(name, buttons)
                }
            }
            if (instead != null) {
                edgeToEdge(Edge) { instead() }
                return@LazyVerticalGrid
            }
            if (latest != null) edgeToEdge(Edge) { LatestRelease(latest, open, openAlbum) }
            if (top.isNotEmpty()) {
                // The title and the songs as one group, as in a song list, not apart by the grid's
                // gap for covers; the grid's own gap above is space enough.
                edgeToEdge(Edge) {
                Column {
                SectionHeader("Top songs", top = 0.dp)
                repeat(minOf(5, top.size)) { i ->
                    val song = top[i]
                    Row(Modifier.entrance(i), verticalAlignment = Alignment.CenterVertically) {
                        // The rank, as charts show it.
                        Text(
                            "${i + 1}",
                            style = MaterialTheme.typography.headlineSmall,
                            color = MaterialTheme.colorScheme.primary,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(start = 8.dp).width(28.dp),
                        )
                        Box(Modifier.weight(1f)) { SongRow(song, isPlaying(song), open, place = top.place(i, minOf(5, top.size))) { playTop(i) } }
                    }
                }
                }
                }
            }
            if (gone) edgeToEdge(Edge) { GoneNote("This artist is no longer in your library.") }
            if (albums.isNotEmpty()) edgeToEdge(Edge) { SectionHeader("Albums", top = 12.dp) }
            items(albums.size) { i ->
                val album = albums[i]
                AlbumTile(album, Modifier.entrance(i + 5), open) { openAlbum(album) }
            }
            after()
        }
        }
    }
}

/**
 * An artist's top, after Apple Music's (and Needle's on the Mac and iPhone): their wide picture
 * (or photo, or a cover of theirs) tall across the top, fading into the page; their logo (or
 * name) in the middle near its foot, and under it the page's buttons.
 */
@Composable
private fun ArtistHero(art: String?, logo: String?, name: String, albums: Int?, songs: Int, scrolled: () -> Float, source: fyi.nnx.needle.core.SongSource?, buttons: @Composable () -> Unit) {
    val density = androidx.compose.ui.platform.LocalDensity.current
    val squeeze by remember { derivedStateOf { (scrolled() / with(density) { 240.dp.toPx() }).coerceIn(0f, 1f) } }
    val page = MaterialTheme.colorScheme.background
    // On a tablet a picture the width of the screen would be taller than the screen: a band instead.
    Box(Modifier.fillMaxWidth().aspectRatio(if (isWide()) 2.1f else 0.72f).clipToBounds()) {
        Cover(
            art,
            Modifier.fillMaxSize().graphicsLayer {
                val s = scrolled().coerceAtMost(3000f)
                translationY = s * 0.5f
                val k = 1f + s / 4000f
                scaleX = k
                scaleY = k
            },
            RoundedCornerShape(0.dp),
            // No photo: the made-up cover in the artist's own colours, as their tiles have.
            seed = name,
        )
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.35f), 0.2f to Color.Transparent, 0.45f to Color.Transparent, 0.75f to page.copy(alpha = 0.75f), 1f to page)))
        Column(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = Edge, vertical = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (logo != null) {
                // Their own logo, as Apple Music shows it. Logos are mostly white: on a light
                // page, the logo takes the page's ink; a dark logo (fanart.tv has black ones
                // beside the white) is written in white on a dark page, as on the computers.
                val light = page.luminance() > 0.5f
                val darkLogo = rememberDarkLogo(logo)
                // A logo the listener chose (the core keeps it as ".own") shows as it is, on any
                // look: their choice of a white or a black one is kept. Needle's own recolouring
                // is only for logos it found itself.
                val chosen = logo.endsWith(".own")
                coil3.compose.AsyncImage(
                    // Keyed by the file's change too: a logo chosen again keeps its path.
                    model = fileRequest(fileUri(logo)),
                    contentDescription = name,
                    contentScale = androidx.compose.ui.layout.ContentScale.Fit,
                    colorFilter = when {
                        chosen -> null
                        light -> androidx.compose.ui.graphics.ColorFilter.tint(MaterialTheme.colorScheme.onBackground)
                        darkLogo -> androidx.compose.ui.graphics.ColorFilter.tint(Color(245, 245, 245))
                        else -> null
                    },
                    modifier = Modifier.widthIn(max = 300.dp).heightIn(max = 120.dp).fillMaxWidth(),
                )
            } else {
                // Keeps the lines it had as it narrows with the scroll, so the page does not jump.
                var lines by remember(name) { mutableIntStateOf(1) }
                Text(
                    name,
                    style = MaterialTheme.typography.displayMedium.copy(fontFamily = titleFamily(0.5f + squeeze * 0.5f)),
                    textAlign = TextAlign.Center,
                    minLines = lines,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    onTextLayout = { if (it.lineCount > lines) lines = it.lineCount },
                    modifier = Modifier.semantics { heading() },
                )
            }
            MetaLine(listOfNotNull("Artist", albums?.let { count(it, "album") }, songs.takeIf { it > 0 }?.let { count(it, "top song") }), source = source)
            buttons()
        }
    }
}

/**
 * Whether a logo is dark: the light of its pixels, each weighed by how solid it is, under 0.4
 * (as on the computers). Read once per file and change, small and off the main thread.
 */
@Composable
private fun rememberDarkLogo(path: String): Boolean {
    val changed = remember(path) { java.io.File(path).lastModified() }
    val dark by androidx.compose.runtime.produceState(false, path, changed) {
        value = withContext(Dispatchers.IO) {
            runCatching {
                val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
                android.graphics.BitmapFactory.decodeFile(path, bounds)
                var sample = 1
                while (bounds.outWidth / (sample * 2) >= 128) sample *= 2
                val bitmap = android.graphics.BitmapFactory.decodeFile(path, android.graphics.BitmapFactory.Options().apply { inSampleSize = sample }) ?: return@runCatching false
                var light = 0f
                var weight = 0f
                val row = IntArray(bitmap.width)
                for (y in 0 until bitmap.height) {
                    bitmap.getPixels(row, 0, bitmap.width, 0, y, bitmap.width, 1)
                    for (c in row) {
                        val a = (c ushr 24) / 255f
                        light += a * (0.2126f * ((c shr 16) and 0xFF) + 0.7152f * ((c shr 8) and 0xFF) + 0.0722f * (c and 0xFF)) / 255f
                        weight += a
                    }
                }
                bitmap.recycle()
                weight > 0f && light / weight < 0.4f
            }.getOrDefault(false)
        }
    }
    return dark
}

/**
 * Play and Shuffle pills, a round Radio, and a Blend with another artist, as on the Mac. A phone
 * has no room for two pills and two round buttons: there Shuffle is a round button too, so all
 * four stay in view (the Play pill gives way a little on the narrowest phones).
 */
@Composable
private fun ArtistButtons(name: String, actions: ArtistActions) {
    val onShuffle = actions.onShuffle
    val onPlay = actions.onPlay
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxWidth().padding(top = 6.dp, bottom = 4.dp)) {
        // Two pills (about 137 dp each), two round buttons (50 dp), and three gaps of 12 dp.
        val narrow = maxWidth < 420.dp
        Row(
            horizontalArrangement = Arrangement.spacedBy(if (narrow) 10.dp else 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            PlayPill(Modifier.firstFocus().weight(1f, fill = false), onPlay)
            if (narrow) RoundAction(Icons.Rounded.Shuffle, "Shuffle", onShuffle) else ShufflePill(onClick = onShuffle)
            actions.onRadio?.let { RoundAction(Icons.Rounded.Radio, "Artist radio", it) }
            if (actions.blend) BlendButton(name)
        }
    }
}

/**
 * A blend: songs from this artist and another (one of the nearest by sound) that flow from one to
 * the other, as the Mac's. The artists are read as the menu opens.
 */
@Composable
private fun BlendButton(name: String) {
    var open by remember { mutableStateOf(false) }
    var similar by remember(name) { mutableStateOf<List<String>?>(null) }
    LaunchedEffect(open, name) {
        if (open && similar == null) similar = withContext(Dispatchers.IO) { runCatching { core.similarArtists(name) }.getOrDefault(emptyList()) }
    }
    Box {
        RoundAction(Icons.Rounded.Contrast, "Blend with another artist") { open = true }
        GlassMenu(open, { open = false }) {
            val list = similar
            when {
                list == null -> DropdownMenuItem(text = { Text("Listening for similar artists…") }, onClick = {}, enabled = false)
                list.isEmpty() -> DropdownMenuItem(text = { Text("No other artists are measured yet.") }, onClick = {}, enabled = false)
                else -> list.forEach { other ->
                    DropdownMenuItem(text = { Text(other) }, onClick = {
                        open = false
                        showMessage("Tuning in…")
                        NeedleApp.instance.scope.launch(Dispatchers.IO) {
                            runCatching { core.startBlend(name, other) }
                                .onSuccess { showMessage("$name × $other: ${count(it.toInt(), "song")}.") }
                                .onFailure { showMessage(it.message ?: "Could not start the blend") }
                        }
                    })
                }
            }
        }
    }
}

/** Their newest album in a box of its own: its cover, year, name, and a Play. */
@Composable
private fun LatestRelease(album: Album, open: (Route) -> Unit, openAlbum: (Album) -> Unit = { open(Route.AlbumPage(it)) }) {
    Column(Modifier.padding(horizontal = Edge)) {
        Text("Latest release", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(bottom = 8.dp))
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RowShape)
                .clickable(onClickLabel = "Open ${album.title}") { openAlbum(album) }
                .padding(vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Cover(album.artwork, Modifier.size(84.dp), SmallCoverShape, seed = album.title + album.artist)
            Column(Modifier.weight(1f)) {
                Text("${album.year}", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(album.title.ifBlank { "Unknown album" }, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (album.songs > 0u) Text(count(album.songs.toInt(), "song"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            RoundAction(Icons.Rounded.PlayArrow, "Play ${album.title}") {
                NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.IO) {
                    runCatching { core.albumSongs(album.key).map { it.id } }.getOrNull()?.let { playSongs(it) }
                }
            }
        }
    }
}

// ---------- Home

/**
 * Home, as on the Mac: a greeting, "Start fast" (up to six things to play with one press), then
 * shelves of covers (albums played lately, new, played most, loved) and the artists played most,
 * each shelf with a grey line under its title.
 */
@Composable
fun HomeScreen(open: (Route) -> Unit) {
    // A TV's own Home: the album in focus fills the screen behind (TvHome.kt).
    if (isTv()) {
        val songs by rememberLoaded { songCount() }
        if (songs != null && songs != 0u) {
            TvHome(open)
            return
        }
    }
    val homeLoad = rememberLoaded { homeShelves(20u).let { HomeData(it, quickStarts(it)) } }
    val home by homeLoad
    val countLoad = rememberLoaded { songCount() }
    val count by countLoad
    val scan by NeedleApp.instance.scan.collectAsState()
    val daysLoad = rememberLoaded { onThisDay(java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000, 12u) }
    val days by daysLoad
    // Each catalogue source's shelves (its recently played, its picks), at the end of Home.
    val sourceHome = rememberSourceHome()
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
        item {
            Row(
                Modifier.fillMaxWidth().padding(start = Edge, end = 8.dp, top = 20.dp, bottom = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    greeting(),
                    style = MaterialTheme.typography.headlineMedium.copy(fontFamily = titleFamily(0.5f)),
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).semantics { heading() },
                )
                // With the side bar, Settings is at its foot instead.
                if (!hasSideBar()) IconButton(onClick = { open(Route.Settings) }) { Icon(Icons.Rounded.Settings, contentDescription = "Settings") }
            }
        }
        if (count == 0u) {
            when {
                // No songs of its own, but a source's music (YouTube Music, Apple Music): Home is
                // its shelves at once, as a Home with music; at its foot one small quiet row to
                // add one's own (the owner, 2026-11-27).
                sourceHome.full -> {
                    sourceShelves(sourceHome.shelves, open)
                    sourceTroubles(sourceHome)
                    item(key = "add-own-music") { AddOwnMusicRow(scan.running, open) }
                }
                // A source's Home is still read: its shelves' places, never the big block first.
                sourceHome.loading -> {
                    item { ShelfTitle(" ", " ") }
                    item {
                        val tile = if (isWide()) 176.dp else 148.dp
                        LazyRow(contentPadding = PaddingValues(horizontal = Edge), horizontalArrangement = Arrangement.spacedBy(16.dp), userScrollEnabled = false) {
                            items(5) { AlbumPlaceholder(Modifier.width(tile)) }
                        }
                    }
                }
                // A source is on, but its Home has nothing now (it failed, it waits, or it came
                // back empty): its plain line and Try again, never the empty library's welcome.
                sourceHome.on -> {
                    sourceTroubles(sourceHome)
                    if (sourceHome.troubles.isEmpty()) item(key = "source-home-empty") {
                        Row(Modifier.fillMaxWidth().padding(start = Edge, end = 8.dp, top = 22.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text("Nothing to show here yet.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                            TextButton(onClick = sourceHome.retry) { Text("Try again") }
                        }
                    }
                    item(key = "add-own-music") { AddOwnMusicRow(scan.running, open) }
                }
                else -> item { HomeEmpty(scan.running, scan.scanned, open) }
            }
            return@LazyColumn
        }
        // Start fast: there whether music plays or not, so the page never moves with the player.
        item(key = "start") { QuickStartGrid(home?.starts, open) }
        // In December: the year story's big card (none from January to November).
        item { YearCard("home", home = true) }
        // Soft tiles hold the shelves' places while they are read.
        val h = home?.shelves ?: run {
            item { ShelfTitle("Jump back in", "Albums you played last") }
            item {
                val tile = if (isWide()) 176.dp else 148.dp
                LazyRow(contentPadding = PaddingValues(horizontal = Edge), horizontalArrangement = Arrangement.spacedBy(16.dp), userScrollEnabled = false) {
                    items(5) { AlbumPlaceholder(Modifier.width(tile)) }
                }
            }
            return@LazyColumn
        }
        shelf("Jump back in", "Albums you played last", h.recent, open)
        shelf("New in your library", "Added most recently", h.added, open, Route.RecentlyAdded)
        shelf("On repeat", "Your most played albums", h.mostPlayed, open)
        // What played on this day a year and five years ago.
        days.orEmpty().forEach { day ->
            shelf("On this day", if (day.yearsAgo == 1) "A year ago" else "${day.yearsAgo} years ago", day.albums, open)
        }
        shelf("Favorites", "Albums with the songs you love", h.favorites, open)
        artistShelf(h.artists, open)
        sourceShelves(sourceHome.shelves, open)
        sourceTroubles(sourceHome)
    }
}

/**
 * Home's title: a greeting for the time of day (5-11 morning, 12-17 afternoon, 18-21 evening,
 * 22-4 night). The hour is read again each time Home shows and each minute while it does, so a
 * page left open past noon or a phone woken at night says the right one.
 */
@Composable
private fun greeting(): String {
    var hour by remember { androidx.compose.runtime.mutableIntStateOf(java.time.LocalTime.now().hour) }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            while (true) {
                hour = java.time.LocalTime.now().hour
                delay(60_000)
            }
        }
    }
    return when (hour) {
        in 5..11 -> "Good morning"
        in 12..17 -> "Good afternoon"
        in 18..21 -> "Good evening"
        else -> "Good night"
    }
}

// ---------- Home: Start fast

/**
 * One of Home's quick starts: Favorites, your station, an album, or a playlist. [ids] are its
 * songs, to know when it plays (none for the station: its songs come as it plays).
 */
private class QuickStart(
    val key: String,
    val name: String,
    val album: Album? = null,
    val playlist: fyi.nnx.needle.core.Playlist? = null,
    val ids: Set<String> = emptySet(),
)

/** What Home reads: its shelves, and the quick starts made from them. */
private class HomeData(val shelves: fyi.nnx.needle.core.HomeShelves, val starts: List<QuickStart>)

/**
 * Home's quick starts, in this order: Favorites (with one loved song or more), your station, the
 * two albums played most, the first two playlists that have songs (in the user's order); then
 * the albums played last that are not there yet. An even number, six at most; with fewer than
 * two, none.
 */
private fun fyi.nnx.needle.core.Needle.quickStarts(h: fyi.nnx.needle.core.HomeShelves): List<QuickStart> {
    val list = mutableListOf<QuickStart>()
    val loved = runCatching { favorites().map { it.id } }.getOrDefault(emptyList())
    if (loved.isNotEmpty()) list += QuickStart("favorites", "Favorites", ids = loved.toSet())
    list += QuickStart(StartStation, "Your station")
    fun album(a: Album) = QuickStart(
        "album/${a.key}",
        a.title.ifBlank { "Unknown album" },
        album = a,
        ids = runCatching { albumSongs(a.key).map { it.id }.toSet() }.getOrDefault(emptySet()),
    )
    h.mostPlayed.take(2).forEach { list += album(it) }
    // An empty playlist cannot start anything; only a few are read to find two.
    runCatching { playlists() }.getOrDefault(emptyList()).asSequence().take(8)
        .map { p -> p to runCatching { playlistSongs(p.id).map { it.id }.toSet() }.getOrDefault(emptySet()) }
        .filter { it.second.isNotEmpty() }
        .take(2)
        .forEach { (p, ids) -> list += QuickStart("playlist/${p.id}", p.name.ifBlank { "Playlist" }, playlist = p, ids = ids) }
    h.recent.forEach { a -> if (list.size < 6 && list.none { it.key == "album/${a.key}" }) list += album(a) }
    val shown = list.take(6).let { it.take(it.size / 2 * 2) }
    return if (shown.size < 2) emptyList() else shown
}

/** Plays a quick start: Favorites shuffled, an album or a playlist from its first song, your station as the Radio page starts it. */
private fun playQuick(q: QuickStart) {
    if (q.key == StartStation) {
        startYourStation()
        return
    }
    // A playlist by the core: a waiting account playlist is read first.
    if (q.playlist != null) {
        playPlaylist(q.playlist.id, q.playlist.name) { startedFrom.value = q.key }
        return
    }
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        val ids = runCatching {
            when {
                q.album != null -> core.albumSongs(q.album.key).map { it.id }
                else -> core.favorites().map { it.id }.shuffled()
            }
        }.getOrElse { showMessage(it.message ?: "Could not play these songs"); return@launch }
        if (ids.isEmpty()) {
            showMessage("Nothing to play yet")
            return@launch
        }
        playSongs(ids)
        startedFrom.value = q.key
    }
}

private val QuickHeight = 58.dp
private val QuickShape = RoundedCornerShape(12.dp)

/**
 * "Start fast", under Home's greeting: up to six things to play with one press, two across on a
 * phone and three on a wide page. It is there whether music plays or not, so Home never moves
 * with the player; while it is read, quiet tiles hold its place. The tile that holds what plays
 * shows the playing bars and its name in the accent.
 */
@Composable
private fun QuickStartGrid(starts: List<QuickStart>?, open: (Route) -> Unit) {
    val current = playingSongId()
    val from by startedFrom.collectAsState()
    val playing by NeedleApp.instance.isPlaying.collectAsState()
    // One tile at most: the one that started what plays, else the album it is from.
    val lit = remember(starts, current, from) {
        val list = starts.orEmpty()
        val chosen = list.firstOrNull { it.key == from }
        when {
            current == null -> null
            chosen != null && (chosen.key == StartStation || current in chosen.ids) -> chosen.key
            else -> list.firstOrNull { it.album != null && current in it.ids }?.key
        }
    }
    val columns = if (isWide()) 3 else 2
    val count = starts?.size ?: 6
    if (count == 0) return
    Column(
        Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 4.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        (0 until count).chunked(columns).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                row.forEach { i ->
                    val cell = Modifier.weight(1f)
                    if (starts == null) {
                        Box(cell.height(QuickHeight).clip(QuickShape).background(MaterialTheme.colorScheme.surfaceContainer))
                    } else {
                        val q = starts[i]
                        androidx.compose.runtime.key(q.key) { QuickTile(q, q.key == lit, playing, open, cell) }
                    }
                }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/**
 * A quick start: its cover as a square at the left, the full height of the tile, then its name
 * (two lines at most), on the page's raised colour. A press plays it; a long press gives an
 * album its own menu (with Go to album). TalkBack hears "Play <name>".
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun QuickTile(q: QuickStart, lit: Boolean, playing: Boolean, open: (Route) -> Unit, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val interaction = remember { MutableInteractionSource() }
    val haptics = rememberHaptics()
    var menu by remember { mutableStateOf(false) }
    val album = q.album
    if (menu && album != null) AlbumSheet(album, open) { menu = false }
    Row(
        modifier
            .height(QuickHeight)
            .pressScale(interaction, corner = 12.dp)
            .clip(QuickShape)
            .background(scheme.surfaceContainer)
            .semantics {
                contentDescription = "Play ${q.name}"
                if (lit) stateDescription = if (playing) "Playing" else "Paused"
            }
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onLongClickLabel = if (album != null) "More" else null,
                onLongClick = if (album != null) ({ haptics(true); menu = true }) else null,
                onClick = { playQuick(q) },
            ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        QuickCover(q, Modifier.size(QuickHeight).clearAndSetSemantics {})
        Text(
            q.name,
            style = MaterialTheme.typography.bodyMedium.copy(lineHeight = 18.sp),
            fontWeight = FontWeight.SemiBold,
            color = if (lit) scheme.primary else scheme.onSurface,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(start = 10.dp, end = if (lit) 6.dp else 10.dp).clearAndSetSemantics {},
        )
        if (lit) PlayingBars(playing, Modifier.padding(end = 12.dp))
    }
}

/** A quick start's cover: the album's or the playlist's; Favorites a heart on the accent, your station the radio on the second accent. */
@Composable
private fun QuickCover(q: QuickStart, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    when {
        q.album != null -> Cover(q.album.artwork, modifier, RectangleShape, seed = q.album.title + q.album.artist)
        q.playlist != null -> PlaylistCover(q.playlist, modifier, RectangleShape)
        else -> {
            val station = q.key == StartStation
            Box(modifier.background(if (station) scheme.tertiary else scheme.primary), contentAlignment = Alignment.Center) {
                Icon(
                    if (station) Icons.Rounded.Radio else Icons.Rounded.Favorite,
                    contentDescription = null,
                    tint = if (station) scheme.onTertiary else scheme.onPrimary,
                    modifier = Modifier.size(24.dp),
                )
            }
        }
    }
}

/**
 * A shelf's title, with a grey line under it, and See all where there is a page of it. `switch`
 * goes before See all (Search's Genres | Decades).
 */
@Composable
internal fun ShelfTitle(
    title: String,
    detail: String?,
    more: String = "See all",
    switch: (@Composable () -> Unit)? = null,
    onMore: (() -> Unit)? = null,
) {
    Row(
        Modifier.fillMaxWidth().padding(start = Edge, end = 8.dp, top = 26.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, modifier = Modifier.semantics { heading() })
            if (detail != null) Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        switch?.invoke()
        if (onMore != null) TextButton(onClick = onMore) { Text(more) }
    }
}

private fun LazyListScope.shelf(title: String, detail: String, albums: List<Album>, open: (Route) -> Unit, more: Route? = null) {
    if (albums.isEmpty()) return
    // "See all" only where there is a page of the same albums in the same order.
    item(key = "shelf-title/$title/$detail") { ShelfTitle(title, detail, onMore = more?.let { { open(it) } }) }
    // Kept by its name: when Home gains or loses a part above it (the song playing, a shelf),
    // its row keeps its own scroll and tiles, not the ones of the shelf that was in its place.
    item(key = "shelf/$title/$detail") {
        val tile = if (isWide()) 176.dp else 148.dp
        LazyRow(contentPadding = PaddingValues(horizontal = Edge), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            items(albums, key = { it.key }) { album -> AlbumTile(album, Modifier.width(tile), open) { open(Route.AlbumPage(album)) } }
        }
    }
}

/** The artists played most, on Home: each in a circle, the name under it. */
private fun LazyListScope.artistShelf(artists: List<fyi.nnx.needle.core.Artist>, open: (Route) -> Unit) {
    if (artists.size < 2) return
    item { ShelfTitle("Artists you play most", null) { open(Route.Artists) } }
    item {
        LazyRow(contentPadding = PaddingValues(horizontal = Edge), horizontalArrangement = Arrangement.spacedBy(18.dp)) {
            items(artists, key = { it.name }) { a -> ArtistTile(a, Modifier.width(if (isWide()) 132.dp else 112.dp), open) }
        }
    }
}

@Composable
private fun AddOwnMusicRow(scanning: Boolean, open: (Route) -> Unit) {
    // One plain row in the app's row style: one line and one small action, nothing more.
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = Edge, end = Edge, top = 28.dp, bottom = 8.dp)
            .clip(RowShape)
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .padding(start = 16.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            if (scanning) "Reading your music…" else "Add your own music",
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (!scanning) TextButton(onClick = { open(Route.Settings) }) { Text("Choose a music folder") }
    }
}

/** Home with no songs of its own and no source's music: what to do first. */
@Composable
private fun HomeEmpty(scanning: Boolean, read: UInt, open: (Route) -> Unit) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 48.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        MusicAccessNotice(Modifier.padding(bottom = 24.dp))
        ShapedIcon(Icons.Rounded.AutoAwesome, 72)
        Text(
            if (scanning) "Reading your music…" else "Your music, on your phone",
            style = MaterialTheme.typography.headlineSmall,
            fontWeight = FontWeight.Bold,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 20.dp),
        )
        Text(
            // The lists are read again when the scan ends, so say that, and how far it is.
            if (scanning) "Your songs show here once Needle has read them all. ${if (read > 0u) count(read.toInt(), "file") + " read so far." else ""}".trim() else "Choose the folder your music is in. Needle reads it and keeps it up to date.",
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 8.dp, bottom = 24.dp),
        )
        if (!scanning) {
            Button(onClick = { open(Route.Settings) }) { Text("Choose a music folder") }
        }
    }
}

// ---------- Search

/** The last search and what it found (see [SearchScreen]). */
private var lastSearch: SearchAnswer? = null

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SearchScreen(open: (Route) -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    // Back on the page (from an album found), the last answer shows at once, so the list is
    // there to scroll back to; it is asked again quietly.
    val last = lastSearch?.takeIf { it.query == query }
    var answer by remember { mutableStateOf(last) }
    var kind by rememberSaveable { mutableStateOf(SearchKind.All) }
    var server by remember { mutableStateOf<Pair<ULong, List<Song>>?>(null) }
    // Search's rule chips (name, rule, name, rule…).
    val rules by rememberLoaded { ruleExamples().chunked(2).filter { it.size == 2 }.map { it[0] to it[1] } }
    val genresLoad = rememberLoaded { genres() }
    val genres by genresLoad
    val decadesLoad = rememberLoaded { decades() }
    val decades by decadesLoad
    val browseBy by BrowseBy.chosen.collectAsState()
    // Recent searches, read again after each change (see keepSearch).
    val version = recentVersion.intValue
    val recent by produceState(emptyList<fyi.nnx.needle.core.RecentSearch>(), version) {
        value = withContext(Dispatchers.IO) { runCatching { core.recentSearches(8u) }.getOrDefault(emptyList()) }
    }
    val playing = playingId()
    LaunchedEffect(query) {
        delay(200)
        // The old results stay until the new ones are ready: no empty flash, no jump.
        answer = if (query.isBlank()) null else withContext(Dispatchers.IO) {
            // The best match and a few of each (up to 50, for the chips), and every song.
            runCatching { SearchAnswer(query, core.find(query, 50u), runCatching { core.search(query) }.getOrDefault(emptyList()), null) }
                .getOrElse { SearchAnswer(query, null, emptyList(), it.message ?: "This rule is not right.") }
        }
        lastSearch = answer
        // A kind with nothing in it now cannot stay chosen.
        answer?.found?.let { f -> if (f.countOf(kind) == 0) kind = SearchKind.All }
        // Music servers that search (octo-fiesta) answer a moment later.
        server = null
        if (query.isNotBlank()) {
            val number = withContext(Dispatchers.IO) { core.searchServers(query) }
            repeat(8) {
                delay(500)
                val found = withContext(Dispatchers.IO) { core.serverResults(number) }
                if (found.isNotEmpty()) { server = number to found; return@LaunchedEffect }
            }
        }
    }
    // The catalogue sources (Apple Music when signed in, plugins): one group each, each on its
    // own, once typing pauses. An answer for an older text is never shown.
    val answers = remember { SourceAnswers() }
    val sourceUi = remember { SourceSearchUi() }
    var sourceTick by remember { androidx.compose.runtime.mutableIntStateOf(0) }
    // A source's sign-in or sign-out asks it again at once (its answers are the account's now).
    val accounts = accountsKey()
    LaunchedEffect(query, accounts) {
        sourceUi.expanded.clear()
        if (query.isBlank()) {
            answers.clear()
            sourceTick++
            return@LaunchedEffect
        }
        delay(350)
        // Which sources are on now (a plugin turned on a moment ago searches too).
        val asked = Sources.searching(withContext(Dispatchers.IO) { runCatching { Sources.api.sources() }.getOrNull() } ?: Sources.list.value)
        val generation = answers.begin(asked, android.os.SystemClock.uptimeMillis())
        sourceTick++
        if (asked.isEmpty()) return@LaunchedEffect
        // The placeholders of the sources still out, 300 ms after they were asked.
        launch { delay(SourceAnswers.PLACE_AFTER_MS); sourceTick++ }
        val words = query
        // Each source on its own: a slow one does not hold back the others. A new text
        // cancels these, and an answer that still comes is for an older text: dropped.
        asked.map { source ->
            launch {
                val group = withContext(Dispatchers.IO) { runCatching { Sources.api.searchSource(source.id, words) }.getOrNull() }
                if (group != null && answers.arrive(generation, group)) sourceTick++
                else if (group == null && answers.waiting.removeAll { it.id == source.id }) sourceTick++
            }
        }.forEach { it.join() }
    }
    val sourcesShown = remember(sourceTick) { answers.shown.toList() }
    val sourcesOut = remember(sourceTick) { answers.placeholders(android.os.SystemClock.uptimeMillis()) }
    val sourcesHave = sourcesShown.any { it.hasAny() } || sourcesOut.isNotEmpty() || answers.waiting.isNotEmpty()
    val reduce = reduceMotion()
    // Off the main thread, as each letter is typed.
    val hints by produceState(emptyList<fyi.nnx.needle.core.Suggestion>(), query) {
        value = if (query.isBlank()) emptyList() else withContext(Dispatchers.IO) { runCatching { core.suggest(query, query.length.toUInt()) }.getOrDefault(emptyList()) }
    }
    val shown = answer.takeIf { query.isNotBlank() }
    val found = shown?.found
    // The kinds show while there is something to choose among (not over "Nothing for …").
    val kinds = query.isNotBlank() && shown?.error == null && found?.nothing() != true
    val wide = isWide()
    val duo = wide && LocalPageWidth.current >= 672.dp
    // How many genre tiles go across (as gridColumns(210.dp) below).
    val across = if (wide) (LocalPageWidth.current / 210.dp).toInt().coerceAtLeast(2) else 2
    val compact = compactSearchInput()
    Page("Search", pinned = true, hideHeading = compact) { padding, scroll ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            // The field and the kinds stay at the top while the results scroll.
            RemoteTyping(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) { field ->
                TextField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = { Text("Songs, albums, artists, lyrics") },
                    leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null) },
                    trailingIcon = { if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Close, contentDescription = "Clear") } },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    // The results come as it is typed; the keyboard's Search keeps the words in
                    // Recent and puts the keyboard away.
                    keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSearch = {
                        if (query.isNotBlank()) keepSearch("words", query.trim())
                        keyboard?.hide()
                    }),
                    shape = RoundedCornerShape(28.dp),
                    colors = TextFieldDefaults.colors(
                        focusedIndicatorColor = Color.Transparent,
                        unfocusedIndicatorColor = Color.Transparent,
                        focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                        unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    ),
                    modifier = field.fillMaxWidth(),
                )
            }
            // Typing a smart rule (rating >= 4, genre = "K-pop"): what can come next, with
            // the library's own names.
            if (!compact && hints.isNotEmpty()) {
                androidx.compose.foundation.lazy.LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.padding(top = 8.dp),
                ) {
                    items(hints) { h ->
                        androidx.compose.material3.SuggestionChip(
                            onClick = { query = query.substring(0, h.start.toInt()) + h.insert + query.substring(h.end.toInt().coerceAtMost(query.length)) },
                            label = { Text(h.label) },
                        )
                    }
                }
            }
            if (!compact && kinds) Box(Modifier.padding(top = 8.dp)) { SearchKinds(found, kind) { kind = it } }
            // Two genres across on a phone, more on a tablet; the rows run to the edges.
            LazyVerticalGrid(
                columns = gridColumns(210.dp),
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 32.dp + LocalBottomInset.current),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                // Under the pinned field and kinds: the list fades out under them.
                modifier = Modifier.weight(1f).fillMaxWidth().pinnedFade().then(scroll),
            ) {
                if (query.isBlank()) {
                    recentSection(recent, { query = it }, open)
                    // The rules come before the genres: one short line, so a library with many
                    // genres never puts them a long scroll away.
                    rulesSection(rules.orEmpty()) { query = it }
                    // Browse by genre: the genres with the most songs, in whole lines (three on a
                    // phone, two on a wide page); the rest are on the Genres page. By decade:
                    // the newest first, 8 at most, in whole lines. A library with only one of
                    // the two shows that one, with no switch.
                    val all = genres.orEmpty()
                    val list = all.sortedByDescending { it.songs }.take(across * if (wide) 2 else 3)
                    val years = decades.orEmpty().take(if (across > 8) 8 else 8 / across * across)
                    val byDecade = when {
                        list.isEmpty() -> true
                        years.isEmpty() -> false
                        else -> browseBy == BrowseBy.Decades
                    }
                    // Decades chosen and still read: wait for them, rather than show the
                    // genres for a moment.
                    val waiting = browseBy == BrowseBy.Decades && decadesLoad.loading
                    if (!waiting && (list.isNotEmpty() || years.isNotEmpty())) {
                        edgeToEdge(16.dp, key = "browse-title") {
                            ShelfTitle("Browse", null, switch = {
                                // 48 dp with or without the switch: the line keeps its height
                                // when the decades come a moment after the genres.
                                Box(Modifier.heightIn(min = 48.dp), contentAlignment = Alignment.Center) {
                                    if (list.isNotEmpty() && years.isNotEmpty()) BrowseSwitch(if (byDecade) BrowseBy.Decades else BrowseBy.Genres)
                                }
                                // Decades have no "All": it fades out but keeps its place, so
                                // the switch does not move under the finger.
                                if (all.size > list.size) {
                                    val shown by animateFloatAsState(if (byDecade) 0f else 1f, tween(180), label = "browse-all")
                                    Box(Modifier.graphicsLayer { alpha = shown }.then(if (byDecade) Modifier.clearAndSetSemantics { } else Modifier)) {
                                        TextButton(onClick = { open(Route.Genres) }, enabled = !byDecade) { Text("All ${all.size} ›") }
                                    }
                                }
                            })
                        }
                        // The tiles change in place, each with the short fade.
                        val gap = Modifier.padding(bottom = 12.dp)
                        if (byDecade) {
                            items(years.size, key = { "decade-" + years[it].year }) { i ->
                                GenreTile(years[i].label, years[i].artwork, Modifier.animateItem(fadeInSpec = tween(180), placementSpec = null, fadeOutSpec = null).then(gap)) {
                                    // Its rule in the field: the decade's songs show here, in Search.
                                    query = years[i].rule
                                }
                            }
                        } else {
                            items(list.size, key = { "genre-" + list[it].name }) { i ->
                                GenreTile(list[i].name, list[i].artwork, Modifier.animateItem(fadeInSpec = tween(180), placementSpec = null, fadeOutSpec = null).then(gap)) { open(Route.Genre(list[i].name)) }
                            }
                        }
                    }
                } else {
                    shown?.let { a ->
                        searchResults(a, kind, { kind = it }, rules.orEmpty(), { query = it }, recent, looksLikeRule(a.query, hints.isNotEmpty()), duo, playing, open, serverHas = server != null || sourcesHave)
                    }
                    // Also when the library itself has nothing: the server's songs are the answer then.
                    if (kind == SearchKind.All || kind == SearchKind.Songs) server?.let { (number, list) ->
                        edgeToEdge(16.dp, key = "server-title") { ShelfTitle("On your server", null) }
                        items(list.size, key = { "server-$it-" + list[it].id }, span = { GridItemSpan(maxLineSpan) }) { i ->
                            SongRow(list[i], playing == list[i].id, null, Modifier.bleed(16.dp), place = list.place(i)) {
                                core.playServerSongs(number, i.toUInt())
                                NeedleApp.instance.openPlayer.tryEmit(Unit)
                            }
                        }
                    }
                    // One group per catalogue source, under the library's own results.
                    if (kind == SearchKind.All) {
                        sourceGroups(sourcesShown, sourcesOut, sourceUi, query.takeUnless { looksLikeRule(it, hints.isNotEmpty()) }, reduce, open)
                    }
                }
            }
        }
    }
}

/** A genre as Spotify shows one: its colour from a cover of it, and the cover tilted in the corner. */
@Composable
internal fun GenreTile(name: String, art: String?, modifier: Modifier, onClick: () -> Unit) {
    val glow = coverColor(art)
    Box(
        modifier
            .fillMaxWidth()
            .heightIn(min = 100.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(Brush.linearGradient(listOf(glow, glow.copy(alpha = 0.6f))))
            .clickable(onClick = onClick),
    ) {
        Text(name, color = Color.White, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, modifier = Modifier.padding(14.dp))
        if (art != null) {
            Cover(
                art,
                Modifier
                    .align(Alignment.BottomEnd)
                    .offset(x = 14.dp, y = 10.dp)
                    .size(72.dp)
                    .graphicsLayer { rotationZ = 22f },
                RoundedCornerShape(8.dp),
            )
        }
    }
}

/** The server's mark and a short line, for a playlist the server lets you only read. */
@Composable
private fun ReadOnlyNote() {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(Icons.Rounded.Dns, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(16.dp))
        Text("Read-only on the server", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** A playlist's songs, or null once it is gone (a sync removed it): not a failure to tell. */
private fun fyi.nnx.needle.core.Needle.playlistOrGone(id: String): fyi.nnx.needle.core.PlaylistDetail? = try {
    playlistDetail(id)
} catch (error: Exception) {
    if (playlists().any { it.id == id }) throw error else null
}

/** A page whose album, artist, or playlist has gone from the library (new tags, or taken out). */
@Composable
internal fun GoneNote(text: String) {
    Text(
        text,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(32.dp),
    )
}

/**
 * Tells the core which songs show now (their library ids, from the list's row keys "id#n"), so
 * their covers are fetched before the others that wait.
 */
@Composable
fun WantCovers(state: androidx.compose.foundation.lazy.LazyListState) {
    LaunchedEffect(state) {
        androidx.compose.runtime.snapshotFlow {
            state.layoutInfo.visibleItemsInfo.mapNotNull { (it.key as? String)?.takeIf { k -> '#' in k }?.substringBefore('#')?.takeUnless { id -> id.startsWith(SourceRowPrefix) } }
        }
            .distinctUntilChanged()
            .collect { ids ->
                if (ids.isNotEmpty()) offMain { core.wantCovers(ids) }
            }
    }
}
