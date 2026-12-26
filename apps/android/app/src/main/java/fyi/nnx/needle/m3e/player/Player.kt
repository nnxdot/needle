package fyi.nnx.needle.m3e.player

import fyi.nnx.needle.ui.adjusted
import androidx.compose.ui.graphics.graphicsLayer
import fyi.nnx.needle.ui.CoverBackdrop
import fyi.nnx.needle.ui.Grain
import fyi.nnx.needle.ui.shownCover
import fyi.nnx.needle.ui.showMessage
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.key
import androidx.compose.material3.TextButton
import androidx.compose.material3.Text
import androidx.compose.ui.text.style.TextOverflow
import fyi.nnx.needle.ui.LyricLine
import fyi.nnx.needle.ui.miniLyricLines
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animate
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Job
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.SwipeUpQueue
import fyi.nnx.needle.ui.VideoUi
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.ui.restNote
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import fyi.nnx.needle.ui.Tool as RestTool

/** Shared by every player surface. The video glow has its own switch. */
@Composable
internal fun PlayerBackdrop(song: Song, look: Look) {
    val app by NeedleApp.instance.app.collectAsState()
    if (PlayerStyle.backdrop && look != Look.Video) {
        if (android.os.Build.VERSION.SDK_INT >= 31 && song.shownCover != null) {
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = if (look == Look.Lyrics) 0.12f else 0.22f }) {
                CoverBackdrop(song.shownCover, Modifier.fillMaxSize(), dim = 0f, fade = false, player = true)
            }
        }
        if (app.grain > 0f) Grain(app.grain)
    }
    val glow by VideoUi.glow.collectAsState()
    if (look == Look.Video && glow) VideoGlow()
}

/**
 * The full-screen player (rule 8, drawings calm2 "Player", pages-real "Record look", more
 * "Player, light"). It sits in the playing song's colours (the shell wraps it in CoverTheme).
 * Pull down to close (the hero runs back into the bar's cookie); pull up for Up next (Settings ›
 * Player › Swipe up for Up next). On its side (a phone turned, a wide window) the look stands at
 * the left and the song's parts at the right; a phone turned with a video playing shows it full
 * screen, as today.
 */
