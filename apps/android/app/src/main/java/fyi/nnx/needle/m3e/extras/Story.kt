package fyi.nnx.needle.m3e.extras

import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.kit.CookieCover
import androidx.compose.runtime.CompositionLocalProvider
import fyi.nnx.needle.ui.LocalStoryUnit
import fyi.nnx.needle.ui.StoryScene
import fyi.nnx.needle.ui.SoundPage
import androidx.compose.foundation.focusable
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.IosShare
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.blendedScheme
import fyi.nnx.needle.m3e.coverScheme
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.m3e.wide
import fyi.nnx.needle.ui.StoryData
import fyi.nnx.needle.ui.StoryRequest
import fyi.nnx.needle.ui.YearStoryUi
import fyi.nnx.needle.ui.hoursWord
import fyi.nnx.needle.ui.loadStory
import fyi.nnx.needle.ui.number
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.playUnderStory
import fyi.nnx.needle.ui.playYearTop
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.rememberSaveStory
import fyi.nnx.needle.ui.saveYearPlaylist
import fyi.nnx.needle.ui.shareStory
import kotlinx.coroutines.launch

/*
 * Your year in music (drawing more "Year story, page 2: hours" and "page 4: top artist"): seven
 * pages (intro, hours, days, top artist, top songs, your sound, share), dark, each page in its
 * own colours from the year (the core's palettes, as a full tonal scheme). The one place type
 * goes wide. Tap the right for next, the left for back; hold to pause; pull down to close.
 * No cookie: nothing here is "what's playing".
 */

/** How long each page's clock runs; the last one stays until closed. */
private val PageTimes = intArrayOf(3600, 5200, 5000, 5200, 5600, 6200, 0)

/** The drawing's strong ease out, for things that arrive. */
private val Arrive = CubicBezierEasing(.23f, 1f, .32f, 1f)

/** One clock for the open page: the progress bars, the page's motion and the pause all read it. */
private typealias PageClock = fyi.nnx.needle.ui.StoryClock

/** Over the whole app, the player too: the story while one is open (`YearStoryUi.open`). */
@Composable
fun YearStoryHost() {
    val request by YearStoryUi.request.collectAsState()
    val r = request ?: return
    key(r.serial) { Story(r) { if (YearStoryUi.request.value?.serial == r.serial) YearStoryUi.request.value = null } }
}

@OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)
@Composable
@Suppress("DEPRECATION") // the navigation bar's colour, for the story's clear bars
private fun Story(request: StoryRequest, gone: () -> Unit) {
    val reduce = LocalReduceMotion.current
    val context = LocalContext.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val storyLoad = rememberLoaded(request.year, cache = false) { loadStory(request.year) }
    val story by storyLoad
    val clock = remember { PageClock() }
    val focus = remember { FocusRequester() }
    LaunchedEffect(focus) { focus.requestFocus() }
    val savePicture = rememberSaveStory()
    val open = remember { Animatable(0f) }
    var closing by remember { mutableStateOf(false) }
    // The pull down, in px: the story follows the finger.
    val pull = remember { Animatable(0f) }
    LaunchedEffect(Unit) { open.animateTo(1f, tween(if (reduce) 200 else 420, easing = Arrive)) }
    fun close() {
        if (closing) return
        closing = true
        scope.launch {
            open.animateTo(0f, tween(if (reduce) 160 else 300))
            gone()
        }
    }
    fun next() = if (clock.page == PageTimes.lastIndex) close() else clock.show(clock.page + 1)
    fun back() = clock.show(clock.page - 1)
    BackHandler(enabled = !closing) { close() }
    // Away from the app, the story waits.
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        val watch = LifecycleEventObserver { _, _ -> clock.away = !lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) }
        lifecycle.addObserver(watch)
        onDispose { lifecycle.removeObserver(watch) }
    }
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
                val time = PageTimes[clock.page]
                if (time > 0 && clock.t >= time) clock.show(clock.page + 1)
            }
        }
    }
    LaunchedEffect(story) { story?.let { playUnderStory(it) } }
    // The page's colours as a whole dark scheme; it fades into the next page's.
    val seed = story?.palettes?.getOrNull(clock.page)?.firstOrNull() ?: Color(0xFF4F7D6B)
    val scheme = blendedScheme(remember(seed) { coverScheme(seed.toArgb(), dark = true) })
    // The story is dark in the light theme too: the phone's bars go clear with light icons while
    // it is open, and come back as they were after.
    val view = androidx.compose.ui.platform.LocalView.current
    DisposableEffect(view) {
        val window = (view.context as? android.app.Activity)?.window
        val bars = window?.let { androidx.core.view.WindowCompat.getInsetsController(it, view) }
        val lightStatus = bars?.isAppearanceLightStatusBars
        val lightNav = bars?.isAppearanceLightNavigationBars
        val navColor = window?.navigationBarColor
        bars?.isAppearanceLightStatusBars = false
        bars?.isAppearanceLightNavigationBars = false
        if (window != null) window.navigationBarColor = android.graphics.Color.TRANSPARENT
        onDispose {
            lightStatus?.let { bars.isAppearanceLightStatusBars = it }
            lightNav?.let { bars.isAppearanceLightNavigationBars = it }
            if (window != null && navColor != null) window.navigationBarColor = navColor
        }
    }
    MaterialTheme(colorScheme = scheme, typography = MaterialTheme.typography, shapes = MaterialTheme.shapes) {
    // Text with no colour of its own takes the page's, not the app's (dark text in the light theme).
    androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides scheme.onSurface) {
        BoxWithConstraints(
            Modifier
                .fillMaxSize()
                .onPreviewKeyEvent { event ->
                    if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                    when (event.key) {
                        Key.DirectionRight -> next()
                        Key.DirectionLeft -> back()
                        Key.Spacebar -> clock.quiet = !clock.quiet
                        Key.Escape -> close()
                        else -> return@onPreviewKeyEvent false
                    }
                    true
                }
                .focusRequester(focus)
                .focusable()
                .graphicsLayer { alpha = open.value }
                .background(Color.Black.copy(alpha = 0.7f))
                .pointerInput(Unit) { awaitEachGesture { awaitFirstDown(requireUnconsumed = false) } },
            contentAlignment = Alignment.Center,
        ) {
            // A phone standing up: the whole screen. Wider: a column in the window, 9:19.5.
            val column = maxWidth >= 600.dp || maxWidth > maxHeight
            val origin = remember(request.serial) { YearStoryUi.origins[request.from] }
            var frameAt by remember { mutableStateOf(Offset.Zero) }
            val frame = if (column) Modifier.fillMaxHeight(0.94f).aspectRatio(9f / 19.5f).clip(RoundedCornerShape(28.dp)) else Modifier.fillMaxSize()
            val heightPx = with(density) { maxHeight.toPx() }
            if (column && maxWidth - maxHeight * (0.94f * 9f / 19.5f) >= 160.dp && !clock.held) {
                IconButton(
                    onClick = ::back,
                    enabled = clock.page > 0,
                    modifier = Modifier.align(Alignment.CenterStart).padding(start = 16.dp),
                ) { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowLeft, "Previous page", Modifier.size(32.dp)) }
                IconButton(
                    onClick = ::next,
                    modifier = Modifier.align(Alignment.CenterEnd).padding(end = 16.dp),
                ) { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, if (clock.page == PageTimes.lastIndex) "Finish" else "Next page", Modifier.size(32.dp)) }
            }
            Box(
                frame
                    .onGloballyPositioned { frameAt = it.positionInWindow() }
                    .graphicsLayer {
                        val p = open.value
                        val card = origin?.takeIf { !reduce && !it.isEmpty && size.width > 0f && size.height > 0f }
                        val y = pull.value.coerceAtLeast(0f)
                        val shrink = 1f - (y / heightPx).coerceIn(0f, 1f) * 0.12f
                        val t = if (card == null) 0f else 1f - p
                        scaleX = (1f + t * ((card?.width ?: size.width) / size.width.coerceAtLeast(1f) - 1f)) * shrink
                        scaleY = (1f + t * ((card?.height ?: size.height) / size.height.coerceAtLeast(1f) - 1f)) * shrink
                        translationX = t * ((card?.center?.x ?: 0f) - frameAt.x - size.width / 2)
                        translationY = y + t * ((card?.center?.y ?: 0f) - frameAt.y - size.height / 2)
                        if (y > 0f || t > 0f) {
                            shape = RoundedCornerShape(28.dp)
                            clip = true
                        }
                    }
                    .background(scheme.surface)
                    .drawBehind {
                        // A soft light of the page's colour from the top, as in the drawing.
                        drawRect(Brush.radialGradient(listOf(scheme.primaryContainer, scheme.surface), Offset(size.width * 0.3f, size.height * 0.08f), size.maxDimension * 0.75f))
                    }
                    .storyGestures(clock, { closing }, pull, heightPx, scope, ::next, ::back, ::close),
            ) {
                val s = story
                Column(Modifier.fillMaxSize().then(if (column) Modifier else Modifier.statusBarsPadding().navigationBarsPadding())) {
                    Top(clock, s?.year ?: request.year, ::close)
                    Box(Modifier.weight(1f).fillMaxWidth()) {
                        if (s == null) {
                            if (storyLoad.failed) Text("Could not read your year.", color = scheme.onSurfaceVariant, modifier = Modifier.align(Alignment.Center))
                            else LoadingIndicator(Modifier.align(Alignment.Center))
                        } else {
                            AnimatedContent(
                                clock.page,
                                transitionSpec = { fadeIn(tween(if (reduce) 150 else 320)) togetherWith fadeOut(tween(if (reduce) 150 else 200)) },
                                label = "page",
                            ) { page ->
                                Box(Modifier.fillMaxSize()) {
                                    when (page) {
                                        0 -> Intro(s, clock)
                                        1 -> Hours(s, clock)
                                        2 -> Days(s, clock)
                                        3 -> TopArtist(s, clock)
                                        4 -> TopSongs(s, clock)
                                        5 -> Sound(s, clock)
                                        else -> Share(s, clock, { shareStory(context, s.year) }, { savePicture(s.year) })
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    }
}

/**
 * Tap the right two thirds: next (the last page: close). The left third: back. Hold 180 ms:
 * pause. Pull down: it follows the finger and closes past 22 % of the height or when thrown;
 * else it springs back. A touch a button took is not a story touch.
 */
private fun Modifier.storyGestures(
    clock: PageClock,
    closing: () -> Boolean,
    pull: Animatable<Float, *>,
    height: Float,
    scope: kotlinx.coroutines.CoroutineScope,
    next: () -> Unit,
    back: () -> Unit,
    close: () -> Unit,
): Modifier = pointerInput(height) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = true)
        if (closing()) return@awaitEachGesture
        val start = down.position
        val at = down.uptimeMillis
        var dragging = false
        var y = 0f
        var lastY = 0f
        var lastAt = at
        var speed = 0f
        while (true) {
            val event = if (clock.held || dragging) awaitPointerEvent() else {
                withTimeoutOrNull((180 - (lastAt - at)).coerceAtLeast(1)) { awaitPointerEvent() }
            }
            if (event == null) { clock.held = true; continue }
            val change = event.changes.firstOrNull { it.id == down.id } ?: break
            if (change.isConsumed && !dragging) { clock.held = false; return@awaitEachGesture }
            val now = change.uptimeMillis
            if (!dragging) lastAt = now
            if (!dragging && now - at >= 180 && !clock.held) clock.held = true
            if (!change.pressed) break
            val dy = change.position.y - start.y
            val dx = change.position.x - start.x
            if (!dragging && dy > 24.dp.toPx() && dy > kotlin.math.abs(dx)) {
                dragging = true
                clock.held = true
            }
            if (dragging) {
                y = dy.coerceAtLeast(0f)
                if (now > lastAt) speed = (y - lastY) / (now - lastAt)
                lastY = y
                lastAt = now
                scope.launch { pull.snapTo(y) }
                change.consume()
            } else if (change.positionChange() != Offset.Zero && kotlin.math.abs(dx) > 24.dp.toPx()) {
                // A sideways move is not a tap.
                clock.held = false
                return@awaitEachGesture
            }
        }
        val heldLong = clock.held
        clock.held = false
        if (dragging) {
            if (y > height * 0.22f || speed > 0.5f.dp.toPx()) close()
            scope.launch { pull.animateTo(0f, androidx.compose.animation.core.spring(dampingRatio = 0.8f, stiffness = 400f)) }
            return@awaitEachGesture
        }
        if (heldLong) return@awaitEachGesture
        if (start.x < size.width / 3f) back() else next()
    }
}

/** The bars (one per page; the open one fills with its clock), "NEEDLE · 2026" and Close. Fades while held. */
@Composable
private fun Top(clock: PageClock, year: Int, close: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth().graphicsLayer { alpha = if (clock.held) 0f else 1f }) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            repeat(PageTimes.size) { i ->
                Box(
                    Modifier
                        .weight(1f)
                        .height(4.dp)
                        .drawBehind {
                            val done = when {
                                i < clock.page -> 1f
                                i > clock.page -> 0f
                                PageTimes[i] == 0 -> 1f
                                else -> (clock.t / PageTimes[i]).coerceIn(0f, 1f)
                            }
                            val r = CornerRadius(size.height / 2)
                            drawRoundRect(scheme.onSurface.copy(alpha = 0.22f), cornerRadius = r)
                            if (done > 0f) drawRoundRect(scheme.onSurface, size = Size(size.width * done, size.height), cornerRadius = r)
                        },
                )
            }
        }
        Row(Modifier.fillMaxWidth().padding(start = 22.dp, end = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
            val song = NowPlaying.rememberSong()
            if (song == null) {
                Text("NEEDLE · $year", style = MaterialTheme.typography.labelLarge.copy(letterSpacing = 0.8.sp), color = scheme.onSurfaceVariant, modifier = Modifier.weight(1f))
            } else {
                Row(Modifier.weight(1f, fill = false).clip(CircleShape).background(scheme.surfaceContainerHigh)
                    .padding(start = 4.dp, end = 12.dp, top = 4.dp, bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    CookieCover(NowPlaying.rememberCover(), Modifier.size(28.dp))
                    Text(listOf(song.title, song.artist).filter { it.isNotBlank() }.joinToString(" · "),
                        maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelLarge)
                }
            }
            IconButton(onClick = close) { Icon(Icons.Rounded.Close, "Close", tint = scheme.onSurface) }
        }
    }
}

/** Something arriving on a page: it rises and fades in at [delay] ms on the page's clock. Reduce motion: a fade. */
@Composable
private fun Modifier.arrive(clock: PageClock, delay: Int): Modifier {
    val reduce = LocalReduceMotion.current
    val density = LocalDensity.current
    val rise = with(density) { 24.dp.toPx() }
    return graphicsLayer {
        val p = Arrive.transform(((clock.t - delay) / 600f).coerceIn(0f, 1f))
        alpha = p
        if (!reduce) translationY = (1f - p) * rise
    }
}

/** How far along a page's growing thing is (bars, dots), 0 to 1, from [delay] ms. */
private fun grown(clock: PageClock, delay: Int, length: Int = 900): Float = Arrive.transform(((clock.t - delay) / length).coerceIn(0f, 1f))

@Composable
private fun Kicker(text: String, modifier: Modifier = Modifier, center: Boolean = false) = Text(
    text.uppercase(),
    style = MaterialTheme.typography.labelLarge.copy(letterSpacing = 1.sp, fontWeight = FontWeight.Bold),
    color = MaterialTheme.colorScheme.primary,
    textAlign = if (center) TextAlign.Center else TextAlign.Start,
    modifier = modifier.fillMaxWidth(),
)

/** A big number in wide type (the one place type goes wide). */
@Composable
private fun BigNumber(text: String, modifier: Modifier = Modifier, size: Int = 104) = Text(
    text,
    style = MaterialTheme.typography.displayLarge.wide.copy(fontSize = size.sp, lineHeight = (size * 0.98f).sp, fontWeight = FontWeight.Black),
    color = MaterialTheme.colorScheme.primary,
    maxLines = 1,
    softWrap = false,
    autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = 40.sp, maxFontSize = size.sp),
    modifier = modifier.semantics { heading() },
)

