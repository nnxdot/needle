package fyi.nnx.needle.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Ease
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.R
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.roundToInt

/*
 * Your year in music (YEAR-STORY.md, design/year-story.html): seven pages that grow out of the
 * History card and close back into it. Its own look in the Glass and the Material styles alike:
 * off-black, the year's colours, Bricolage Grotesque and Inter, one accent (amber).
 */

internal val StoryAmber = Color(0xFFE2B46C)
internal val StoryInk = Color(0xFF0F0D0C)
internal val StoryPaper = Color(0xFFF3F1EE)

/** The drawing's strong ease-out (`--out`). */
internal val StoryOut = CubicBezierEasing(.23f, 1f, .32f, 1f)

/** Open and close, from the card and back (`cubic-bezier(.32,.72,0,1)`). */
private val StoryDrawer = CubicBezierEasing(.32f, .72f, 0f, 1f)

/** How long each page's clock runs; the last one stays until closed. */
internal val StoryDurations = intArrayOf(3600, 4600, 4400, 4600, 4800, 6500, 7000)

internal val StoryDisplay = FontFamily(
    Font(R.font.bricolagegrotesque_800, FontWeight.ExtraBold),
    Font(R.font.bricolagegrotesque_800, FontWeight.Bold),
    Font(R.font.bricolagegrotesque_600, FontWeight.SemiBold),
)
internal val StoryText = FontFamily(
    Font(R.font.inter_400, FontWeight.Normal),
    Font(R.font.inter_500, FontWeight.Medium),
    Font(R.font.inter_600, FontWeight.SemiBold),
    Font(R.font.inter_700, FontWeight.Bold),
)

/** Dp per the drawing's pixel: the drawing's phone is 282 wide; a bigger story scales up. */
internal val LocalStoryUnit = staticCompositionLocalOf { 1f }

/** The drawing's `n` px as dp. */
@Composable
internal fun sdp(n: Float): Dp = (n * LocalStoryUnit.current).dp

/** The drawing's `n` px as text: large text grows a little, never past what the pages hold. */
@Composable
internal fun ssp(n: Float): TextUnit {
    val density = LocalDensity.current
    val grow = density.fontScale.coerceIn(1f, 1.15f)
    return with(density) { (n * LocalStoryUnit.current * grow).dp.toSp() }
}

/**
 * One clock per page: the progress bar's. Everything on a page reads [t] (ms on the page) in
 * its draw phase, so holding stops the bar, the page's motion, the physics, and the confetti at
 * once, and nothing recomposes per frame.
 */
@Stable
internal class StoryClock {
    var page by mutableIntStateOf(0)
        private set
    /** Each showing of a page, so showing the same page again plays it again. */
    var visit by mutableIntStateOf(0)
        private set
    var t by mutableFloatStateOf(0f)
    /** ms since the story opened, paused with it: the loops (aurora, marquee, records). */
    var all by mutableFloatStateOf(0f)
    /** Held by a finger: everything stops and the top fades. */
    var held by mutableStateOf(false)
    /** Paused without the fade: a pull down, a bubble in hand, the Space key. */
    var quiet by mutableStateOf(false)
    var away by mutableStateOf(false)
    val paused: Boolean get() = held || quiet || away
    private val frozen = HashMap<Int, Float>()

    fun show(i: Int) {
        frozen[visit] = t
        held = false
        quiet = false
        page = i.coerceIn(0, StoryDurations.lastIndex)
        t = 0f
        visit++
    }

    /** A page's own time: the clock while it shows, still once it leaves. */
    fun timeOf(visit: Int): Float = if (visit == this.visit) t else frozen[visit] ?: 0f
}

/** Where the story comes from and goes back to: each card says where it is. */
object YearStoryUi {
    val request = MutableStateFlow<StoryRequest?>(null)
    /** The cards' places in the window, by name. */
    val origins = mutableStateMapOf<String, Rect>()
    private var serial = 0L
    fun open(year: Int, from: String) {
        request.value = StoryRequest(year, from, ++serial)
    }
}

