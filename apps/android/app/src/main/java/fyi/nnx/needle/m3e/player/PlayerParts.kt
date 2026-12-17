package fyi.nnx.needle.m3e.player

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.ui.ProgressLine
import fyi.nnx.needle.ui.SeekStyle
import fyi.nnx.needle.ui.rememberShape
import androidx.compose.foundation.border
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeDown
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Forward10
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Replay10
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.RepeatMode
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.clock
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.M3Slider
import fyi.nnx.needle.m3e.kit.MorphPlayButton
import fyi.nnx.needle.m3e.kit.SquareToggle
import fyi.nnx.needle.m3e.kit.pressSquash
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.Controls
import fyi.nnx.needle.ui.MainRowPlayerButtons
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.chosenButtons
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.ui.openAlbumOf
import fyi.nnx.needle.ui.openArtistOf
import fyi.nnx.needle.ui.openSongArtist
import fyi.nnx.needle.ui.qualityBadge
import fyi.nnx.needle.ui.rememberNotInLibrary
import fyi.nnx.needle.ui.showMessage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** Opens a page from the player: the player closes, the page opens in the open tab. */
@Composable
internal fun rememberOpenFromPlayer(): (Route) -> Unit {
    val ui = LocalPlayerUi.current
    val nav = LocalNav.current
    return remember(ui, nav) { { route: Route -> ui.close(); nav.open(route) } }
}

/**
 * The title row, the same on every look (rule 8): the title, "artist · album" (each artist, and
 * the album, a link to its page; a source's for a source's song), and the heart, a toggle that
 * goes square when on. The heart can be hidden (Settings › Appearance › Player buttons).
 */
@Composable
fun TitleRow(song: Song, modifier: Modifier = Modifier) {
    val heart = rememberHeart(song)
    val more by NeedleApp.instance.more.collectAsState()
    val open = rememberOpenFromPlayer()
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(
                song.shownTitle.ifEmpty { song.title },
                style = MaterialTheme.typography.headlineSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val linkStyle = TextLinkStyles(SpanStyle(color = MaterialTheme.colorScheme.onSurfaceVariant))
            val line = buildAnnotatedString {
                if (song.onComputer()) append("On your computer · ")
                val artists = song.artists.takeIf { it.size >= 2 }
                if (artists != null) {
                    artists.forEachIndexed { i, a ->
                        if (i > 0) append(", ")
                        withLink(LinkAnnotation.Clickable("artist$i", linkStyle) { openSongArtist(song, a, open) }) { append(a.name) }
                    }
                } else if (song.artist.isNotBlank()) {
                    withLink(LinkAnnotation.Clickable("artist", linkStyle) { openArtistOf(song, open) }) { append(song.artist) }
                }
                if (song.album.isNotBlank()) {
                    if (length > 0) append(" · ")
                    withLink(LinkAnnotation.Clickable("album", linkStyle) { openAlbumOf(song, open) }) { append(song.album) }
                }
            }
            Text(
                line,
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        val on = heart.on
        if (on != null && more.playerHeart) {
            Spacer(Modifier.width(12.dp))
            SquareToggle(
                checked = on,
                onCheckedChange = { heart.toggle() },
                icon = Icons.Rounded.FavoriteBorder,
                checkedIcon = Icons.Rounded.Favorite,
                contentDescription = if (on) "In Favorites" else "Add to Favorites",
            )
        }
    }
}

/** The heart: on, off, or null (not read yet, or a song that has no heart), and its toggle. */
class Heart(val on: Boolean?, val toggle: () -> Unit)

/**
 * The song's heart, as today's player: the library's favourite; on a source signed in with likes
 * (YouTube Music's account) a like there, in the library or not; a video's heart is its song's
 * ("Add the song to your library to keep its heart."). It changes at once; the core's answer
 * follows, or puts it back. A song on the computer has none.
 */
@Composable
fun rememberHeart(song: Song): Heart {
    val playback = NowPlaying.rememberPlayback()
    val hasOther by remember { derivedStateOf { playback.value?.otherVersion != null } }
    val version by NeedleApp.instance.libraryVersion.collectAsState()
    val notInLibrary = if (song.isVideo) !hasOther else rememberNotInLibrary(song)
    val sources by Sources.list.collectAsState()
    val likesOn = remember(sources, song.source?.id) { sources.firstOrNull { it.id == song.source?.id }?.takeIf { it.canLike } }
    var favorite by remember(song.id) { mutableStateOf<Boolean?>(null) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(song.id, version) {
        if (song.onComputer()) return@LaunchedEffect
        withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.isFavorite(song.id) }.getOrNull() }?.let { favorite = it }
    }
    // A video with no song, or a source's song outside the library with no likes: no heart.
    val shown = favorite?.takeIf { !song.onComputer() && !(song.isVideo && !hasOther) && !(notInLibrary && likesOn == null && !song.isVideo) }
    return Heart(shown) toggle@{
        val was = favorite ?: return@toggle
        if (busy) return@toggle
        busy = true
        favorite = !was
        NeedleApp.instance.scope.launch(Dispatchers.Main) {
            withContext(Dispatchers.IO) {
                runCatching<Boolean?> {
                    val core = NeedleApp.instance.core
                    val now = core.toggleFavorite(song.id)
                    if (song.isVideo && now && !core.isFavorite(song.id)) null else now
                }
            }.onSuccess {
                if (it == null) {
                    favorite = was
                    showMessage("Add the song to your library to keep its heart.")
                } else {
                    favorite = it
                    showMessage(
                        when {
                            likesOn != null && notInLibrary -> if (it) "Liked on ${likesOn.name}" else "No longer liked on ${likesOn.name}"
                            it -> "Added to favorites"
                            else -> "Taken out of favorites"
                        },
                    )
                }
            }.onFailure {
                favorite = was
                showMessage(if (likesOn != null) it.message ?: "${likesOn.name} did not take the like." else "Could not change favorites: ${it.message}")
            }
            busy = false
            NeedleApp.instance.libraryChanged()
        }
    }
}

