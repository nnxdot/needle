package fyi.nnx.needle.ui

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp

/** The looks the seek bar can have (Settings › Appearance). */
enum class SeekStyle(val id: String, val label: String) {
    Wave("wave", "Wave"),
    Line("line", "Line"),
    Thick("thick", "Thick"),
    /** The song's own loud and quiet shape (its waveform, measured once by the core). */
    Shape("shape", "Shape");

    companion object {
        fun of(id: String) = entries.firstOrNull { it.id == id } ?: Shape
    }
}

@Composable
fun seekStyle(): SeekStyle {
    val app by NeedleApp.instance.app.collectAsState()
    return SeekStyle.of(app.seekStyle)
}

/**
 * How far the song has got, in the chosen style: a wave that moves while it plays and lies
 * flat while it rests (Android 16's media controls), a fine line, or a thick bar.
 * `big` is the full player's size; the mini player's is small.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ProgressLine(
    progress: Float,
    playing: Boolean,
    color: Color,
    track: Color,
    modifier: Modifier = Modifier,
    big: Boolean = true,
    style: SeekStyle = seekStyle(),
    /** The song's shape (0 to 1 each), for [SeekStyle.Shape]; empty while it is measured. */
    heights: List<Float> = emptyList(),
    /** How many of the shape's bars are known (the rest are dots), and whether its sound loads now (DESIGN part 22). */
    known: Int = heights.size,
    loading: Boolean = false,
) {
    val moving = playing && !reduceMotion()
    when (style) {
        // The mini player's is the same shape, low (its foot's 6 dp, the bars' round ends inside).
        SeekStyle.Shape -> if (big) Shape(progress, heights, color, track, modifier, known, loading) else Shape(progress, heights, color, track, modifier, known, loading, shapeHeight = 6.dp)
        SeekStyle.Wave -> {
            val wave by animateFloatAsState(if (moving) 1f else 0f, tween(400), label = "wave")
            LinearWavyProgressIndicator(
                progress = { progress },
                amplitude = { wave },
                color = color,
                trackColor = track,
                wavelength = if (big) 36.dp else 24.dp,
                modifier = modifier.fillMaxWidth().height(if (big) 14.dp else 6.dp),
            )
        }
        SeekStyle.Line, SeekStyle.Thick -> {
            val thick = style == SeekStyle.Thick
            val size by animateDpAsState(
                when {
                    thick && big -> 10.dp
                    thick -> 5.dp
                    big -> 4.dp
                    else -> 3.dp
                },
                label = "bar",
            )
            Bar(progress, size, color, track, modifier)
        }
    }
}

/**
 * The song's shape as the seek bar: thin rounded bars, loud parts tall and quiet ones short,
 * the part played in `color`. Where the shape is not known yet (a stream still loading, a song
 * not measured, an outside player's song), the style's own quiet waiting form: low even bars,
 * never another style (PORT-1123 A9).
 */
