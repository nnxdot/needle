package fyi.nnx.needle.m3e.player

import fyi.nnx.needle.m3e.kit.CoverImage
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.CookieShape
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.heroCookie
import fyi.nnx.needle.m3e.kit.CookieCover
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.ui.SkipSwipe
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.detectFlick
import fyi.nnx.needle.ui.movingCover
import fyi.nnx.needle.ui.shownCover
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin

/*
 * The player's looks (rule 8; drawings calm2 "Player", pages-real "Record look" and "Visual look",
 * more "Music video"). Each fills the picture's place above the title row, which stays the same
 * on every look, so switching looks moves only the picture.
 */

// ---------- Swipe the cover to skip

/** The cover's sideways swipe (Settings › Appearance › Swipe the cover to skip), as today's. */
@Composable
internal fun rememberCoverSwipe(song: Song): SkipSwipe {
    val scope = rememberCoroutineScope()
    val swipe = remember { SkipSwipe(scope) }
    val density = LocalDensity.current
    val reduce = LocalReduceMotion.current
    val haptic = rememberHaptic()
    SideEffect {
        swipe.density = density
        swipe.reduce = reduce
        swipe.haptics = { Haptics.tick(haptic) }
    }
    LaunchedEffect(song.id) { swipe.arrived() }
    return swipe
}

/** Follows the finger sideways; let go far or fast enough, the song skips (see [SkipSwipe]). */
internal fun Modifier.coverSwipe(swipe: SkipSwipe, on: Boolean): Modifier = if (!on) this else this
    .pointerInput(swipe) {
        swipe.width = size.width.toFloat().coerceAtLeast(1f)
        detectFlick(
            horizontal = true,
            onStart = { swipe.start() },
            onCancel = { swipe.release(0f, cancelled = true) },
            onEnd = { swipe.release(it) },
        ) { change, dx ->
            change.consume()
            swipe.move(dx)
        }
    }
    .graphicsLayer {
        val shift = swipe.shift
        translationX = shift
        alpha = 1f - (kotlin.math.abs(shift) / swipe.width * 0.7f).coerceIn(0f, 0.7f)
    }

// ---------- Cover

/**
 * The Cover look: the playing song's cover in the cookie, as large as the room allows. It rests a
 * little smaller while paused (a spring; Reduce motion: at once). [hero]: this cookie is the one
 * the bar's grows into. A moving cover (Settings › Appearance › Moving covers) plays over the
 * still one, in the same cookie.
 */
