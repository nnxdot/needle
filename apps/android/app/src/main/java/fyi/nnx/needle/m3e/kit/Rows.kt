package fyi.nnx.needle.m3e.kit

import fyi.nnx.needle.ui.LocalRows
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** The rounded fill of a picked or playing row, inset from the page's edges. */
private val RowShape = RoundedCornerShape(20.dp)

/**
 * A list row (a song, an album in a list, a search hit). Lists stay lists (rule 6). Pressed, it
 * gets a soft rounded fill (not an edge-to-edge ripple). [playing] marks the playing item: a
 * tonal rounded fill, the title in bold and the accent, and the bars badge at the end (polish
 * "What plays is marked"). [picked] is the tonal fill alone (a chosen song, a dragged row).
 *
 * [leading] is usually a [CoverImage] of 48 dp with [fyi.nnx.needle.m3e.M3Corners.Thumb], or a
 * track number; for the playing song in Up next and History, a [CookieCover].
 */
@Composable
fun TonalRow(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    playing: Boolean = false,
    picked: Boolean = false,
    onClick: (() -> Unit)? = null,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
) {
    val rows = LocalRows.current
    val tonal = playing || picked
    Row(
        modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .clip(RowShape)
            .then(if (tonal) Modifier.background(MaterialTheme.colorScheme.secondaryContainer) else Modifier)
            .then(if (onClick != null) Modifier.softPress(onClick, RowShape, squash = false) else Modifier)
            .heightIn(min = rows.height)
            .padding(horizontal = 12.dp, vertical = rows.pad / 2),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(rows.gap),
    ) {
        if (leading != null) Box(contentAlignment = Alignment.Center) { leading() }
        Column(Modifier.weight(1f)) {
            Text(
                title,
                style = MaterialTheme.typography.titleMedium,
                fontWeight = if (playing) FontWeight.Bold else FontWeight.Medium,
                color = when {
                    playing -> MaterialTheme.colorScheme.primary
                    tonal -> MaterialTheme.colorScheme.onSecondaryContainer
                    else -> MaterialTheme.colorScheme.onSurface
                },
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (subtitle != null) Text(
                subtitle,
                style = MaterialTheme.typography.bodyMedium,
                color = if (tonal) MaterialTheme.colorScheme.onSecondaryContainer.copy(alpha = 0.8f) else MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (playing) PlayingBadge()
        if (trailing != null) trailing()
    }
}

/** The small bars badge on what plays (rows, and the corner of a cover in a grid). */
@Composable
fun PlayingBadge(modifier: Modifier = Modifier) {
    Box(
        modifier.size(28.dp).clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.primary),
        contentAlignment = Alignment.Center,
    ) {
        Icon(Icons.Rounded.GraphicEq, "Playing", Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onPrimary)
    }
}
