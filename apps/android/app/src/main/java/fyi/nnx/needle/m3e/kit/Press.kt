package fyi.nnx.needle.m3e.kit

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.M3Corners

/**
 * The press squash (polish rule "Press squash"): the thing shrinks about 4 % while held and
 * springs back. Give it the same [interaction] as the button's, so the two follow one press.
 * With Reduce motion it stays still.
 */
@Composable
fun Modifier.pressSquash(interaction: MutableInteractionSource, amount: Float = 0.04f): Modifier {
    val pressed by interaction.collectIsPressedAsState()
    val reduce = LocalReduceMotion.current
    val scale by animateFloatAsState(
        if (pressed && !reduce) 1f - amount else 1f,
        spring(dampingRatio = 0.6f, stiffness = 900f),
        label = "squash",
    )
    return graphicsLayer { scaleX = scale; scaleY = scale }
}

/**
 * A row's or a tile's press: a soft rounded fill (not an edge-to-edge ripple) and the squash.
 * Use on whole rows and tiles; buttons have their own.
 */
@Composable
fun Modifier.softPress(onClick: () -> Unit, shape: Shape = M3Corners.Cover, onClickLabel: String? = null, role: Role? = null, squash: Boolean = true): Modifier {
    val interaction = remember { MutableInteractionSource() }
    return (if (squash) pressSquash(interaction, 0.02f) else this)
        .clip(shape)
        .clickable(interaction, ripple(), onClickLabel = onClickLabel, role = role, onClick = onClick)
}

/** The light haptic ticks of the polish rules: toggles, slider stops, seek start, a dragged row. */
object Haptics {
    fun toggle(haptic: HapticFeedback, on: Boolean) =
        haptic.performHapticFeedback(if (on) HapticFeedbackType.ToggleOn else HapticFeedbackType.ToggleOff)

    fun tick(haptic: HapticFeedback) = haptic.performHapticFeedback(HapticFeedbackType.SegmentTick)

    fun press(haptic: HapticFeedback) = haptic.performHapticFeedback(HapticFeedbackType.ContextClick)
}

/** The haptics in this composition: `val haptic = rememberHaptic()`, then `Haptics.tick(haptic)`. */
@Composable
fun rememberHaptic(): HapticFeedback = LocalHapticFeedback.current