class StoryRequest(val year: Int, val from: String, val serial: Long)

/** Over the whole app, the player too: the story while one is open. */
@Composable
fun YearStoryHost() {
    val request by YearStoryUi.request.collectAsState()
    val r = request ?: return
    key(r.serial) { StoryOverlay(r) { if (YearStoryUi.request.value?.serial == r.serial) YearStoryUi.request.value = null } }
}

/** A rounded rectangle anywhere in the layer: the story seen through the card's frame. */
private class FrameShape(val rect: Rect, val corner: Float) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density) =
        Outline.Rounded(RoundRect(rect, CornerRadius(corner)))
}

@Composable
private fun StoryOverlay(request: StoryRequest, gone: () -> Unit) {
    val reduce = reduceMotion()
    val tv = isTv()
    val density = LocalDensity.current
    val context = androidx.compose.ui.platform.LocalContext.current
    val scope = rememberCoroutineScope()
    val story by rememberLoaded(request.year, cache = false) { loadStory(request.year) }
    val clock = remember { StoryClock() }
    val savePicture = rememberSaveStory()
    val open = remember { Animatable(0f) }
    var closing by remember { mutableStateOf(false) }
    // The pull down, in px: the story follows the finger.
    var pull by remember { mutableFloatStateOf(0f) }
    var hostAt by remember { mutableStateOf(Offset.Zero) }

    LaunchedEffect(Unit) {
        open.animateTo(1f, tween(if (reduce) 200 else 450, easing = if (reduce) LinearEasing else StoryDrawer))
    }
    fun close() {
        if (closing) return
        closing = true
        clock.held = false
        scope.launch {
            open.animateTo(0f, tween(if (reduce) 200 else 380, easing = if (reduce) LinearEasing else StoryDrawer))
            gone()
        }
    }
    fun next() = if (clock.page == StoryDurations.lastIndex) close() else clock.show(clock.page + 1)
    fun back() = clock.show(clock.page - 1)

    BackHandler(enabled = !closing) { close() }
    // Away from the app, the story waits.
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        val watch = LifecycleEventObserver { _, _ -> clock.away = !lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) }
        lifecycle.addObserver(watch)
        onDispose { lifecycle.removeObserver(watch) }
    }
    // The clock: one bar per page; when it fills, the next page shows.
    LaunchedEffect(story != null) {
        if (story == null) return@LaunchedEffect
        var last = withFrameNanos { it }
        while (true) {
            val now = withFrameNanos { it }
            val dt = ((now - last) / 1_000_000f).coerceAtMost(64f)
            last = now
            if (!clock.paused && !closing) {
                clock.t += dt
                clock.all += dt
                if (clock.page < StoryDurations.lastIndex && clock.t >= StoryDurations[clock.page]) clock.show(clock.page + 1)
            }
        }
    }
    LaunchedEffect(story) { story?.let { playUnderStory(it) } }

    val pal = story?.palettes?.getOrNull(clock.page) ?: listOf(StoryInk, StoryInk, StoryInk)
    val c1 by animateColorAsState(pal.getOrElse(0) { StoryInk }, tween(900, easing = Ease), label = "c1")
    val c2 by animateColorAsState(pal.getOrElse(1) { StoryInk }, tween(900, easing = Ease), label = "c2")
    val c3 by animateColorAsState(pal.getOrElse(2) { StoryInk }, tween(900, easing = Ease), label = "c3")
    val colors = { Triple(c1, c2, c3) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }

    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .onGloballyPositioned { hostAt = it.positionInWindow() }
            .focusLayer()
            .onPreviewKeyEvent { e ->
                if (e.type != KeyEventType.KeyDown || closing) return@onPreviewKeyEvent false
                when (e.key) {
                    Key.DirectionRight -> { next(); true }
                    Key.DirectionLeft -> { back(); true }
                    Key.Spacebar -> { clock.quiet = !clock.quiet; true }
                    Key.Escape -> { close(); true }
                    else -> false
                }
            },
    ) {
        val w = constraints.maxWidth.toFloat()
        val h = constraints.maxHeight.toFloat()
        // A phone standing up: the whole screen. Wider (a tablet, an open foldable, a TV, a
        // phone on its side): a column in the window, 9:19.5, arrows beside it.
        val column = maxWidth >= 600.dp || maxWidth > maxHeight
        val frame = with(density) {
            if (!column) Rect(0f, 0f, w, h) else {
                val fh = minOf(h - (if (maxHeight < 500.dp) 16.dp else 64.dp).toPx(), 900.dp.toPx())
                val fw = fh * 9f / 19.5f
                Rect(Offset((w - fw) / 2, (h - fh) / 2), Size(fw, fh))
            }
        }
        val card = YearStoryUi.origins[request.from]?.translate(-hostAt)
            ?: Rect(frame.center, 0f).inflate(frame.width / 3)
        val cardCorner = with(density) { 18.dp.toPx() }
        val restCorner = with(density) { if (column) 24.dp.toPx() else 0f }
        // As wide as the drawing's 282 allows, and as tall as its 602 allows (a short phone).
        val bars = if (column) 0 else WindowInsets.statusBars.getTop(density) + WindowInsets.navigationBars.getBottom(density)
        val unit = with(density) { minOf(frame.width.toDp().value / 282f, (frame.height - bars).toDp().value / 602f) }.coerceIn(0.7f, 1.45f)

        // Behind: the page dims (a phone), or a dark scrim in the page's colours (a column).
        Box(
            Modifier
                .fillMaxSize()
                .pointerInput(Unit) { detectTapGestures { } }
                .drawBehind {
                    val p = open.value
                    if (!column) {
                        val undim = 1f - (pull / size.height).coerceIn(0f, 1f)
                        drawRect(Color.Black.copy(alpha = 0.6f * p * undim))
                    } else {
                        drawRect(StoryInk.copy(alpha = 0.86f * p))
                        val (a, b, c) = colors()
                        drawCircle(Brush.radialGradient(listOf(a.copy(alpha = .3f * p), Color.Transparent), Offset(size.width * .2f, size.height * .3f), size.minDimension * .7f), size.minDimension * .7f, Offset(size.width * .2f, size.height * .3f))
                        drawCircle(Brush.radialGradient(listOf(b.copy(alpha = .3f * p), Color.Transparent), Offset(size.width * .8f, size.height * .7f), size.minDimension * .7f), size.minDimension * .7f, Offset(size.width * .8f, size.height * .7f))
                        drawCircle(Brush.radialGradient(listOf(c.copy(alpha = .18f * p), Color.Transparent), Offset(size.width * .5f, size.height * .1f), size.minDimension * .5f), size.minDimension * .5f, Offset(size.width * .5f, size.height * .1f))
                    }
                },
        )

        // The story: drawn at its full size, seen through a frame that grows from the card.
        Box(
            Modifier
                .fillMaxSize()
                .graphicsLayer {
                    val p = open.value
                    val y = pull.coerceAtLeast(0f)
                    translationY = pull * p
                    val s = 1f - (minOf(y, 400.dp.toPx()) / 2000.dp.toPx()) * p
                    scaleX = s
                    scaleY = s
                    transformOrigin = TransformOrigin(frame.center.x / size.width, frame.center.y / size.height)
                    val dragCorner = minOf(28.dp.toPx(), y / 120.dp.toPx() * 28.dp.toPx())
                    shape = FrameShape(lerp(card, frame, p), lerp(cardCorner, restCorner + dragCorner, p))
                    clip = true
                    alpha = when {
                        reduce -> p
                        closing -> lerp(.6f, 1f, p)
                        else -> 1f
                    }
                },
        ) {
            Box(Modifier.fillMaxSize().background(StoryInk))
            val frameSize = with(density) { androidx.compose.ui.unit.DpSize(frame.width.toDp(), frame.height.toDp()) }
            StoryBackdrop(colors, clock, reduce, Modifier.offset { IntOffset(frame.left.roundToInt(), frame.top.roundToInt()) }.size(frameSize))
            CompositionLocalProvider(LocalStoryUnit provides unit) {
                Box(
                    Modifier
                        .offset { IntOffset(frame.left.roundToInt(), frame.top.roundToInt()) }
                        .size(with(density) { frame.width.toDp() }, with(density) { frame.height.toDp() })
                        .focusRequester(focus)
                        .focusable()
                        .storyGestures(clock, tv, { closing }, { pull }, { pull = it }, ::next, ::back, ::close, frame.height, scope),
                ) {
                    val s = story
                    if (s != null) {
                        val top = if (column) 0.dp else with(density) { WindowInsets.statusBars.getTop(this).toDp() }
                        val foot = if (column) 0.dp else with(density) { WindowInsets.navigationBars.getBottom(this).toDp() }
                        StoryPages(s, clock, reduce, tv, Modifier.fillMaxSize().padding(top = top, bottom = foot), { shareStory(context, s.year) }, { savePicture(s.year) })
                        StoryChrome(clock, Modifier.padding(top = top), ::close)
                    }
                }
            }
        }
        if (column) {
            val alpha = open.value
            val gap = with(density) { 16.dp.toPx() }
            val size = with(density) { 44.dp.toPx() }
            StoryArrow(
                Icons.AutoMirrored.Rounded.KeyboardArrowLeft, "Back",
                Modifier.offset { IntOffset((frame.left - gap - size).roundToInt(), (frame.center.y - size / 2).roundToInt()) }.graphicsLayer { this.alpha = alpha },
            ) { back() }
            StoryArrow(
                Icons.AutoMirrored.Rounded.KeyboardArrowRight, "Next",
                Modifier.offset { IntOffset((frame.right + gap).roundToInt(), (frame.center.y - size / 2).roundToInt()) }.graphicsLayer { this.alpha = alpha },
            ) { next() }
        }
    }
}