// ---------- The seven pages

/** Page 1: "Your 2026 in music", the year's covers drifting slowly behind. */
@Composable
private fun Intro(s: StoryData, clock: PageClock) {
    val scheme = MaterialTheme.colorScheme
    val reduce = LocalReduceMotion.current
    Box(Modifier.fillMaxSize()) {
        if (s.covers.isNotEmpty()) Column(
            Modifier.fillMaxWidth().padding(top = 8.dp).graphicsLayer { alpha = 0.55f },
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            repeat(3) { row ->
                val line = (0 until 6).map { s.covers[(row * 4 + it) % s.covers.size] }
                Row(
                    Modifier.graphicsLayer {
                        val drift = if (reduce) 0f else (clock.all / 90f) % 120f
                        translationX = if (row % 2 == 0) -drift - 40f else drift - 160f
                    },
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) { line.forEach { Cover(it, it, Modifier.size(104.dp), M3Corners.Cover) } }
            }
        }
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to Color.Transparent, 0.35f to scheme.surface.copy(alpha = 0.6f), 0.6f to scheme.surface)))
        Column(Modifier.align(Alignment.BottomStart).padding(horizontal = 24.dp, vertical = 48.dp)) {
            Text("Your", style = MaterialTheme.typography.headlineMedium, color = scheme.onSurface, modifier = Modifier.arrive(clock, 100))
            BigNumber("${s.year}", Modifier.arrive(clock, 250), size = 120)
            Text("in music", style = MaterialTheme.typography.headlineMedium.wide, color = scheme.onSurface, modifier = Modifier.arrive(clock, 400))
            Text("Tap to begin. Hold to pause.", style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant, modifier = Modifier.padding(top = 20.dp).arrive(clock, 900))
        }
    }
}