/**
 * The wavy seek line (rule 8): it waves while playing and lies flat when paused or held; held, it
 * thickens and the time follows the finger, and the song moves when the finger lets go (a light
 * tick as the drag starts). Under it the times in even-width figures; between them the speed
 * when it is not 1×, else the song's format ("FLAC · 1,411 kbps"; held long: the exact format).
 * A song whose length is not known has no times and nothing to seek on.
 */
@Composable
fun WavySeek(speed: Float, modifier: Modifier = Modifier) {
    val playback = NowPlaying.rememberPlayback()
    val playing = NowPlaying.rememberPlaying()
    val haptic = rememberHaptic()
    var held by remember { mutableStateOf<Float?>(null) }
    // Where it was just sent: shown until the player is there, so the line never jumps back first.
    var sought by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(sought) { if (sought != null) { kotlinx.coroutines.delay(1000); sought = null } }
    val length = playback.value?.current?.duration ?: 0.0
    val unknown = length <= 0.0
    val reduce = LocalReduceMotion.current
    val style = PlayerStyle.seek
    val shown = {
        val at = NowPlaying.fraction(playback.value)
        held ?: sought?.takeIf { kotlin.math.abs(at - it) * length >= 1.5 } ?: at
    }
    val seek: (Float) -> Unit = { f ->
        if (!unknown) {
            sought = f.coerceIn(0f, 1f)
            Controls.seek(f.coerceIn(0f, 1f).toDouble() * length)
        }
    }
    val focus = remember { MutableInteractionSource() }
    val focused by focus.collectIsFocusedAsState()
    val thick by animateDpAsState(if (held != null || focused) 8.dp else 4.dp, label = "seek thickness")
    Column(modifier.fillMaxWidth()) {
        BoxWithConstraints(
            Modifier
                .fillMaxWidth()
                .height(48.dp)
                .onKeyEvent { event ->
                    val delta = when (event.key) {
                        Key.DirectionLeft -> -10.0
                        Key.DirectionRight -> 10.0
                        else -> return@onKeyEvent false
                    }
                    if (event.type == KeyEventType.KeyDown && !unknown) seek(shown() + (delta / length).toFloat())
                    !unknown
                }
                .focusable(enabled = !unknown, interactionSource = focus)
                .then(if (focused) Modifier.border(2.dp, MaterialTheme.colorScheme.primary, RoundedCornerShape(12.dp)) else Modifier)
                .pointerInput(length) {
                    detectTapGestures { seek((it.x / size.width).coerceIn(0f, 1f)) }
                }
                .pointerInput(length) {
                    detectHorizontalDragGestures(
                        onDragStart = { if (!unknown) { Haptics.tick(haptic); held = (it.x / size.width).coerceIn(0f, 1f) } },
                        onDragEnd = { held?.let(seek); held = null },
                        onDragCancel = { held = null },
                    ) { change, _ ->
                        change.consume()
                        if (!unknown) held = (change.position.x / size.width).coerceIn(0f, 1f)
                    }
                }
                .semantics {
                    contentDescription = "Seek"
                    stateDescription = if (unknown) clock(playback.value?.position ?: 0.0) else clock(shown() * length) + " of " + clock(length)
                    progressBarRangeInfo = ProgressBarRangeInfo(shown(), 0f..1f)
                    setProgress { if (unknown) false else { seek(it); true } }
                },
            contentAlignment = Alignment.CenterStart,
        ) {
            val width = constraints.maxWidth
            val song = playback.value?.current
            if (style != SeekStyle.Wave && song != null) {
                val shape = rememberShape(song, style = style)
                ProgressLine(shown(), playing, MaterialTheme.colorScheme.primary,
                    MaterialTheme.colorScheme.onSurface.copy(alpha = if (style == SeekStyle.Shape) 0.25f else 0.16f),
                    style = style, heights = shape.heights, known = shape.known, loading = shape.loading)
            } else LinearWavyProgressIndicator(
                progress = shown,
                modifier = Modifier.fillMaxWidth().height(16.dp),
                color = MaterialTheme.colorScheme.primary,
                trackColor = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.16f),
                stroke = androidx.compose.ui.graphics.drawscope.Stroke(width = with(androidx.compose.ui.platform.LocalDensity.current) { thick.toPx() }, cap = androidx.compose.ui.graphics.StrokeCap.Round),
                trackStroke = androidx.compose.ui.graphics.drawscope.Stroke(width = with(androidx.compose.ui.platform.LocalDensity.current) { thick.toPx() }, cap = androidx.compose.ui.graphics.StrokeCap.Round),
                amplitude = { if (playing && !reduce && held == null) 1f else 0f },
                wavelength = 28.dp,
            )
            // The handle: a short upright bar at the place.
            if (!unknown) Box(
                Modifier
                    .offset { IntOffset((shown() * width).roundToInt() - 2.dp.roundToPx(), 0) }
                    .size(4.dp, if (held != null) 28.dp else 22.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(MaterialTheme.colorScheme.primary),
            )
        }
        Times(speed, held?.let { it * length })
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Times(speed: Float, heldAt: Double?) {
    val playback = NowPlaying.rememberPlayback()
    val style = MaterialTheme.typography.labelLarge.tabular
    val length = playback.value?.current?.duration ?: 0.0
    val song = playback.value?.current
    val kbps by remember { derivedStateOf { playback.value?.bitrateKbps } }
    val app by NeedleApp.instance.app.collectAsState()
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        if (length > 0) Text(clock(heldAt ?: playback.value?.position ?: 0.0), style = style, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.weight(1f))
        if (speed != 1f) {
            Text(speedName(speed), style = style, color = MaterialTheme.colorScheme.primary, modifier = Modifier.semantics { contentDescription = "Speed ${speedName(speed)}" })
        } else if (app.formatChip && song != null) {
            song.qualityBadge(kbps)?.let { badge ->
                Text(
                    badge.label + badge.rate.orEmpty(),
                    style = MaterialTheme.typography.labelMedium.tabular,
                    color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.8f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier
                        .widthIn(max = 200.dp)
                        .padding(horizontal = 8.dp)
                        .combinedClickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onLongClickLabel = "Show the exact format",
                            onLongClick = { showMessage(badge.exact + badge.rate.orEmpty()) },
                            onClick = {},
                        ),
                )
            }
        }
        Spacer(Modifier.weight(1f))
        if (length > 0) Text(clock(length), style = style, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/**
 * Why the music stopped (a server that stopped answering, a file that cannot be read), or a
 * source's own sentence for 8 s while the music goes on; "No connection. Needle tries again when
 * it is back." while the sound waits for the network. One quiet line over the seek line.
 */
@Composable
fun StopLine(modifier: Modifier = Modifier) {
    val playback = NowPlaying.rememberPlayback()
    val errorNow by remember { derivedStateOf { playback.value?.let { p -> p.error?.takeIf { !p.playing || p.errorKind == "source" } } } }
    var seen by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(errorNow) {
        if (errorNow != null && playback.value?.playing == true) {
            kotlinx.coroutines.delay(8000)
            seen = errorNow
        } else if (errorNow == null) seen = null
    }
    val waiting by remember { derivedStateOf { playback.value?.waitingForNetwork == true } }
    val line = (if (waiting) "No connection. Needle tries again when it is back." else null)
        ?: errorNow?.takeIf { it != seen || playback.value?.playing != true }
    AnimatedVisibility(line != null, modifier, enter = fadeIn(), exit = fadeOut()) {
        var last by remember { mutableStateOf("") }
        if (line != null) last = line
        Text(
            last,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.error,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.fillMaxWidth().semantics { this.liveRegion = androidx.compose.ui.semantics.LiveRegionMode.Polite },
        )
    }
}

/** "Playing on your computer": the player works the computer's player and its tools only. */
@Composable
fun OnComputerChip(modifier: Modifier = Modifier) {
    Row(
        modifier
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.secondaryContainer)
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(Icons.Rounded.Computer, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSecondaryContainer)
        Text("Playing on your computer", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSecondaryContainer)
    }
}

/**
 * The main row, in the order and with the buttons chosen in Settings › Appearance › Player
 * buttons (today's `chosenButtons`: Shuffle, Previous, Play, Next, Repeat; Play always there),
 * around the big morphing Play (104 × 76 dp). "Beside play: 10 seconds" makes Previous and Next
 * jump back and ahead. Shuffle is a toggle with "Shuffle stays on", else it shuffles Up next once;
 * Repeat goes Off → All songs → This song. Toggles go square when on.
 */
@Composable
fun TransportRow(modifier: Modifier = Modifier, compactButtons: List<String>? = null) {
    val playing = NowPlaying.rememberPlaying()
    val playback = NowPlaying.rememberPlayback()
    val haptic = rememberHaptic()
    val app by NeedleApp.instance.app.collectAsState()
    val more by NeedleApp.instance.more.collectAsState()
    val jump = app.sideButtons == "jump"
    val mini = compactButtons != null
    val names = compactButtons ?: chosenButtons(more.playerButtons).filter { it in MainRowPlayerButtons }
    val position = { playback.value?.position ?: 0.0 }
    val length = playback.value?.current?.duration ?: 0.0
    BoxWithConstraints(modifier.fillMaxWidth()) {
        // Reserve a minimum touch target for every action before enlarging Play and Skip.
        val gaps = (names.size - 1).coerceAtLeast(0)
        val space = if (mini) 0.dp else if (names.size >= 4) 4.dp else 10.dp
        val extra = (maxWidth - 48.dp * names.size - space * gaps).coerceAtLeast(0.dp)
        val style = PlayerStyle.play
        val playWidth = if (mini) 48.dp + extra else when (style) {
            PlayStyle.Wide -> 48.dp + minOf(100.dp, extra)
            PlayStyle.Morph -> 48.dp + minOf(56.dp, extra * 0.65f)
            else -> 48.dp + minOf(28.dp, extra)
        }
        val skip = 48.dp + minOf(16.dp, (extra - (playWidth - 48.dp)) / 2)
        val playSize = androidx.compose.ui.unit.DpSize(playWidth, if (mini) 48.dp else minOf(76.dp, playWidth))
        Row(
            Modifier.fillMaxWidth().then(if (maxWidth < 48.dp * names.size) Modifier.horizontalScroll(rememberScrollState()) else Modifier),
            horizontalArrangement = if (names.size >= 4) Arrangement.SpaceBetween else Arrangement.spacedBy(space, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val item: @Composable (String) -> Unit = { name ->
                when (name) {
                    "previous" -> RoundButton(skip, if (jump) Icons.Rounded.Replay10 else Icons.Rounded.SkipPrevious, if (jump) "Back 10 seconds" else "Previous") {
                        Haptics.press(haptic)
                        if (jump) Controls.seek((position() - 10).coerceAtLeast(0.0)) else Controls.previous()
                    }
                    "next" -> RoundButton(skip, if (jump) Icons.Rounded.Forward10 else Icons.Rounded.SkipNext, if (jump) "Ahead 10 seconds" else "Next") {
                        Haptics.press(haptic)
                        if (jump) Controls.seek((position() + 10).let { if (length > 0) it.coerceAtMost(length) else it }) else Controls.next()
                    }
                    "play" -> {
                        val toggle: () -> Unit = { Haptics.press(haptic); Controls.toggle() }
                        val scheme = MaterialTheme.colorScheme
                        if (style == PlayStyle.Morph) MorphPlayButton(playing, toggle, size = playSize)
                        else {
                            val shape = if (style == PlayStyle.Square) RoundedCornerShape(28) else CircleShape
                            val tonal = style == PlayStyle.Tonal
                            val ring = style == PlayStyle.Ring
                            Box(
                                Modifier.size(playSize).clip(shape)
                                    .then(when {
                                        ring -> Modifier.border(2.dp, scheme.primary, shape)
                                        tonal -> Modifier.background(scheme.secondaryContainer)
                                        else -> Modifier.background(scheme.primary)
                                    })
                                    .clickable(role = Role.Button, onClick = toggle),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                    if (playing) "Pause" else "Play", Modifier.size(if (mini) 24.dp else 32.dp),
                                    tint = when { ring -> scheme.primary; tonal -> scheme.onSecondaryContainer; else -> scheme.onPrimary })
                            }
                        }
                    }
                    "shuffle" -> {
                        val stays = more.shuffleStays && !onComputer()
                        val on = playback.value?.shuffle == true
                        SquareToggle(
                            checked = stays && on,
                            onCheckedChange = {
                                Controls.shuffle()
                                showMessage(if (!stays) "Shuffled what is up next" else if (on) "Shuffle is off" else "Shuffle is on")
                            },
                            icon = Icons.Rounded.Shuffle,
                            contentDescription = if (stays) "Shuffle" else "Shuffle what is up next",
                            size = 48.dp,
                        )
                    }
                    "repeat" -> RepeatToggle(48.dp)
                }
            }
            if (style == PlayStyle.Trio) {
                val at = names.indexOf("play")
                val from = (at - 1).coerceAtLeast(0)
                val end = minOf(names.size, at + 2)
                names.take(from).forEach { item(it) }
                Row(Modifier.clip(CircleShape).background(if (mini) MaterialTheme.colorScheme.surfaceContainerLow else MaterialTheme.colorScheme.surfaceContainerHighest),
                    verticalAlignment = Alignment.CenterVertically) {
                    names.subList(from, end).forEach { item(it) }
                }
                names.drop(end).forEach { item(it) }
            } else names.forEach { item(it) }
        }
    }
}

/** Repeat: Off → All songs → This song; square while on. */
@Composable
fun RepeatToggle(size: androidx.compose.ui.unit.Dp) {
    val playback = NowPlaying.rememberPlayback()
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
        contentDescription = "Repeat: " + when (repeat) {
            RepeatMode.OFF -> "Off"
            RepeatMode.ALL -> "All songs"
            RepeatMode.ONE -> "This song"
        },
        size = size,
    )
}

@Composable
private fun RoundButton(diameter: androidx.compose.ui.unit.Dp, icon: ImageVector, label: String, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Box(
        Modifier
            .size(diameter)
            .pressSquash(interaction)
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.09f))
            .clickable(interaction, ripple(), role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Icon(icon, null, Modifier.size(30.dp)) }
}