@Composable
fun FullPlayer(onClose: () -> Unit) {
    val song = NowPlaying.rememberSong() ?: return
    val ui = LocalPlayerUi.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    var drag by remember { mutableFloatStateOf(0f) }
    var settling by remember { mutableStateOf<Job?>(null) }
    val reduce = LocalReduceMotion.current
    val closeAt = with(density) { 140.dp.toPx() }
    val upAt = with(density) { 96.dp.toPx() }
    val swipeUp by SwipeUpQueue.on.collectAsState()
    val app by NeedleApp.instance.app.collectAsState()
    val playback = NowPlaying.rememberPlayback()
    val hasOther = playback.value?.otherVersion != null
    KeepOn(app.keepScreenOnPlayer)
    // Ready before the press (DESIGN part 12): the other version's links, once for each item,
    // after a second of play while the player shows it.
    LaunchedEffect(song.id, hasOther) {
        if (!hasOther || !fyi.nnx.needle.video.VideoClock.offered() || song.onComputer()) return@LaunchedEffect
        while (true) {
            val p = NeedleApp.instance.playback.value
            if (p?.current?.id != song.id) return@LaunchedEffect
            if (p.playing && !p.loading && p.position > 1.0) {
                runCatching { NeedleApp.instance.core.readyOtherVersion() }
                return@LaunchedEffect
            }
            delay(250)
        }
    }
    val look = rememberShownLook(song)
    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
        BoxWithConstraints(
            Modifier
                .fillMaxSize()
                // Keep the gesture target still. Only the content below it follows the finger.
                .draggable(
                    rememberDraggableState { delta ->
                        // Apply deltas synchronously. A late snapTo used to cancel the return
                        // animation after release and leave the player partway down.
                        settling?.cancel()
                        drag = if (swipeUp) drag + delta else (drag + delta).coerceAtLeast(0f)
                    },
                    Orientation.Vertical,
                    onDragStopped = { velocity ->
                        settling?.cancel()
                        val released = drag
                        when {
                            released > closeAt || (released > 0f && velocity > 2500f) -> {
                                drag = 0f
                                onClose()
                            }
                            released <= 0f -> {
                                drag = 0f
                                if (swipeUp && (released < -upAt || (released < 0f && velocity < -2500f))) {
                                    ui.tool = Tool.UpNext
                                }
                            }
                            reduce -> drag = 0f
                            else -> settling = scope.launch {
                                animate(released, 0f, animationSpec = tween(190)) { value, _ -> drag = value }
                                drag = 0f
                            }
                        }
                    },
                )
                .graphicsLayer { translationY = drag.coerceAtLeast(0f) }
                .background(MaterialTheme.colorScheme.background),
        ) {
            // The song's colours, from the top down; a video's glow behind, when chosen.
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(MaterialTheme.colorScheme.surfaceContainerHigh, MaterialTheme.colorScheme.background))))
            PlayerBackdrop(song, look)
            val tall = maxHeight
            val sideways = maxWidth > maxHeight && maxWidth >= 560.dp
            // A phone on its side with the video showing: the video full screen, until it
            // stands up again (or the listener closes it while it lies on its side).
            val phoneSide = maxWidth > maxHeight && maxHeight < 540.dp
            LaunchedEffect(phoneSide, look == Look.Video, song.id) {
                if (phoneSide && look == Look.Video && VideoUi.sideClosed != song.id && !VideoUi.full.value) {
                    VideoUi.fullBySide = true
                    VideoUi.full.value = true
                } else if (!phoneSide && VideoUi.fullBySide) {
                    VideoUi.fullBySide = false
                    VideoUi.sideClosed = null
                    VideoUi.full.value = false
                }
            }
            Column(
                Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(horizontal = if (maxWidth < 380.dp) 12.dp else 20.dp).padding(bottom = if (tall >= 780.dp) 22.dp else 10.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                PlayerTop(song, onClose, Modifier)
                if (sideways) {
                    Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(32.dp), verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) { LookArea(song, look, compact = true, hero = true) }
                        SongParts(song, look, Modifier.weight(1f).widthIn(max = 520.dp), compact = tall < 560.dp, speaker = tall >= 540.dp)
                    }
                } else {
                    BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                        val room = maxHeight
                        val large = maxWidth >= 600.dp
                        Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
                            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                                LookArea(song, look, compact = false, hero = true)
                            }
                            // Keep art and transport reachable at large font scales and in split screen.
                            SongParts(song, look, Modifier.widthIn(max = 560.dp)
                                .heightIn(max = room - minOf(144.dp, room * 0.33f)),
                                compact = room < 640.dp, speaker = large)
                        }
                    }
                }
            }
        }
    }
}

/** The top row: close, the looks as a small connected group, and More. */
@Composable
internal fun PlayerTop(song: Song, onClose: (() -> Unit)?, modifier: Modifier = Modifier, queue: Boolean = false) {
    val ui = LocalPlayerUi.current
    val looks = playerLooks(song)
    val shown = rememberShownLook(song)
    Row(modifier.fillMaxWidth().height(56.dp), verticalAlignment = Alignment.CenterVertically) {
        if (onClose != null) IconButton(onClick = onClose) { Icon(Icons.Rounded.KeyboardArrowDown, if (queue) "Close Up next" else "Close the player") }
        Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
            if (queue) Text("Up next", style = MaterialTheme.typography.titleLarge)
            else ConnectedGroup(looks.map { it.label }, looks.indexOf(shown).coerceAtLeast(0), { ui.pick(looks[it], song) }, Modifier.widthIn(max = 304.dp), fill = true, check = false, compact = true)
        }
        IconButton(onClick = { ui.more = true }) { Icon(Icons.Rounded.MoreVert, "More") }
    }
}

/**
 * The look's picture in its room: the cookie cover, the record, the lyrics, the visual, or the
 * video. A change of look crossfades (shapes do not fly about: rule 9). [hero]: the full
 * player's cookie, which takes part in the hero motion; [onCover]: a tap on the cookie (the
 * pane opens the full player).
 */
@Composable
internal fun LookArea(song: Song, look: Look, compact: Boolean, hero: Boolean, onCover: (() -> Unit)? = null) {
    val reduce = LocalReduceMotion.current
    AnimatedContent(
        look,
        transitionSpec = { fadeIn(tween(if (reduce) 150 else 220, delayMillis = if (reduce) 0 else 60)) togetherWith fadeOut(tween(if (reduce) 150 else 120)) },
        contentAlignment = Alignment.Center,
        label = "look",
    ) { shown ->
        BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            val side = minOf(maxWidth, (maxHeight - 16.dp).coerceAtLeast(0.dp), if (compact) 300.dp else 420.dp)
            when (shown) {
                Look.Cover -> CoverLook(song, side, hero = hero, onTap = onCover)
                Look.Record -> RecordLook(song, side)
                Look.Lyrics -> LyricsLook(song, Modifier.fillMaxSize(), compact = compact)
                Look.Visual -> VisualLook(song, side)
                Look.Video -> VideoLook(song)
            }
        }
    }
}

