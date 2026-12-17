package fyi.nnx.needle.m3e.kit

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.FilledTonalIconToggleButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.IconToggleButtonShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ToggleButton
import androidx.compose.material3.ToggleButtonDefaults
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * A connected button group (Material's connected toggle buttons) that picks one of [options].
 * With [fill] (the default) it takes the whole width and every button an equal share; labels
 * shrink to fit, with a second line available for longer settings. Compact controls
 * keep one line. The picked one goes fully round and shows a check when [check] is on.
 */
@Composable
fun ConnectedGroup(
    options: List<String>,
    selected: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    fill: Boolean = true,
    check: Boolean = fill,
    compact: Boolean = !fill,
) {
    val haptic = rememberHaptic()
    BoxWithConstraints(modifier) {
        val scale = LocalDensity.current.fontScale
        val room = maxWidth.value / options.size.coerceAtLeast(1) / scale
        val tick = check && room >= (options.maxOfOrNull { it.length } ?: 0) * 7 + 24
        val pad = when {
            room < 78f -> 4.dp
            room < 110f -> 8.dp
            compact -> 10.dp
            else -> 12.dp
        }
        Row(
            if (fill) Modifier.fillMaxWidth() else Modifier,
            horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
        ) {
            options.forEachIndexed { i, label ->
                val on = i == selected
                ToggleButton(
                    checked = on,
                    onCheckedChange = { if (!on) { Haptics.tick(haptic); onSelect(i) } },
                    modifier = (if (fill) Modifier.weight(1f) else Modifier)
                        .heightIn(min = if (compact) 36.dp else 48.dp)
                        .semantics { role = Role.RadioButton },
                    shapes = when (i) {
                        0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                        options.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                        else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                    },
                    colors = ToggleButtonDefaults.colors(
                        containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                        contentColor = MaterialTheme.colorScheme.onSurface,
                        checkedContainerColor = MaterialTheme.colorScheme.primary,
                        checkedContentColor = MaterialTheme.colorScheme.onPrimary,
                    ),
                    contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = pad),
                ) {
                    if (on && tick) Icon(Icons.Rounded.Check, null, Modifier.size(18.dp).padding(end = 2.dp))
                    Text(
                        label,
                        maxLines = if (fill && !compact && label.contains(' ')) 2 else 1,
                        softWrap = fill && !compact && label.contains(' '),
                        textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                        overflow = TextOverflow.Ellipsis,
                        style = if (compact) MaterialTheme.typography.labelMedium else MaterialTheme.typography.labelLarge,
                        autoSize = TextAutoSize.StepBased(minFontSize = 11.sp, maxFontSize = if (compact) 13.sp else 14.sp),
                    )
                }
            }
        }
    }
}

/**
 * An on/off icon button that is round when off and goes to a rounded square when on (rule 3:
 * the heart, shuffle, repeat, day chips, DJ). A light haptic tick on each change.
 */
@Composable
fun SquareToggle(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    icon: ImageVector,
    contentDescription: String,
    modifier: Modifier = Modifier,
    checkedIcon: ImageVector = icon,
    size: Dp = 56.dp,
    enabled: Boolean = true,
) {
    val haptic = rememberHaptic()
    val interaction = remember { MutableInteractionSource() }
    FilledTonalIconToggleButton(
        checked = checked,
        onCheckedChange = { Haptics.toggle(haptic, it); onCheckedChange(it) },
        shapes = IconToggleButtonShapes(
            shape = RoundedCornerShape(size / 2),
            pressedShape = RoundedCornerShape(size / 4),
            checkedShape = RoundedCornerShape(size * 0.3f),
        ),
        modifier = modifier.size(size).pressSquash(interaction).semantics { this.contentDescription = contentDescription },
        enabled = enabled,
        colors = IconButtonDefaults.filledTonalIconToggleButtonColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
            contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            checkedContainerColor = MaterialTheme.colorScheme.primaryContainer,
            checkedContentColor = MaterialTheme.colorScheme.onPrimaryContainer,
        ),
        interactionSource = interaction,
    ) {
        Icon(if (checked) checkedIcon else icon, null)
    }
}

/**
 * Play and Pause in one button that morphs (rule 3): a rounded square while playing, round when
 * paused. The player's is 104 × 76 dp ([PlayButtonSize]); the mini player's 48 dp. One strong
 * colour (primary): it is the area's accent.
 */
@Composable
fun MorphPlayButton(
    playing: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: DpSize = PlayButtonSize,
    container: Color = MaterialTheme.colorScheme.primary,
    content: Color = MaterialTheme.colorScheme.onPrimary,
) {
    val interaction = remember { MutableInteractionSource() }
    val round = minOf(size.width, size.height) / 2
    val corner by animateDpAsState(
        if (playing) minOf(size.width, size.height) * 0.34f else round,
        MaterialTheme.motionScheme.fastSpatialSpec(),
        label = "play corner",
    )
    Box(
        modifier
            .size(size)
            .pressSquash(interaction)
            .clip(RoundedCornerShape(corner))
            .background(container)
            .clickable(interaction, ripple(color = content), role = Role.Button, onClick = onClick)
            .semantics { contentDescription = if (playing) "Pause" else "Play" },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
            null,
            tint = content,
            modifier = Modifier.size(if (size.height >= 64.dp) 36.dp else 24.dp),
        )
    }
}

/** The player's Play: 104 × 76 dp (polish rule). */
val PlayButtonSize = DpSize(104.dp, 76.dp)