@Composable
fun CoverLook(song: Song, side: Dp, hero: Boolean, onTap: (() -> Unit)? = null) {
    val playing = NowPlaying.rememberPlaying()
    val reduce = LocalReduceMotion.current
    val app by NeedleApp.instance.app.collectAsState()
    val style = PlayerStyle.cover
    val mask = style.mask(small = false)
    val scale by animateFloatAsState(if (playing || reduce || style == CoverStyle.Fill) 1f else 0.9f, if (reduce) snap() else spring(dampingRatio = 0.8f, stiffness = 380f), label = "cover rest")
    val swipe = rememberCoverSwipe(song)
    Box(
        Modifier
            .then(if (style == CoverStyle.Fill) Modifier.fillMaxSize() else Modifier.size(side))
            .coverSwipe(swipe, app.swipeCover)
            .then(if (onTap != null) Modifier.pointerInput(onTap) { detectTapGestures { onTap() } } else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        val inner = Modifier
            .fillMaxSize()
            .then(if (hero) Modifier.heroCookie() else Modifier)
            .graphicsLayer { scaleX = scale; scaleY = scale }
        Box(inner) {
            CoverImage(song.shownCover, Modifier.fillMaxSize(), mask, "Playing now")
            movingCover(song, app.animatedCovers && !reduce)?.let { path ->
                MovingPicture(path, Modifier.matchParentSize().graphicsLayer { shape = mask; clip = true })
            }
        }
    }
}

// ---------- Record

/** The arm's place, as shares of the deck's side: its pivot (top right) and where its head rests in the grooves. */
private const val PivotX = 0.90f
private const val PivotY = 0.11f
private const val TipX = 0.70f
private const val TipY = 0.70f
/** Lifted (paused), the arm swings this far off the record (degrees, against the clock). */
private const val Lifted = -24f

/** DJ mode: the degrees the finger has turned the label, kept after it lets go. */
@Stable
private class Deck {
    var turn by mutableFloatStateOf(0f)
}

/** Whether a point (shares of the side) is on the arm turned `angle` degrees about its pivot. */
private fun nearArm(x: Float, y: Float, angle: Float): Boolean {
    val r = angle / 180f * PI.toFloat()
    val (vx, vy) = (TipX - PivotX) to (TipY - PivotY)
    val (tx, ty) = (vx * cos(r) - vy * sin(r)) to (vx * sin(r) + vy * cos(r))
    val (px, py) = (x - PivotX) to (y - PivotY)
    val along = ((px * tx + py * ty) / (tx * tx + ty * ty)).coerceIn(-0.2f, 1.05f)
    val (ex, ey) = (px - tx * along) to (py - ty * along)
    return ex * ex + ey * ey < 0.075f * 0.075f
}

/**
 * The Record look (drawing pages-real "Record look, with DJ mode"): a black record with fine
 * grooves and a still sheen; the cookie is its label, with a dark ring and the spindle, turning
 * while the song plays and resting where it was on pause. A real arm: a pivot on its base, a
 * counterweight behind it, and a headshell that rests in the grooves while playing and swings off
 * on pause. DJ mode is always on (M3E.md "Decisions"): a finger on the record scratches the sound
 * (one turn, 1.8 s), and the arm is play and pause (a tap or a drag; TalkBack "Play"/"Pause").
 * Where the core cannot scratch (a video, Apple Music, Bit-perfect USB), the record only turns.
 */
@Composable
fun RecordLook(song: Song, side: Dp) {
    val playing = NowPlaying.rememberPlaying()
    val reduce = LocalReduceMotion.current
    val haptic = rememberHaptic()
    val scope = rememberCoroutineScope()
    val app by NeedleApp.instance.app.collectAsState()
    val canScratch by remember {
        NeedleApp.instance.playback.map { it?.canScratch == true }.distinctUntilChanged()
    }.collectAsState(false)
    val deck = remember { Deck() }
    // The record's own turn: on while it plays, resting where it was on pause (12 s a turn).
    var spin by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(playing, reduce) {
        if (!playing || reduce) return@LaunchedEffect
        var last = withFrameNanos { it }
        while (true) {
            val now = withFrameNanos { it }
            spin = (spin + (now - last) / 1e9f * 30f) % 360f
            last = now
        }
    }
    val arm = remember { Animatable(if (playing) 0f else Lifted) }
    LaunchedEffect(playing, reduce) {
        val to = if (playing) 0f else Lifted
        if (reduce) arm.snapTo(to) else arm.animateTo(to, tween(420, easing = FastOutSlowInEasing))
    }
    val now by rememberUpdatedState(playing)
    val scratch by rememberUpdatedState(canScratch)
    fun setArm(down: Boolean) {
        Haptics.press(haptic)
        scope.launch(Dispatchers.IO) { runCatching { NeedleApp.instance.core.setArm(down) } }
        NeedleApp.instance.wake()
    }
    val swipe = rememberCoverSwipe(song)
    val disc = side * 0.86f
    val label = disc * (if (PlayerStyle.cover in listOf(CoverStyle.Square, CoverStyle.Fill)) 0.35f else 0.42f)
    Box(
        Modifier
            .size(side)
            .coverSwipe(swipe, app.swipeCover && !canScratch)
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val w = size.width.toFloat()
                    val (x, y) = (down.position.x / w) to (down.position.y / size.height.toFloat())
                    if (nearArm(x, y, arm.value)) {
                        down.consume()
                        while (true) {
                            val event = awaitPointerEvent()
                            event.changes.forEach { it.consume() }
                            if (event.changes.none { it.pressed }) break
                        }
                        setArm(!now)
                        return@awaitEachGesture
                    }
                    val (dx, dy) = (x - 0.5f) to (y - 0.5f)
                    val reach = 0.43f
                    // Only on the record, and only where the sound can follow; else the swipe keeps the finger.
                    if (dx * dx + dy * dy > reach * reach || !scratch) return@awaitEachGesture
                    down.consume()
                    val middle = Offset(w / 2f, size.height / 2f)
                    var last = atan2(down.position.y - middle.y, down.position.x - middle.x)
                    var turned = 0f
                    val from = deck.turn
                    scope.launch(Dispatchers.IO) { runCatching { NeedleApp.instance.core.scratchBegin() } }
                    Haptics.tick(haptic)
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed) break
                        if (change.positionChange() != Offset.Zero) {
                            val p = change.position - middle
                            if (p.x * p.x + p.y * p.y > 64f) {
                                val angle = atan2(p.y, p.x)
                                var step = angle - last
                                if (step > PI) step -= (2 * PI).toFloat()
                                if (step < -PI) step += (2 * PI).toFloat()
                                last = angle
                                turned += step
                                deck.turn = from + turned * 180f / PI.toFloat()
                                val seconds = turned / (2 * PI) * 1.8
                                scope.launch(Dispatchers.IO) { runCatching { NeedleApp.instance.core.scratchTo(seconds) } }
                            }
                            change.consume()
                        }
                    }
                    scope.launch(Dispatchers.IO) { runCatching { NeedleApp.instance.core.scratchEnd() } }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        // The record: black, its grooves, a sheen that stays where the light is.
        Canvas(Modifier.size(disc)) {
            val r = size.minDimension / 2
            drawCircle(Color.Black.copy(alpha = 0.28f), radius = r * 1.02f, center = center + Offset(0f, 6.dp.toPx()))
            drawCircle(Color(0xFF0B0B0C), radius = r, center = center)
            val groove = Color(0xFF1C1C1F)
            val step = 2.4.dp.toPx()
            var k = r * 0.97f
            while (k > r * 0.52f) {
                drawCircle(groove, radius = k, center = center, style = Stroke(width = 1.1.dp.toPx()))
                k -= step
            }
            drawCircle(
                Brush.sweepGradient(
                    0f to Color.Transparent, 0.08f to Color.Transparent, 0.13f to Color.White.copy(alpha = 0.13f), 0.2f to Color.Transparent,
                    0.55f to Color.Transparent, 0.62f to Color.White.copy(alpha = 0.09f), 0.7f to Color.Transparent, 1f to Color.Transparent,
                    center = center,
                ),
                radius = r,
                center = center,
            )
            // The run-out: a dark ring round the label.
            drawCircle(Color(0xFF050506), radius = r * 0.5f, center = center)
            drawCircle(Color.White.copy(alpha = 0.06f), radius = r * 0.5f, center = center, style = Stroke(width = 1.dp.toPx()))
            drawCircle(Color.White.copy(alpha = 0.1f), radius = r - 0.5.dp.toPx(), center = center, style = Stroke(width = 1.dp.toPx()))
        }
        // The label: the cookie, turning with the record and the finger.
        CookieCover(
            song.shownCover,
            Modifier.size(label).graphicsLayer { rotationZ = spin + deck.turn },
        )
        // The spindle.
        Canvas(Modifier.size(14.dp)) {
            drawCircle(Color.White.copy(alpha = 0.55f), radius = size.minDimension / 2)
            drawCircle(Color(0xFF0A0A0B), radius = size.minDimension / 3)
        }
        // The arm.
        Canvas(Modifier.size(side)) {
            val s = size.width
            val pivot = Offset(s * PivotX, s * PivotY)
            val tip = Offset(s * TipX, s * TipY)
            val metal = Color(0xFFE6E1D8)
            val metalDark = Color(0xFF9C978F)
            // The base the arm turns on (it does not turn).
            drawCircle(Color(0xFF1E1E21), radius = s * 0.07f, center = pivot)
            drawCircle(Color.White.copy(alpha = 0.12f), radius = s * 0.07f, center = pivot, style = Stroke(width = 1.dp.toPx()))
            rotate(arm.value, pivot) {
                val dir = (tip - pivot) / (tip - pivot).getDistance()
                val shadow = Offset(0f, 5.dp.toPx())
                // The counterweight, behind the pivot.
                val weightFrom = pivot - dir * (s * 0.04f)
                val weightTo = pivot - dir * (s * 0.12f)
                drawLine(Color.Black.copy(alpha = 0.3f), weightFrom + shadow, weightTo + shadow, strokeWidth = s * 0.07f, cap = StrokeCap.Round)
                drawLine(metalDark, weightFrom, weightTo, strokeWidth = s * 0.065f, cap = StrokeCap.Butt)
                drawLine(Color.White.copy(alpha = 0.25f), weightFrom, weightTo, strokeWidth = s * 0.02f, cap = StrokeCap.Butt)
                // The tube.
                val neck = tip - dir * (s * 0.06f)
                drawLine(Color.Black.copy(alpha = 0.3f), pivot + shadow, neck + shadow, strokeWidth = s * 0.024f, cap = StrokeCap.Round)
                drawLine(metal, pivot, neck, strokeWidth = s * 0.02f, cap = StrokeCap.Round)
                // The pivot's cap.
                drawCircle(metal, radius = s * 0.038f, center = pivot)
                drawCircle(Color(0xFF2A2724), radius = s * 0.014f, center = pivot)
                // The headshell, along the arm, a little turned (as real ones are).
                val angle = atan2(dir.y, dir.x) * 180f / PI.toFloat() + 22f
                rotate(angle, tip) {
                    val w = s * 0.11f
                    val h = s * 0.055f
                    drawRoundRect(Color.Black.copy(alpha = 0.3f), Offset(tip.x - w * 0.55f, tip.y - h / 2) + shadow, Size(w, h), CornerRadius(h * 0.3f))
                    drawRoundRect(metal, Offset(tip.x - w * 0.55f, tip.y - h / 2), Size(w, h), CornerRadius(h * 0.3f))
                    drawRoundRect(Color(0xFF2A2724), Offset(tip.x - w * 0.15f, tip.y - h * 0.32f), Size(w * 0.42f, h * 0.64f), CornerRadius(h * 0.15f))
                }
            }
        }
        // For TalkBack: the arm is the play and pause button.
        Box(
            Modifier
                .size(side * 0.2f)
                .align(Alignment.TopEnd)
                .clearAndSetSemantics {
                    role = Role.Button
                    contentDescription = if (playing) "Pause" else "Play"
                    onClick { setArm(!now); true }
                },
        )
    }
}

