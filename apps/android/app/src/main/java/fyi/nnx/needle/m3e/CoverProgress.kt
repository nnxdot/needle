package fyi.nnx.needle.m3e

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.material3.CircularWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.player.CoverStyle
import fyi.nnx.needle.ui.SeekShape
import fyi.nnx.needle.ui.SeekStyle
import kotlin.math.PI
import kotlin.math.sin

internal val BadgeInset = 8.dp

/** Keep the frame concentric with the thumbnail, including at its rounded corners. */
internal fun CoverStyle.badgeRadius(): Dp = when (this) {
    CoverStyle.Square, CoverStyle.Fill -> M3Corners.ThumbRadius + BadgeInset
    CoverStyle.Round, CoverStyle.Cookie -> BarHeight / 2
}

/** The cover-only player's seek style follows the edge from twelve o'clock, clockwise. */
@Composable
internal fun CoverProgress(
    progress: () -> Float, playing: Boolean, radius: Dp, style: SeekStyle,
    waveform: SeekShape?, modifier: Modifier = Modifier,
) {
    val color = MaterialTheme.colorScheme.primary
    val track = color.copy(alpha = 0.22f)
    val moving = playing && !LocalReduceMotion.current
    if (style == SeekStyle.Wave && radius == BarHeight / 2) {
        CircularWavyProgressIndicator(
            progress = progress, modifier = modifier, color = color, trackColor = track,
            amplitude = { if (moving) 1f else 0f },
        )
        return
    }

    val phase = if (style == SeekStyle.Wave && moving) {
        rememberInfiniteTransition(label = "Cover wave").animateFloat(
            0f, 1f, infiniteRepeatable(tween(1100, easing = LinearEasing)), label = "Wave phase",
        )
    } else null
    Box(modifier.semantics { progressBarRangeInfo = ProgressBarRangeInfo(progress(), 0f..1f) }.drawWithCache {
        val side = size.minDimension
        val inset = minOf(BadgeInset.toPx() / 2, side / 4)
        val r = (radius.toPx() - inset).coerceIn(0f, side / 2 - inset)
        val edge = side - inset
        val diameter = 2 * r
        val outline = Path().apply {
            moveTo(side / 2, inset)
            arcTo(Rect(edge - diameter, inset, edge, inset + diameter), -90f, 90f, false)
            arcTo(Rect(edge - diameter, edge - diameter, edge, edge), 0f, 90f, false)
            arcTo(Rect(inset, edge - diameter, inset + diameter, edge), 90f, 90f, false)
            arcTo(Rect(inset, inset, inset + diameter, inset + diameter), 180f, 90f, false)
            close()
        }
        val measure = PathMeasure().apply { setPath(outline, true) }
        val length = measure.length
        val played = Path()
        val stroke = Stroke((if (style == SeekStyle.Thick) 5.dp else 2.5.dp).toPx(), cap = StrokeCap.Round)
        fun point(distance: Float, height: Float): Offset {
            val tangent = measure.getTangent(distance)
            return measure.getPosition(distance) + Offset(tangent.y, -tangent.x) * height
        }
        onDrawBehind {
            val fraction = progress().coerceIn(0f, 1f)
            if (style == SeekStyle.Shape) {
                val bars = waveform?.heights.orEmpty()
                val count = if (bars.isEmpty()) 90 else bars.size
                val width = (length / count * 0.65f).coerceAtMost(1.6.dp.toPx())
                for (i in 0 until count) {
                    val at = (i + 0.5f) / count
                    val level = if (i < (waveform?.known ?: 0)) bars.getOrNull(i) ?: 0f else 0f
                    val height = level.coerceIn(0f, 1f) * 2.4.dp.toPx()
                    drawLine(if (at <= fraction) color else track, point(at * length, -height),
                        point(at * length, height), strokeWidth = width, cap = StrokeCap.Round)
                }
            } else {
                drawPath(outline, track, style = stroke)
                if (fraction > 0f) {
                    played.reset()
                    if (phase == null) {
                        measure.getSegment(0f, length * fraction, played, true)
                    } else {
                        val cycle = phase.value
                        val steps = (fraction * 200).toInt().coerceAtLeast(1)
                        for (i in 0..steps) {
                            val at = fraction * i / steps
                            val height = sin((at * 12 - cycle) * 2 * PI).toFloat() * 1.6.dp.toPx()
                            val p = point(at * length, height)
                            if (i == 0) played.moveTo(p.x, p.y) else played.lineTo(p.x, p.y)
                        }
                    }
                    drawPath(played, color, style = stroke)
                }
            }
        }
    })
}
