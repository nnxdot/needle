package fyi.nnx.needle.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin

/**
 * DJ mode on the Record look (the core's `deck`): a finger on the record scratches, and the
 * cream arm, lifted, stops the record and its sound; put back, it plays.
 *
 * While the finger holds the record, the label turns with it around the middle and the sound
 * follows: clockwise forwards, the other way back, one turn 1.8 s of sound (33⅓ turns a
 * minute). Let go, the core brings the sound back to its speed in a quarter second. Where the
 * core cannot scratch (a video, an Apple Music song, Bit-perfect USB), the record only turns.
 * A tap on the arm (or a drag of it) plays or pauses; pausing or playing anywhere else swings it
 * too. For TalkBack the arm is a "Play" / "Pause" button. Reduce motion: the arm moves at once
 * (the sound still slows and speeds up).
 */
@Stable
internal class RecordDeck {
    /** Degrees the finger has turned the label, kept after it lets go (it turns on from there). */
    var turn by mutableFloatStateOf(0f)
}

/** The arm on the record, as shares of its side: the pivot (top right) and the tip. */
private const val PivotX = 0.96f
private const val PivotY = 0.04f
private const val TipX = 0.73f
private const val TipY = 0.30f
/** Lifted, the arm swings this far off the record (degrees, against the clock). */
private const val Lifted = -48f
private val Cream = Color(0xFFF2E8D6)
private val Dot = Color(0xFF1B1816)

/** Whether the point (shares of the side) is on the arm turned `angle` degrees about its pivot. */
private fun nearArm(x: Float, y: Float, angle: Float): Boolean {
    val r = angle / 180f * PI.toFloat()
    val (vx, vy) = (TipX - PivotX) to (TipY - PivotY)
    val (tx, ty) = (vx * cos(r) - vy * sin(r)) to (vx * sin(r) + vy * cos(r))
    val (px, py) = (x - PivotX) to (y - PivotY)
    val along = ((px * tx + py * ty) / (tx * tx + ty * ty)).coerceIn(0f, 1f)
    val (ex, ey) = (px - tx * along) to (py - ty * along)
    return ex * ex + ey * ey < 0.07f * 0.07f
}

/**
 * Over the record (the same size): the arm, drawn and pressed, and the finger on the record.
 * `playing` swings the arm; the playback's `can_scratch` lets the finger move the sound.
 */
@Composable
internal fun RecordDeckLayer(deck: RecordDeck, side: Dp, playing: Boolean) {
    // Read here alone (it changes with the song, not with each tick of the place).
    val canScratch by remember {
        NeedleApp.instance.playback
            .map { it?.canScratch == true }
            .distinctUntilChanged()
    }.collectAsState(false)
    val reduce = reduceMotion()
    val haptics = LocalHapticFeedback.current
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    val arm = remember { Animatable(if (playing) 0f else Lifted) }
    LaunchedEffect(playing, reduce) {
        val to = if (playing) 0f else Lifted
        if (reduce) arm.snapTo(to) else arm.animateTo(to, tween(300, easing = androidx.compose.animation.core.FastOutSlowInEasing))
    }
    val now by rememberUpdatedState(playing)
    val scratch by rememberUpdatedState(canScratch)
    fun setArm(down: Boolean) {
        haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
        scope.launch(Dispatchers.IO) { runCatching { core.setArm(down) } }
        NeedleApp.instance.wake()
    }
    Box(
        Modifier
            .size(side)
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val w = size.width.toFloat()
                    val (x, y) = (down.position.x / w) to (down.position.y / size.height.toFloat())
                    if (nearArm(x, y, arm.value)) {
                        // The arm: played or paused when the finger comes up (a tap, or a drag).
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
                    // Only on the record, and only where the sound can follow; else the cover's
                    // own swipe (to the next song) keeps the finger.
                    if (dx * dx + dy * dy > 0.25f || !scratch) return@awaitEachGesture
                    down.consume()
                    val middle = Offset(w / 2f, size.height / 2f)
                    var last = atan2(down.position.y - middle.y, down.position.x - middle.x)
                    var turned = 0f
                    val from = deck.turn
                    scope.launch(Dispatchers.IO) { runCatching { core.scratchBegin() } }
                    haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed) break
                        if (change.positionChange() != Offset.Zero) {
                            val p = change.position - middle
                            // Too near the middle, the angle means nothing.
                            if (p.x * p.x + p.y * p.y > 64f) {
                                val angle = atan2(p.y, p.x)
                                var step = angle - last
                                if (step > PI) step -= (2 * PI).toFloat()
                                if (step < -PI) step += (2 * PI).toFloat()
                                last = angle
                                turned += step
                                deck.turn = from + turned * 180f / PI.toFloat()
                                val seconds = turned / (2 * PI) * 1.8
                                scope.launch(Dispatchers.IO) { runCatching { core.scratchTo(seconds) } }
                            }
                            change.consume()
                        }
                    }
                    scope.launch(Dispatchers.IO) { runCatching { core.scratchEnd() } }
                }
            },
    ) {
        Canvas(Modifier.size(side)) {
            val s = size.width
            val pivot = Offset(s * PivotX, s * PivotY)
            val tip = Offset(s * TipX, s * TipY)
            rotate(arm.value, pivot) {
                drawLine(Color.Black.copy(alpha = 0.3f), pivot + Offset(0f, 6.dp.toPx()), tip + Offset(0f, 6.dp.toPx()), strokeWidth = s * 0.035f, cap = StrokeCap.Round)
                drawLine(Cream, pivot, tip, strokeWidth = s * 0.03f, cap = StrokeCap.Round)
                drawCircle(Cream, radius = s * 0.045f, center = pivot)
                drawCircle(Dot, radius = s * 0.018f, center = pivot)
            }
        }
        // For TalkBack: the arm is the play and pause button (on its pivot, the size of a finger).
        Box(
            Modifier
                .size(side * 0.2f)
                .align(androidx.compose.ui.Alignment.TopEnd)
                .clearAndSetSemantics {
                    role = Role.Button
                    contentDescription = if (playing) "Pause" else "Play"
                    onClick { setArm(!now); true }
                },
        )
    }
}