// ---------- Visual

private const val Bands = 48

/**
 * The spectrum of what plays now, about thirty times a second while shown, as the core eases it.
 * A song the real one cannot hear (an Apple Music song) gets slow drawn waves while it plays.
 * Reduce motion: a soft even glow at rest.
 */
@Composable
internal fun rememberSpectrum(): FloatArray {
    var shown by remember { mutableStateOf(FloatArray(Bands)) }
    val reduce = LocalReduceMotion.current
    LaunchedEffect(reduce) {
        if (reduce) {
            shown = FloatArray(Bands) { 0.3f }
            return@LaunchedEffect
        }
        while (true) {
            val nanos = withFrameNanos { it }
            val playback = NeedleApp.instance.playback.value
            if (playback?.current?.abilities?.realVisualizer == false) {
                val t = nanos / 1e9
                val on = if (playback.playing) 1f else 0.25f
                shown = FloatArray(Bands) { i -> (0.18f + 0.22f * (0.5f + 0.5f * sin(t * 1.7 + i * 0.37).toFloat()) * (1f - i / (Bands * 1.4f))) * on }
            } else {
                val now = withContext(Dispatchers.Default) { runCatching { NeedleApp.instance.core.spectrum(Bands.toUInt()) }.getOrNull() }
                if (now != null && now.size == Bands) shown = FloatArray(Bands) { i ->
                    val sample = now[i].coerceIn(0f, 1f)
                    val weight = if (sample > shown[i]) 0.72f else 0.24f
                    shown[i] + (sample - shown[i]) * weight
                }
            }
            kotlinx.coroutines.delay(30)
        }
    }
    return shown
}