@Composable
fun Shape(progress: Float, heights: List<Float>, color: Color, track: Color, modifier: Modifier = Modifier, known: Int = heights.size, loading: Boolean = false, shapeHeight: Dp = 36.dp) {
    val bars = heights.ifEmpty { QuietShape }
    val count = bars.size
    val knownBars = if (heights.isEmpty()) 0 else known.coerceIn(0, count)
    val reduce = reduceMotion()
    // DESIGN part 22. What moves, kept out of Compose's state so a change of it draws only this
    // bar: the parts that came (each rises from the dots), and when the wave began or ended.
    val moves = remember { ShapeMoves() }
    if (moves.lastKnown < 0 || knownBars < moves.lastKnown) moves.lastKnown = knownBars
    else if (knownBars > moves.lastKnown) {
        moves.rises += ShapeRise(moves.lastKnown, knownBars, nowMs())
        moves.lastKnown = knownBars
    }
    // The wave: only while the sound loads now and the shape is not whole (none with Reduce motion).
    val waveOn = loading && knownBars < count && !reduce
    if (waveOn && moves.waveFrom == 0L) { moves.waveFrom = nowMs(); moves.waveOff = 0L }
    if (!waveOn && moves.waveFrom != 0L && moves.waveOff == 0L) moves.waveOff = nowMs()
    // The frame's time, read only where the bar is drawn: frames are asked only while the wave,
    // its fade, or a rise shows; then the loop ends and a still bar asks for none.
    val frame = remember { androidx.compose.runtime.mutableLongStateOf(0L) }
    LaunchedEffect(waveOn, knownBars) {
        while (true) {
            androidx.compose.runtime.withFrameMillis { }
            val now = nowMs()
            frame.longValue = now
            moves.rises.removeAll { now - it.at > RiseSpan + 50 }
            val fading = moves.waveOff != 0L && now - moves.waveOff < WaveFade
            if (!fading && moves.waveOff != 0L) { moves.waveFrom = 0L; moves.waveOff = 0L }
            if (!waveOn && !fading && moves.rises.isEmpty()) break
        }
    }
    // A low one (the mini player's) keeps its bars' round ends inside its height.
    val low = shapeHeight < 20.dp
    androidx.compose.foundation.Canvas(modifier.fillMaxWidth().height(shapeHeight)) {
        val now = frame.longValue.takeIf { it > 0L } ?: nowMs()
        val step = size.width / count
        val bar = (step * 0.62f).coerceAtLeast(1f).let { if (low) it.coerceAtMost(size.height / 2f) else it }
        val played = progress.coerceIn(0f, 1f) * size.width
        // The bars' height, less their round ends where those must stay inside.
        val room = if (low) (size.height - bar).coerceAtLeast(0f) else size.height
        val dot = 0.12f * room
        // The wave's head, in bars: from 4 before the known end to past the bar's end, at a steady
        // 46 bars a second (the demo), again and again; its strength fades out when it ends.
        val waveStrength = when {
            moves.waveFrom == 0L -> 0f
            moves.waveOff != 0L -> (1f - (now - moves.waveOff) / WaveFade.toFloat()).coerceIn(0f, 1f)
            else -> 1f
        }
        val span = (count - knownBars) + 10
        val head = knownBars - 4 + ((now - moves.waveFrom) / 1000f * 46f) % span
        bars.forEachIndexed { i, h ->
            val x = i * step + step / 2
            var tall: Float
            var ink = if (x <= played) color else track
            if (i < knownBars) {
                val full = (0.12f + h.coerceIn(0f, 1f) * 0.88f) * room
                val rise = moves.rises.lastOrNull { i >= it.from && i < it.to }
                tall = full
                if (rise != null) {
                    if (reduce) {
                        // Reduce motion: the new bars fade in (150 ms), over their dots.
                        val a = ((now - rise.at) / 150f).coerceIn(0f, 1f)
                        tall = dot + (full - dot) * a
                        ink = ink.copy(alpha = ink.alpha * (0.5f + 0.5f * a))
                    } else {
                        // One after another from the left (over 180 ms), each in 220 ms, ease-out.
                        val start = rise.at + (i - rise.from).toFloat() / (rise.to - rise.from).coerceAtLeast(1) * 180f
                        val t = ((now - start) / 220f).coerceIn(0f, 1f)
                        val grow = 1f - (1f - t) * (1f - t) * (1f - t)
                        tall = dot + (full - dot) * grow
                    }
                }
            } else {
                // A dot; under the wave it rises to a short line (40 % of the bar at the peak) and
                // brightens (20 % to 50 % white).
                val d = (i - head) / 2.6f
                val lift = if (waveStrength > 0f) kotlin.math.exp(-d * d) * waveStrength else 0f
                tall = dot + lift * 0.42f * room
                // (A low one sits on any page's colour, a light one too: in its own colour there.)
                if (lift > 0.01f && x > played) ink = (if (low) color else Color.White).copy(alpha = 0.2f + 0.3f * lift)
            }
            drawLine(
                ink,
                androidx.compose.ui.geometry.Offset(x, (size.height - tall) / 2),
                androidx.compose.ui.geometry.Offset(x, (size.height + tall) / 2),
                strokeWidth = bar,
                cap = androidx.compose.ui.graphics.StrokeCap.Round,
            )
        }
    }
}

