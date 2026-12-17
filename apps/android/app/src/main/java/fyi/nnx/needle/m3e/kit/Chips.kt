package fyi.nnx.needle.m3e.kit

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.dp

/**
 * A row of chips (Search's filters, a page's kinds) that scrolls sideways when it does not fit,
 * and then fades out at the edge it continues past: never a cut-off sliver (polish rule).
 * [contentPadding] is inside the scroll, so the first chip lines up with the page's text.
 */
@Composable
fun FadingChipRow(
    modifier: Modifier = Modifier,
    contentPadding: PaddingValues = PaddingValues(horizontal = 16.dp),
    content: @Composable RowScope.() -> Unit,
) {
    val scroll = rememberScrollState()
    val start by animateFloatAsState(if (scroll.canScrollBackward) 1f else 0f, label = "fade start")
    val end by animateFloatAsState(if (scroll.canScrollForward) 1f else 0f, label = "fade end")
    Row(
        modifier
            .fillMaxWidth()
            .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
            .drawWithContent {
                drawContent()
                val fade = (40.dp.toPx() / size.width.coerceAtLeast(1f)).coerceAtMost(0.5f)
                val rtl = layoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl
                drawRect(
                    Brush.horizontalGradient(
                        0f to Color.Black.copy(alpha = 1f - (if (rtl) end else start)),
                        fade to Color.Black,
                        1f - fade to Color.Black,
                        1f to Color.Black.copy(alpha = 1f - (if (rtl) start else end)),
                    ),
                    blendMode = BlendMode.DstIn,
                )
            }
            .horizontalScroll(scroll)
            .padding(contentPadding),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

/** A filter chip for [FadingChipRow]: a check when picked, the picked one in the secondary container. */
@Composable
fun M3FilterChip(label: String, selected: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val haptic = rememberHaptic()
    FilterChip(
        selected = selected,
        onClick = { Haptics.tick(haptic); onClick() },
        label = { Text(label, maxLines = 1) },
        modifier = modifier,
        leadingIcon = if (selected) ({ Icon(Icons.Rounded.Check, null, Modifier.size(FilterChipDefaults.IconSize)) }) else null,
        colors = FilterChipDefaults.filterChipColors(
            selectedContainerColor = MaterialTheme.colorScheme.secondaryContainer,
            selectedLabelColor = MaterialTheme.colorScheme.onSecondaryContainer,
            selectedLeadingIconColor = MaterialTheme.colorScheme.onSecondaryContainer,
        ),
    )
}
