package fyi.nnx.needle.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.core.Song

/**
 * Needle's own icons where Material has none of the right shape (the same drawings as the
 * Windows app's, `crates/needle/src/ui/assets.rs`), on a 24 grid. An Icon's tint colours them.
 */
private fun needleIcon(name: String, build: ImageVector.Builder.() -> Unit): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply(build).build()

private fun ImageVector.Builder.stroke(d: String, width: Float = 2f) = addPath(
    PathParser().parsePathString(d).toNodes(),
    stroke = SolidColor(Color.Black),
    strokeLineWidth = width,
    strokeLineCap = StrokeCap.Round,
    strokeLineJoin = StrokeJoin.Round,
)

private fun ImageVector.Builder.filled(d: String) = addPath(PathParser().parsePathString(d).toNodes(), fill = SolidColor(Color.Black))

/** A circle as a path (centre, radius). */
private fun circle(cx: Float, cy: Float, r: Float) = "M${cx - r},$cy a$r,$r 0 1,0 ${2 * r},0 a$r,$r 0 1,0 ${-2 * r},0z"

/** Lyrics (PORT-1123 A7): a speech bubble with quotation marks in it, everywhere it shows. */
val LyricsIcon: ImageVector by lazy {
    needleIcon("Lyrics") {
        stroke("M6.5 3.8h11a3 3 0 0 1 3 3v6.7a3 3 0 0 1-3 3h-5.8l-4.3 3.6a.5.5 0 0 1-.8-.4v-3.2h-.1a3 3 0 0 1-3-3V6.8a3 3 0 0 1 3-3z")
        filled(circle(9.4f, 11.4f, 1.65f))
        stroke("M7.85 11.2c0-1.9.8-3.1 2.3-3.7", 1.5f)
        filled(circle(14.6f, 11.4f, 1.65f))
        stroke("M13.05 11.2c0-1.9.8-3.1 2.3-3.7", 1.5f)
    }
}

/** The quality badge's mark (Lossless, Hi-Res Lossless; A6): a small record, Needle's own. */
val LosslessMark: ImageVector by lazy {
    needleIcon("Lossless") {
        stroke(circle(12f, 12f, 8.4f), 2.6f)
        filled(circle(12f, 12f, 3.1f))
    }
}

/**
 * The quality badge (PORT-1123 A6), in place of the plain format text: "Hi-Res Lossless" or
 * "Lossless" with Needle's small record before it, else the format's own name ("AAC"). The level
 * is the core's (`Song.quality_level`; "" is a lossy format). `exact`: the exact format ("FLAC
 * 24/96"), shown on a long press as before.
 */
class QualityBadge(val label: String, val lossless: Boolean, val exact: String)

/** The song's badge; null when its format is not known. */
fun Song.qualityBadge(): QualityBadge? {
    val exact = quality.ifEmpty { format }.trim()
    val name = format.trim().ifEmpty { exact }
    return when {
        qualityLevel == "hi-res-lossless" -> QualityBadge("Hi-Res Lossless", true, exact)
        qualityLevel == "lossless" -> QualityBadge("Lossless", true, exact)
        name.isNotEmpty() -> QualityBadge(name, false, exact)
        else -> null
    }
}

/**
 * The badge's mark and words, in `color` (the holder is the caller's). TalkBack reads the exact
 * format; a long press shows it on the app's message line.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun QualityBadgeText(badge: QualityBadge, color: Color, modifier: Modifier = Modifier) {
    Row(
        modifier
            .combinedClickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onLongClickLabel = "Show the exact format",
                onLongClick = { showMessage(badge.exact) },
                onClick = {},
            )
            .semantics { contentDescription = if (badge.exact.isNotEmpty() && badge.exact != badge.label) "${badge.label}, ${badge.exact}" else badge.label },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (badge.lossless) Icon(LosslessMark, contentDescription = null, tint = color, modifier = Modifier.size(11.dp))
        Text(badge.label, style = MaterialTheme.typography.labelMedium, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