/** A 44 dp round button beside the column. */
@Composable
private fun StoryArrow(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, modifier: Modifier, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier
            .size(44.dp)
            .pressScale(interaction, ButtonPress, 22.dp)
            .clip(CircleShape)
            .background(StoryPaper.copy(alpha = .14f))
            .clickable(interaction, null, onClickLabel = label, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, contentDescription = label, tint = StoryPaper) }
}

/**
 * Tap the right two thirds: next (on the last page, close). The left third: back. Hold 180 ms:
 * pause. Pull down: the story follows the finger and closes past 22 % of its height or when
 * thrown faster than 0.5 dp/ms; else it springs back. A touch something inside took (a button, a
 * bubble) is not a story touch. A TV has no pull.
 */
private fun Modifier.storyGestures(
    clock: StoryClock,
    tv: Boolean,
    closing: () -> Boolean,
    pull: () -> Float,
    setPull: (Float) -> Unit,
    next: () -> Unit,
    back: () -> Unit,
    close: () -> Unit,
    height: Float,
    scope: kotlinx.coroutines.CoroutineScope,
): Modifier = pointerInput(tv, height) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = true)
        if (closing()) return@awaitEachGesture
        val start = down.position
        val ys = ArrayList<Pair<Long, Float>>()
        ys += down.uptimeMillis to start.y
        var pulling = false
        var held = false
        var lifted: androidx.compose.ui.input.pointer.PointerInputChange? = null
        val slop = 10.dp.toPx()
        fun track(c: androidx.compose.ui.input.pointer.PointerInputChange) {
            ys += c.uptimeMillis to c.position.y
            if (ys.size > 8) ys.removeAt(0)
            val dx = c.position.x - start.x
            val dy = c.position.y - start.y
            if (!pulling && !tv && dy > slop && dy > 1.2f * abs(dx)) {
                pulling = true
                clock.quiet = true
            }
            if (pulling) {
                c.consume()
                // Up past where it started: a little give, no more.
                val k = 24.dp.toPx()
                setPull(if (dy > 0) dy else -k * ln(1f - dy / k))
            }
        }
        val early = withTimeoutOrNull(180) {
            while (true) {
                val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: continue
                if (!c.pressed) { lifted = c; break }
                track(c)
                if (pulling) break
            }
        }
        if (early == null && lifted == null && !pulling) {
            held = true
            clock.held = true
        }
        while (lifted == null) {
            val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
            if (!c.pressed) { lifted = c; break }
            track(c)
        }
        val up = lifted
        when {
            pulling -> {
                val now = up?.uptimeMillis ?: ys.last().first
                val recent = ys.filter { now - it.first < 80 }
                val rested = now - ys.last().first > 50
                val v = if (recent.size > 1 && !rested) (recent.last().second - recent.first().second) / maxOf(1L, recent.last().first - recent.first().first) else 0f
                if (pull() > .22f * height || v > .5f.dp.toPx()) {
                    clock.held = false
                    close()
                } else {
                    clock.held = false
                    clock.quiet = false
                    val from = pull()
                    scope.launch {
                        animate(from, 0f, animationSpec = spring(dampingRatio = .72f, stiffness = 420f)) { value, _ -> setPull(value) }
                    }
                }
            }
            held -> clock.held = false
            up != null && !up.isConsumed -> {
                up.consume()
                if (start.x < size.width / 3f) back() else next()
            }
        }
    }
}