private val Months = listOf("J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D")
private val MonthNames = listOf("January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December")

/** Page 2: "You listened for 412 hours", the months as bars, the busiest lit. */
@Composable
private fun Hours(s: StoryData, clock: PageClock) {
    val scheme = MaterialTheme.colorScheme
    val days = s.hours / 24
    Column(Modifier.fillMaxSize().padding(horizontal = 24.dp).padding(top = 28.dp)) {
        Text("You listened for", style = MaterialTheme.typography.headlineSmall, modifier = Modifier.arrive(clock, 100))
        BigNumber(number(s.hours.toLong()), Modifier.padding(top = 8.dp).arrive(clock, 250))
        Text(if (s.hours == 1) "hour" else "hours", style = MaterialTheme.typography.headlineLarge.wide.copy(fontWeight = FontWeight.Bold), modifier = Modifier.arrive(clock, 350))
        if (days >= 1) Text("That is ${if (days == 1) "a whole day" else "$days days"} of music.", style = MaterialTheme.typography.bodyLarge, color = scheme.onSurfaceVariant, modifier = Modifier.padding(top = 10.dp).arrive(clock, 500))
        Spacer(Modifier.weight(1f))
        val most = (s.months.maxOrNull() ?: 0.0).coerceAtLeast(1.0)
        // A month is lit only when it has listening (a new library has none yet).
        val top = s.topMonth.takeIf { s.months.getOrElse(it) { 0.0 } > 0.0 } ?: -1
        Row(Modifier.fillMaxWidth().height(140.dp).semantics { contentDescription = "Listening by month; most in ${MonthNames.getOrElse(s.topMonth) { "" }}" }, horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.Bottom) {
            repeat(12) { m ->
                val share = (s.months.getOrElse(m) { 0.0 } / most).toFloat()
                Box(
                    Modifier.weight(1f).fillMaxHeight().drawBehind {
                        val g = grown(clock, 500 + m * 40)
                        val h = size.height * maxOf(0.03f, share) * g
                        drawRoundRect(
                            if (m == top) scheme.primary else scheme.onSurface.copy(alpha = if (m < s.months.size) 0.28f else 0.1f),
                            topLeft = Offset(0f, size.height - h), size = Size(size.width, h), cornerRadius = CornerRadius(6.dp.toPx()),
                        )
                    },
                )
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Months.forEachIndexed { m, letter ->
                Text(letter, style = MaterialTheme.typography.labelMedium.tabular.copy(fontWeight = FontWeight.Bold), color = if (m == top) scheme.primary else scheme.onSurfaceVariant, textAlign = TextAlign.Center, modifier = Modifier.weight(1f))
            }
        }
        if (top >= 0) Text(
            buildAnnotatedString {
                append("You listened most in ")
                withStyle(SpanStyle(color = scheme.primary, fontWeight = FontWeight.Bold)) { append(MonthNames.getOrElse(s.topMonth) { "" }) }
                append(".")
            },
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier.padding(top = 16.dp, bottom = 32.dp).arrive(clock, 1300),
        ) else Spacer(Modifier.height(32.dp))
    }
}

/** Page 3: the days with music, one dot a day (a week a column), with plays and new songs. */
@Composable
private fun Days(s: StoryData, clock: PageClock) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxSize().padding(horizontal = 24.dp).padding(top = 28.dp)) {
        Text("Music on", style = MaterialTheme.typography.headlineSmall, modifier = Modifier.arrive(clock, 100))
        BigNumber(number(s.daysWithMusic.toLong()), Modifier.padding(top = 8.dp).arrive(clock, 250))
        Text(if (s.daysWithMusic == 1) "day" else "days", style = MaterialTheme.typography.headlineLarge.wide.copy(fontWeight = FontWeight.Bold), modifier = Modifier.arrive(clock, 350))
        Spacer(Modifier.weight(1f))
        val days = s.days
        Canvas(Modifier.fillMaxWidth().aspectRatio(48f / 7f).semantics { contentDescription = "${s.daysWithMusic} days with music" }) {
            val cols = (days.size + 6) / 7
            val cell = size.width / cols
            val dot = cell * 0.72f
            days.forEachIndexed { d, v ->
                val g = grown(clock, 400 + (d / 7) * 14, 500)
                val c = if (v > 0f) scheme.primary.copy(alpha = (0.3f + 0.7f * v) * g) else scheme.onSurface.copy(alpha = 0.08f * g)
                drawRoundRect(c, topLeft = Offset((d / 7) * cell, (d % 7) * cell), size = Size(dot, dot), cornerRadius = CornerRadius(dot * 0.3f))
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = 24.dp, bottom = 32.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Fact(number(s.plays.toLong()), if (s.plays == 1) "play" else "plays", Modifier.weight(1f).arrive(clock, 1300))
            Fact(number(s.newSongs.toLong()), if (s.newSongs == 1) "new song" else "new songs", Modifier.weight(1f).arrive(clock, 1450))
        }
    }
}