/** A part of the shape that came at `at` (ms): bars `from` until `to` rise (DESIGN part 22). */
private class ShapeRise(val from: Int, val to: Int, val at: Long)

/** What moves on a shape seek bar, outside Compose's state (only the draw reads it). */
private class ShapeMoves {
    var lastKnown = -1
    val rises = mutableListOf<ShapeRise>()
    var waveFrom = 0L
    var waveOff = 0L
}

/** The whole rise of a part: 180 ms from the first bar to the last, each 220 ms. */
private const val RiseSpan = 400L
private const val WaveFade = 200L

private fun nowMs(): Long = System.nanoTime() / 1_000_000

/** The Shape style's waiting form: low even bars. */
private val QuietShape = List(90) { 0f }

/**
 * The shape of `song` for the seek bar, `count` parts, for EVERY item (a library song, a
 * source's song, a video, a server's song; the core's `waveform_shape`): a stream's shape fills
 * in as it loads (asked again every 3 s while "partial" or "waiting"); the part not known yet,
 * and a song with no shape ("none": an outside player plays it), are the waiting form's low
 * even bars. None for songs on the computer.
 */
/** A seek bar's shape: its bars, how many are known, and whether its sound loads now (DESIGN part 22). */
class SeekShape(val heights: List<Float>, val known: Int, val loading: Boolean)

@Composable
fun rememberShape(song: fyi.nnx.needle.core.Song, count: Int = 90, style: SeekStyle = seekStyle()): SeekShape {
    val wanted = style == SeekStyle.Shape && !song.onComputer()
    // The core's `sound_loading` for this item (the wave runs only while it is true).
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val loadingNow by remember(song.id) { androidx.compose.runtime.derivedStateOf { playbackState.value?.let { it.current?.id == song.id && it.soundLoading } == true } }
    var knownBars by remember(song.id) { androidx.compose.runtime.mutableIntStateOf(0) }
    val shape by androidx.compose.runtime.produceState(emptyList<Float>(), song.id, wanted) {
        value = emptyList()
        var asked = 0
        while (wanted) {
            val answer = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                runCatching { NeedleApp.instance.core.waveformShape(song.id, count.toUInt()) }.getOrNull()
            }
            val state = answer?.state ?: "waiting"
            val heights = answer?.heights.orEmpty()
            val next = when {
                state == "known" && heights.isNotEmpty() -> heights
                state == "partial" && heights.isNotEmpty() -> {
                    // Up to what is known; the rest waits as low bars.
                    val known = (answer!!.knownUntil.coerceIn(0.0, 1.0) * count).toInt()
                    List(count) { i -> if (i < known) heights.getOrElse(i) { 0f } else 0f }
                }
                else -> emptyList()
            }
            val nextKnown = when {
                state == "known" && heights.isNotEmpty() -> count
                state == "partial" && heights.isNotEmpty() -> (answer!!.knownUntil.coerceIn(0.0, 1.0) * count).toInt()
                else -> 0
            }
            // Once some of the shape is known it stays (2026-11-25, the owner's phone): a source
            // that keeps nothing has its shape only while its song downloads; after that the core
            // says "waiting" again, and the bar went flat. As the desktop does, the last shape stays.
            if (next.isNotEmpty() || value.isEmpty()) { value = next; knownBars = nextKnown }
            if (state == "known" || state == "none") break
            // While its sound loads now, every 0.5 s (a repeat ask is cheap: the core measures
            // again only when bytes came); else each second while it comes, then every 3 s.
            kotlinx.coroutines.delay(if (loadingNow) 500 else if (asked++ < 60) 1_000 else 3_000)
        }
    }
    return SeekShape(shape, knownBars, loadingNow)
}

/** A flat bar: the track, and the part played over it. */
@Composable
fun Bar(progress: Float, size: Dp, color: Color, track: Color, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().height(size.coerceAtLeast(14.dp)), contentAlignment = Alignment.CenterStart) {
        Box(Modifier.fillMaxWidth().height(size).clip(CircleShape).background(track))
        Box(Modifier.fillMaxWidth(progress.coerceIn(0f, 1f)).height(size).clip(CircleShape).background(color))
    }
}