/** The bars, then the pill and the close X. Both fade while a finger holds the story. */
@Composable
private fun StoryChrome(clock: StoryClock, modifier: Modifier, close: () -> Unit) {
    val shown by animateFloatAsState(if (clock.held) 0f else 1f, tween(200, easing = StoryOut), label = "chrome")
    Box(modifier.fillMaxWidth().graphicsLayer { alpha = shown }) {
        Row(Modifier.fillMaxWidth().padding(start = sdp(14f), end = sdp(14f), top = sdp(14f)), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            repeat(StoryDurations.size) { i ->
                Box(
                    Modifier
                        .weight(1f)
                        .height(3.dp)
                        .clip(RoundedCornerShape(2.dp))
                        .background(StoryPaper.copy(alpha = .25f))
                        .drawBehind {
                            val f = when {
                                i < clock.page -> 1f
                                i == clock.page -> (clock.t / StoryDurations[i]).coerceIn(0f, 1f)
                                else -> 0f
                            }
                            if (f > 0f) drawRect(StoryPaper, size = size.copy(width = size.width * f))
                        },
                )
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(start = sdp(12f), end = sdp(6f), top = sdp(24f)),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            NowPlayingPill(clock, Modifier.weight(1f, fill = false).padding(end = 8.dp))
            Box(
                Modifier
                    .size(44.dp)
                    .clip(CircleShape)
                    .clickable(onClickLabel = "Close", onClick = close)
                    .semantics { contentDescription = "Close" },
                contentAlignment = Alignment.Center,
            ) {
                Canvas(Modifier.size(14.dp)) {
                    val stroke = 2.dp.toPx()
                    drawLine(StoryPaper, Offset(0f, 0f), Offset(size.width, size.height), stroke, StrokeCap.Round)
                    drawLine(StoryPaper, Offset(size.width, 0f), Offset(0f, size.height), stroke, StrokeCap.Round)
                }
            }
        }
    }
}

/**
 * The song that plays, in a small pill: its cover turning, the song, the artist. It changes
 * width on a spring when the song changes. Nothing while nothing plays.
 */
@Composable
private fun NowPlayingPill(clock: StoryClock, modifier: Modifier) {
    val playback by NeedleApp.instance.playback.collectAsState()
    val song = playback?.current ?: return
    val reduce = reduceMotion()
    Box(
        modifier
            .height(sdp(30f))
            .clip(RoundedCornerShape(50))
            .background(StoryInk.copy(alpha = .55f))
            .drawBehind {
                drawRoundRect(StoryPaper.copy(alpha = .14f), cornerRadius = CornerRadius(size.height / 2), style = androidx.compose.ui.graphics.drawscope.Stroke(1.dp.toPx()))
            }
            .animateContentSizeSpring()
            .semantics(mergeDescendants = true) { contentDescription = "Playing ${song.title} by ${song.artist}" },
    ) {
        AnimatedContent(
            song.id,
            transitionSpec = {
                (fadeIn(tween(350, easing = StoryOut)) + androidx.compose.animation.slideInVertically(tween(350, easing = StoryOut)) { it / 5 }) togetherWith fadeOut(tween(150))
            },
            label = "pill",
        ) { _ ->
            Row(Modifier.padding(start = 3.dp, end = 10.dp).fillMaxHeight(), verticalAlignment = Alignment.CenterVertically) {
                Cover(
                    song.shownCover,
                    Modifier.size(sdp(24f)).graphicsLayer { if (!reduce) rotationZ = (clock.all / 6000f * 360f) % 360f },
                    CircleShape,
                    seed = song.album + song.artist,
                )
                Spacer(Modifier.size(7.dp))
                Text(song.title, color = StoryPaper, fontFamily = StoryText, fontWeight = FontWeight.SemiBold, fontSize = ssp(11f), maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = sdp(120f)))
                Spacer(Modifier.size(7.dp))
                Text(song.artist, color = StoryPaper.copy(alpha = .65f), fontFamily = StoryText, fontWeight = FontWeight.Medium, fontSize = ssp(11f), maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = sdp(80f)))
            }
        }
    }
}