/**
 * The song's parts, the same on every look: the title row, the wavy seek with its times, Play
 * with prev and next, the volume (when chosen), and the tools bar.
 */
@Composable
internal fun SongParts(
    song: Song, look: Look, modifier: Modifier = Modifier, compact: Boolean = false,
    inPane: Boolean = false, speaker: Boolean = false, showTitle: Boolean = true, tabletopDeck: Boolean = false,
) {
    val ui = LocalPlayerUi.current
    val tools = rememberToolsOn()
    val playback = NowPlaying.rememberPlayback()
    val app by NeedleApp.instance.app.collectAsState()
    val networkOutput = playback.value?.networkOutput == true
    val open = rememberOpenFromPlayer()
    fun lyrics(next: Look) {
        ui.tool = null
        if (tabletopDeck) ui.show()
        ui.pick(next, song)
    }
    // A tool the playing song cannot use rests (dim, with its one line when pressed).
    val rests = mapOf(
        Tool.Speed to restNote(RestTool.Speed),
        Tool.Eq to restNote(RestTool.Eq),
        Tool.Loop to restNote(RestTool.AbLoop),
        Tool.Speakers to restNote(RestTool.Speakers),
        Tool.Timing to restNote(RestTool.TimingEditor),
    )
    val hasChoice = look != Look.Video && !song.onComputer() && fyi.nnx.needle.video.VideoClock.offered() &&
        playback.value?.let { it.otherVersion != null || it.switchState != "none" } == true
    val lines = if (look != Look.Lyrics && !inPane && showTitle) key(song.id) { miniLyricLines(song) } else null
    val gap = when {
        compact -> 8.dp
        app.volumeSlider || speaker || hasChoice || !lines.isNullOrEmpty() -> 12.dp
        else -> 18.dp
    }
    Column(modifier.fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(gap)) {
        if (hasChoice) VersionChoice(Modifier.align(Alignment.CenterHorizontally))
        if (song.onComputer()) OnComputerChip(Modifier.align(Alignment.CenterHorizontally))
        StopLine()
        if (showTitle) Column {
            TitleRow(song)
            if (!lines.isNullOrEmpty()) CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.primary) {
                LyricLine(lines, start = true, onOpen = { lyrics(Look.Lyrics) })
            }
        }
        WavySeek(tools.speed)
        TransportRow()
        if (song.onComputer() || app.volumeSlider) VolumeRow()
        ToolsBar(
            rememberChosenTools(song).filterNot { inPane && it.hasSection },
            lit = { tool ->
                when (tool) {
                    Tool.Lyrics -> !tabletopDeck && ui.tool != Tool.UpNext && look == Look.Lyrics
                    Tool.Speed -> tools.tempo.adjusted && rests[tool] == null
                    Tool.Eq -> tools.eq
                    Tool.Sleep -> tools.sleep != null
                    Tool.Speakers -> networkOutput || onComputer()
                    Tool.Loop -> tools.loop.isNotEmpty()
                    Tool.Video -> look == Look.Video
                    Tool.UpNext -> ui.tool == Tool.UpNext
                    Tool.Timing -> false
                }
            },
            onTool = { tool ->
                when (tool) {
                    Tool.Lyrics -> lyrics(if (!tabletopDeck && ui.tool != Tool.UpNext && look == Look.Lyrics) Look.Cover else Look.Lyrics)
                    Tool.UpNext -> {
                        if (tabletopDeck) ui.show()
                        ui.tool = Tool.UpNext
                    }
                    Tool.Timing -> open(Route.Timing(song.id))
                    Tool.Loop -> if (song.onComputer()) loopStep(song.id) else ui.tool = tool
                    else -> ui.tool = tool
                }
            },
            rest = { rests[it] },
            labels = inPane,
        )
        if (speaker) TextButton(
            onClick = { rests[Tool.Speakers]?.let { showMessage(it) } ?: run { ui.tool = Tool.Speakers } },
            modifier = Modifier.align(Alignment.CenterHorizontally),
        ) {
            Icon(Tool.Speakers.icon, "Play on")
            Text(speakerInUse(), Modifier.padding(start = 8.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