/**
 * The Visual look (drawing pages-real "Visual look"): the spectrum as one smooth ring round the
 * cookie, mirrored left and right, bass at the bottom and treble at the top, in the song's
 * colours; the cookie's lobes breathe with the bass (the one shape that moves by itself, because
 * it follows the sound). Full screen opens the visualizer on black.
 */
@Composable
fun VisualLook(song: Song, side: Dp, button: Boolean = true) {
    val bands = rememberSpectrum()
    val bass = (bands.take(6).average().toFloat()).coerceIn(0f, 1f)
    val accent = MaterialTheme.colorScheme.primary
    val second = MaterialTheme.colorScheme.tertiary
    Box(Modifier.size(side), contentAlignment = Alignment.Center) {
        SpectrumRing(bands, accent, second, Modifier.fillMaxSize())
        CookieCover(
            song.shownCover,
            Modifier.size(side * 0.5f).graphicsLayer { val s = 1f + 0.04f * bass; scaleX = s; scaleY = s },
            depth = CookieShape.DefaultDepth * (1f + 1.4f * bass),
        )
        if (button) FullScreenButton("Show the visualizer full screen", Modifier.align(Alignment.BottomEnd)) { Ui.fullVisualizer.value = true }
    }
}

/**
 * Rounded, mirrored spectrum bars. The two halves meet at bass (bottom) and treble
 * (top). A short bar remains visible in silence and with reduced motion.
 */