/** Width follows the content on a spring with a little overshoot (`cubic-bezier(.34,1.3,.64,1)`). */
private fun Modifier.animateContentSizeSpring(): Modifier = animateContentSize(spring(dampingRatio = .62f, stiffness = 520f))

/** The pages, each coming in from 103 % (0.32 s) while the last fades to 98 % (0.2 s). */
@Composable
private fun StoryPages(
    story: StoryData,
    clock: StoryClock,
    reduce: Boolean,
    tv: Boolean,
    modifier: Modifier,
    share: () -> Unit,
    save: () -> Unit,
) {
    AnimatedContent(
        clock.page to clock.visit,
        modifier,
        transitionSpec = {
            if (reduce) fadeIn(tween(200)) togetherWith fadeOut(tween(200))
            else (fadeIn(tween(320, easing = StoryOut)) + scaleIn(tween(320, easing = StoryOut), initialScale = 1.03f)) togetherWith
                (fadeOut(tween(200, easing = Ease)) + scaleOut(tween(200, easing = Ease), targetScale = .98f))
        },
        label = "page",
    ) { (page, visit) ->
        val time = { clock.timeOf(visit) }
        val scene = StoryScene(story, time, { clock.all }, reduce, tv, clock, LocalStoryUnit.current)
        Box(Modifier.fillMaxSize()) {
            when (page) {
                0 -> IntroPage(scene)
                1 -> HoursPage(scene)
                2 -> MonthsPage(scene)
                3 -> ArtistPage(scene)
                4 -> SongsPage(scene)
                5 -> SoundPage(scene)
                else -> SharePage(scene, share, save)
            }
        }
    }
}

/** What a page needs: the data, its own time, the loops' time, and the story's state. */
@Stable
internal class StoryScene(
    val story: StoryData,
    val time: () -> Float,
    val loop: () -> Float,
    val reduce: Boolean,
    val tv: Boolean,
    val clock: StoryClock,
    /** Dp per the drawing's pixel. */
    val unit: Float,
)

/** A card's place in the window, kept while it shows. */
fun Modifier.storyOrigin(name: String): Modifier = onGloballyPositioned { YearStoryUi.origins[name] = it.boundsInWindow() }