@Composable
private fun Fact(value: String, label: String, modifier: Modifier) {
    Column(modifier.clip(M3Corners.Cover).background(MaterialTheme.colorScheme.surfaceContainerHigh).padding(16.dp)) {
        Text(value, style = MaterialTheme.typography.headlineMedium.wide.copy(fontWeight = FontWeight.Bold), color = MaterialTheme.colorScheme.primary, maxLines = 1)
        Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Page 4: the top artist in a circle with a soft glow, the name wide, their most played songs. */
@Composable
private fun TopArtist(s: StoryData, clock: PageClock) {
    val scheme = MaterialTheme.colorScheme
    val artist = s.topArtist
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp).padding(top = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Kicker("Your top artist", center = true, modifier = Modifier.arrive(clock, 100))
        if (artist == null) {
            Text("No artist stood out this year.", style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 40.dp))
            return@Column
        }
        Box(Modifier.padding(top = 18.dp).arrive(clock, 200).drawBehind {
            drawCircle(Brush.radialGradient(listOf(scheme.primary.copy(alpha = 0.35f), Color.Transparent)), radius = size.minDimension * 0.85f)
        }) {
            Cover(artist.image, artist.name, Modifier.size(196.dp), CircleShape)
        }
        Text(
            artist.name, style = MaterialTheme.typography.headlineLarge.wide.copy(fontWeight = FontWeight.ExtraBold), textAlign = TextAlign.Center,
            maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 18.dp, start = 8.dp, end = 8.dp).arrive(clock, 400),
        )
        Text(
            "${hoursWord(maxOf(1, (artist.seconds / 3600).toInt()))} · ${number(artist.plays.toLong())} plays",
            style = MaterialTheme.typography.bodyMedium.tabular, color = scheme.onSurfaceVariant, modifier = Modifier.padding(top = 4.dp).arrive(clock, 500),
        )
        val theirs = s.topSongs.filter { it.artist.equals(artist.name, ignoreCase = true) }.take(3)
        if (theirs.isNotEmpty()) Column(
            Modifier.padding(top = 22.dp).fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(scheme.surfaceContainerHigh.copy(alpha = 0.6f)).padding(vertical = 6.dp).arrive(clock, 800),
        ) {
            theirs.forEachIndexed { i, song -> SongLine(i + 1, song.title, "${number(song.plays.toLong())} plays", song.artwork, song.id, s.demo) }
        }
    }
}

