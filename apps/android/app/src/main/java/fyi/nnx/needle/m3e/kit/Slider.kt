package fyi.nnx.needle.m3e.kit

import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

/**
 * The M3E slider: Material's Expressive slider (a handle with a gap around it, the stops as
 * dots), with a light haptic tick at each stop. [thick] gives the big track of the tool sheets
 * (speed, sleep, bass boost); the thin one is for settings rows.
 *
 * [steps] works as in Material's Slider: the number of stops between the two ends.
 */
@Composable
fun M3Slider(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
    valueRange: ClosedFloatingPointRange<Float> = 0f..1f,
    steps: Int = 0,
    thick: Boolean = false,
    enabled: Boolean = true,
    valueLabel: (Float) -> String = { if (valueRange == 0f..1f) "${(it * 100).roundToInt()}%" else "%.2f".format(it) },
    onValueChangeFinished: (() -> Unit)? = null,
) {
    val haptic = rememberHaptic()
    val interaction = remember { MutableInteractionSource() }
    val colors = SliderDefaults.colors(
        thumbColor = MaterialTheme.colorScheme.primary,
        activeTrackColor = MaterialTheme.colorScheme.primary,
        inactiveTrackColor = MaterialTheme.colorScheme.surfaceContainerHighest,
        activeTickColor = MaterialTheme.colorScheme.onPrimary,
        inactiveTickColor = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    val stop: (Float) -> Int = { v ->
        if (steps <= 0) -1 else ((v - valueRange.start) / (valueRange.endInclusive - valueRange.start) * (steps + 1)).roundToInt()
    }
    val trackHeight: Dp = if (thick) 16.dp else 8.dp
    val state = remember(steps, valueRange) { SliderState(value, steps, trackRange = valueRange) }
    state.value = value
    Slider(
        state = state,
        onValueChange = {
            if (steps > 0 && stop(it) != stop(value)) Haptics.tick(haptic)
            onValueChange(it)
        },
        modifier = modifier,
        enabled = enabled,
        onValueChangeFinished = onValueChangeFinished,
        colors = colors,
        interactionSource = interaction,
        thumb = {
            val dragging by interaction.collectIsDraggedAsState()
            val pressing by interaction.collectIsPressedAsState()
            Box {
                SliderDefaults.Thumb(interaction, colors = colors, enabled = enabled)
                if (enabled && (dragging || pressing)) ValueBubble(valueLabel(value))
            }
        },
        track = { s: SliderState ->
            SliderDefaults.Track(s, Modifier.height(trackHeight), enabled = enabled, colors = colors)
        },
    )
}

/** Anchor to the thumb or the current band height. A popup clears clipped sheet and list edges. */
@Composable
internal fun ValueBubble(label: String, fraction: Float = 0f, clearance: Dp = 12.dp) {
    val gap = with(LocalDensity.current) { clearance.roundToPx() }
    val position = remember(gap, fraction) {
        object : PopupPositionProvider {
            override fun calculatePosition(anchorBounds: IntRect, windowSize: IntSize,
                layoutDirection: LayoutDirection, popupContentSize: IntSize): IntOffset {
                val x = anchorBounds.center.x - popupContentSize.width / 2
                val y = anchorBounds.top + (anchorBounds.height * fraction).roundToInt() - popupContentSize.height - gap
                return IntOffset(x.coerceIn(0, maxOf(0, windowSize.width - popupContentSize.width)), maxOf(gap, y))
            }
        }
    }
    Popup(popupPositionProvider = position) {
        val colors = MaterialTheme.colorScheme
        Text(label, Modifier.background(colors.primary, CircleShape).padding(horizontal = 14.dp, vertical = 7.dp),
            color = colors.onPrimary, style = MaterialTheme.typography.labelLarge, maxLines = 1)
    }
}