/**
 * The tools bar (rule 8): the chosen [tools] (rememberChosenTools). A tool lights up (filled,
 * rounded square) while it is on ([lit]); a tool the playing song cannot use rests, faint, and
 * says why when pressed ([rest]); the others open the shared tool sheet.
 */
@Composable
fun ToolsBar(tools: List<Tool>, lit: (Tool) -> Boolean, onTool: (Tool) -> Unit, modifier: Modifier = Modifier, rest: (Tool) -> String? = { null }, labels: Boolean = false) {
    if (tools.isEmpty()) return
    val haptic = rememberHaptic()
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val named = labels && tools.size <= 2 && maxWidth >= 128.dp * tools.size
        Row(
            Modifier
                .fillMaxWidth()
                .height(56.dp)
                .clip(RoundedCornerShape(28.dp))
                .background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.07f))
                .then(if (maxWidth < 48.dp * tools.size + 12.dp) Modifier.horizontalScroll(rememberScrollState()) else Modifier)
                .padding(horizontal = 6.dp),
            horizontalArrangement = if (tools.size > 5) Arrangement.SpaceBetween else Arrangement.SpaceEvenly,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            tools.forEach { tool ->
                val on = lit(tool)
                val resting = rest(tool)
                val interaction = remember { MutableInteractionSource() }
                val corner by animateDpAsState(if (on) 14.dp else 24.dp, MaterialTheme.motionScheme.fastSpatialSpec(), label = "tool shape")
                Box(
                    (if (named) Modifier.weight(1f).height(48.dp) else Modifier.size(48.dp))
                        .pressSquash(interaction)
                        .clip(RoundedCornerShape(corner))
                        .background(if (on) MaterialTheme.colorScheme.primary else Color.Transparent)
                        .clickable(interaction, ripple(), role = Role.Button) {
                            Haptics.tick(haptic)
                            if (resting != null) showMessage(resting) else onTool(tool)
                        }
                        .clearAndSetSemantics { contentDescription = tool.label + if (on) ", on" else if (resting != null) ", resting" else "" },
                    contentAlignment = Alignment.Center,
                ) {
                    val tint = if (on) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurfaceVariant
                    Row(Modifier.alpha(if (resting != null) 0.38f else 1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(tool.icon, null, tint = tint)
                        if (named) Text(tool.label, color = tint, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

/**
 * The volume (Settings › Appearance › Player › Volume slider): the computer's while playing there,
 * else the phone's own music volume, in its steps (the thumb never jumps when the finger lets
 * go; a step set elsewhere moves it). A fixed volume shows, and does not move.
 */
@Composable
fun VolumeRow(modifier: Modifier = Modifier) {
    val computer = onComputer()
    val context = LocalContext.current
    val audio = remember { context.getSystemService(android.content.Context.AUDIO_SERVICE) as android.media.AudioManager }
    val stream = android.media.AudioManager.STREAM_MUSIC
    val top = remember { audio.getStreamMaxVolume(stream).coerceAtLeast(1) }
    val fixed = remember { audio.isVolumeFixed }
    fun stepOf(v: Float) = kotlin.math.round(v * top).toInt().coerceIn(0, top)
    val playback = NowPlaying.rememberPlayback()
    val pcVolume by remember { derivedStateOf { playback.value?.volume ?: 1f } }
    var held by remember { mutableStateOf<Float?>(null) }
    var step by remember { mutableIntStateOf(audio.getStreamVolume(stream)) }
    var kept by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(computer) {
        while (!computer) {
            val now = audio.getStreamVolume(stream)
            if (now != step) { step = now; kept = null }
            kotlinx.coroutines.delay(500)
        }
    }
    val phone = kept?.takeIf { stepOf(it) == step } ?: (step.toFloat() / top)
    val value = held ?: if (computer) pcVolume else phone
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.AutoMirrored.Rounded.VolumeDown, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        M3Slider(
            value = value,
            onValueChange = { v ->
                held = v
                if (computer) Controls.volume(v, final = false)
                else {
                    val want = stepOf(v)
                    if (want != step) {
                        audio.setStreamVolume(stream, want, 0)
                        step = audio.getStreamVolume(stream)
                    }
                }
            },
            onValueChangeFinished = {
                val v = held
                if (computer && v != null) Controls.volume(v, final = true)
                if (!computer && v != null) kept = v
                held = null
            },
            enabled = computer || !fixed,
            modifier = Modifier.weight(1f).padding(horizontal = 8.dp).semantics { contentDescription = "Volume" },
        )
        Icon(Icons.AutoMirrored.Rounded.VolumeUp, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