/** A ranked song on a story page: the rank, the cover, the name, a grey line. A tap plays it. */
@Composable
private fun SongLine(rank: Int, title: String, line: String, art: String?, id: String, demo: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().clickable(enabled = !demo) { playSongs(listOf(id)) }.heightIn(min = 56.dp).padding(horizontal = 12.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("$rank", style = MaterialTheme.typography.titleLarge.wide.copy(fontWeight = FontWeight.Bold), color = if (rank == 1) scheme.primary else scheme.onSurfaceVariant, modifier = Modifier.width(32.dp), textAlign = TextAlign.Center)
        Cover(art, title, Modifier.size(44.dp), M3Corners.Thumb)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(line, style = MaterialTheme.typography.bodyMedium.tabular, color = scheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Page 5: your top songs across everyone, the first one big. */
@Composable
private fun TopSongs(s: StoryData, clock: PageClock) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp).padding(top = 20.dp)) {
        Kicker("Your top songs", Modifier.padding(horizontal = 8.dp).arrive(clock, 100))
        val first = s.topSongs.firstOrNull()
        if (first == null) {
            Text("Play a few songs, and they show here.", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(8.dp))
            return@Column
        }
        Row(Modifier.padding(top = 18.dp, start = 8.dp, end = 8.dp).arrive(clock, 250), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Cover(first.artwork, first.title, Modifier.size(120.dp), M3Corners.Card)
            Column(Modifier.weight(1f)) {
                Text("1", style = MaterialTheme.typography.displayMedium.wide.copy(fontWeight = FontWeight.Black), color = scheme.primary)
                Text(first.title, style = MaterialTheme.typography.titleLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text("${first.artist} · ${number(first.plays.toLong())} plays", style = MaterialTheme.typography.bodyMedium.tabular, color = scheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        Column(Modifier.padding(top = 20.dp).fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(scheme.surfaceContainerHigh.copy(alpha = 0.6f)).padding(vertical = 6.dp)) {
            s.topSongs.drop(1).forEachIndexed { i, song ->
                Box(Modifier.arrive(clock, 500 + i * 120)) { SongLine(i + 2, song.title, "${song.artist} · ${number(song.plays.toLong())} plays", song.artwork, song.id, s.demo) }
            }
        }
    }
}

/** Page 6: your sound, its sentence with the accent word lit, the genres as bars. */
@Composable
private fun Sound(s: StoryData, clock: PageClock) {
    if (!LocalReduceMotion.current && s.genres.isNotEmpty()) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val unit = minOf(maxWidth.value / 390f, maxHeight.value / 730f)
            CompositionLocalProvider(LocalStoryUnit provides unit) {
                SoundPage(StoryScene(s, { clock.t }, { clock.all }, false, false, clock, unit), material = true)
            }
        }
        return
    }
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxSize().padding(horizontal = 24.dp).padding(top = 20.dp)) {
        Kicker("Your sound", Modifier.arrive(clock, 100))
        val line = s.soundLine
        val at = if (s.soundAccent.isNotEmpty()) line.indexOf(s.soundAccent, ignoreCase = true) else -1
        Text(
            buildAnnotatedString {
                if (at < 0) append(line) else {
                    append(line.substring(0, at))
                    withStyle(SpanStyle(color = scheme.primary)) { append(line.substring(at, at + s.soundAccent.length)) }
                    append(line.substring(at + s.soundAccent.length))
                }
            },
            style = MaterialTheme.typography.displaySmall.wide.copy(fontWeight = FontWeight.Bold),
            modifier = Modifier.padding(top = 16.dp).arrive(clock, 250),
        )
        Spacer(Modifier.weight(1f))
        val top = (s.genres.maxOfOrNull { it.share } ?: 0f).coerceAtLeast(0.01f)
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            s.genres.forEachIndexed { i, g ->
                Column(Modifier.arrive(clock, 600 + i * 110)) {
                    Row {
                        Text(g.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                        Text("${(g.share * 100).toInt()} %", style = MaterialTheme.typography.bodyMedium.tabular, color = scheme.onSurfaceVariant)
                    }
                    Box(Modifier.padding(top = 6.dp).fillMaxWidth().height(10.dp).drawBehind {
                        val r = CornerRadius(size.height / 2)
                        drawRoundRect(scheme.onSurface.copy(alpha = 0.1f), cornerRadius = r)
                        drawRoundRect(if (i == 0) scheme.primary else scheme.secondary, size = Size(size.width * (g.share / top) * grown(clock, 700 + i * 110), size.height), cornerRadius = r)
                    })
                }
            }
        }
        if (s.soundFoot.isNotEmpty()) Text(s.soundFoot, style = MaterialTheme.typography.bodyLarge, color = scheme.onSurfaceVariant, modifier = Modifier.padding(top = 20.dp).arrive(clock, 1400))
        Spacer(Modifier.height(32.dp))
    }
}

/** Page 7: the year on one card, then Share, Save picture, Play top 50, Make a playlist. */
@Composable
private fun Share(s: StoryData, clock: PageClock, share: () -> Unit, save: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp).padding(top = 20.dp)) {
        Column(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(scheme.primaryContainer).padding(24.dp).arrive(clock, 100),
        ) {
            Text("That was your ${s.year}", style = MaterialTheme.typography.titleLarge, color = scheme.onPrimaryContainer)
            Text(hoursWord(s.hours), style = MaterialTheme.typography.displayMedium.wide.copy(fontWeight = FontWeight.Black), color = scheme.onPrimaryContainer, maxLines = 1, softWrap = false,
                autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = 28.sp, maxFontSize = 45.sp), modifier = Modifier.padding(top = 8.dp))
            Spacer(Modifier.height(16.dp))
            listOfNotNull(
                s.topArtist?.let { "Top artist" to it.name },
                s.topSongs.firstOrNull()?.let { "Top song" to it.title },
                s.genres.firstOrNull()?.let { "Top genre" to it.name },
                "Days with music" to number(s.daysWithMusic.toLong()),
            ).forEach { (label, value) ->
                Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(label, style = MaterialTheme.typography.bodyMedium, color = scheme.onPrimaryContainer.copy(alpha = 0.75f), modifier = Modifier.width(120.dp))
                    Text(value, style = MaterialTheme.typography.titleMedium, color = scheme.onPrimaryContainer, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                }
            }
        }
        Spacer(Modifier.weight(1f))
        Column(Modifier.fillMaxWidth().padding(bottom = 24.dp).arrive(clock, 400), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = share, enabled = !s.demo, modifier = Modifier.weight(1f).heightIn(min = 52.dp)) { Icon(Icons.Rounded.IosShare, null, Modifier.size(20.dp)); Spacer(Modifier.width(8.dp)); Text("Share") }
                FilledTonalButton(onClick = save, enabled = !s.demo, modifier = Modifier.weight(1f).heightIn(min = 52.dp)) { Icon(Icons.Rounded.Download, null, Modifier.size(20.dp)); Spacer(Modifier.width(8.dp)); Text("Save picture") }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { playYearTop(s) }, modifier = Modifier.weight(1f).heightIn(min = 52.dp)) { Icon(Icons.Rounded.PlayArrow, null, Modifier.size(20.dp)); Spacer(Modifier.width(6.dp)); Text("Play top 50", maxLines = 1) }
                OutlinedButton(onClick = { saveYearPlaylist(s) }, modifier = Modifier.weight(1f).heightIn(min = 52.dp)) { Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null, Modifier.size(20.dp)); Spacer(Modifier.width(6.dp)); Text("Make a playlist", maxLines = 1) }
            }
        }
    }
}