@Composable
internal fun SpectrumRing(bands: FloatArray, accent: Color, second: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val c = center
        val r = size.minDimension / 2
        val bass = (bands.take(6).average().toFloat()).coerceIn(0f, 1f)
        drawCircle(
            Brush.radialGradient(listOf(accent.copy(alpha = 0.16f + 0.28f * bass), Color.Transparent), center = c, radius = r * (0.72f + 0.25f * bass)),
            radius = r,
            center = c,
        )
        val base = r * 0.6f
        val count = Bands
        // Each band softened with its neighbours, so the edge is a calm wave, not teeth.
        val soft = FloatArray(count) { i ->
            var sum = 0f
            var weight = 0f
            for (k in -2..2) {
                val j = (i + k).coerceIn(0, count - 1)
                val w = 3f - kotlin.math.abs(k)
                sum += bands[j] * w
                weight += w
            }
            sum / weight
        }
        // Points round the circle: from the foot up the right side to the top, then down the
        // left side (the mirror) back to the foot.
        val shade = androidx.compose.ui.graphics.lerp(accent, second, 0.28f)
        val width = r * 0.025f
        for (i in soft.indices) {
            val share = (i + 0.5f) / count
            val angle = PI / 2 - share * PI
            val dx = cos(angle).toFloat()
            val dy = sin(angle).toFloat()
            val level = kotlin.math.sqrt(soft[i].coerceIn(0f, 1f))
            val end = base + r * (0.085f + 0.27f * level)
            val ink = androidx.compose.ui.graphics.lerp(accent, shade, share)
                .copy(alpha = 0.96f - 0.32f * share)
            for (side in -1..1 step 2) {
                val ray = Offset(dx * side, dy)
                drawLine(ink, c + ray * base, c + ray * end, width, androidx.compose.ui.graphics.StrokeCap.Round)
            }
        }
    }
}

/** The small full-screen button in a look's corner (Visual, Video). */
@Composable
internal fun FullScreenButton(label: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    FilledTonalIconButton(
        onClick = onClick,
        modifier = modifier.padding(4.dp).size(48.dp),
        colors = IconButtonDefaults.filledTonalIconButtonColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHighest.copy(alpha = 0.9f)),
    ) { Icon(Icons.Rounded.Fullscreen, label) }
}
