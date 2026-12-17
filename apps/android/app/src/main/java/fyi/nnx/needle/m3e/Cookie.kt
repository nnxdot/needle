package fyi.nnx.needle.m3e

import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

/**
 * The 12-lobe cookie (M3E.md rule 2): the shape that means "what's playing", and nothing else.
 * Drawn as in the drawings: radius 1 + [depth]·cos(12a), scaled to fit the box. [turn] turns it
 * (degrees), so the hero motion can turn it slightly; [depth] can breathe (the Visual look only).
 */
class CookieShape(
    private val depth: Float = DefaultDepth,
    private val turn: Float = 0f,
    private val lobes: Int = 12,
) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val path = Path()
        val cx = size.width / 2f
        val cy = size.height / 2f
        val r = min(size.width, size.height) / 2f / (1f + depth)
        val start = turn / 180f * PI.toFloat()
        val steps = lobes * 16
        for (i in 0..steps) {
            val a = i.toFloat() / steps * 2f * PI.toFloat()
            val radius = r * (1f + depth * cos(lobes * a))
            val x = cx + radius * cos(a + start - PI.toFloat() / 2f)
            val y = cy + radius * sin(a + start - PI.toFloat() / 2f)
            if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
        }
        path.close()
        return Outline.Generic(path)
    }

    override fun equals(other: Any?) = other is CookieShape && other.depth == depth && other.turn == turn && other.lobes == lobes
    override fun hashCode() = (depth.hashCode() * 31 + turn.hashCode()) * 31 + lobes

    companion object {
        /** The drawings' lobe depth. */
        const val DefaultDepth = 0.055f
        val Default = CookieShape()
    }
}
