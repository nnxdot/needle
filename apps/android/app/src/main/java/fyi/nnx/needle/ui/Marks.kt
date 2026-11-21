package fyi.nnx.needle.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.SongSource

/*
 * The mark of where a song, album, artist or playlist is from (DESIGN part 7): drawn where the
 * server mark was, at its size, in the quiet grey. Files on the phone have none.
 * - A music server: the server mark Needle has had.
 * - Apple Music: [AppleMusicMark], a plain placeholder until Apple's own mark is cleared. Apple's
 *   logo is not drawn.
 * - A plugin: the path it brings (SVG path data the core checked), else the plugin mark.
 */

/** Apple Music's mark, by its one name: a placeholder the coordinator swaps for Apple's own. */
val AppleMusicMark: ImageVector get() = Icons.Rounded.MusicNote

/** Settings › Appearance › Mark where songs are from. */
@Composable
fun marksOn(): Boolean = NeedleApp.instance.app.collectAsState().value.serverMark

/** What a source's mark is: a plain icon, or a plugin's own path. */
private sealed interface MarkShape {
    data class Plain(val icon: ImageVector) : MarkShape
    data class Drawn(val path: Path) : MarkShape
}

private val parsed = java.util.concurrent.ConcurrentHashMap<String, Path>()

private fun shapeOf(source: SongSource): MarkShape = when {
    source.kind == "built_in" && source.id == AppleMusicId -> MarkShape.Plain(AppleMusicMark)
    source.kind == "built_in" || source.kind == "catalogue" -> source.mark
        ?.let { d -> parsed[d] ?: runCatching { PathParser().parsePathString(d).toPath() }.getOrNull()?.also { parsed[d] = it } }
        ?.let { MarkShape.Drawn(it) }
        ?: MarkShape.Plain(Icons.Rounded.Extension)
    else -> MarkShape.Plain(Icons.Rounded.Dns)
}

/** The words a screen reader says for a mark. */
fun sourceWords(source: SongSource): String = when (source.kind) {
    "server", "other" -> "On your music server"
    else -> "From ${source.name}"
}

/** A source's mark at `size` (14 in rows, 16 in headers), in the quiet grey. */
@Composable
fun SourceMark(source: SongSource, size: Dp = 14.dp, tint: Color = MaterialTheme.colorScheme.onSurfaceVariant, modifier: Modifier = Modifier) {
    val shape = remember(source.id, source.kind, source.mark) { shapeOf(source) }
    val words = sourceWords(source)
    when (shape) {
        is MarkShape.Plain -> Icon(shape.icon, contentDescription = words, tint = tint, modifier = modifier.size(size))
        is MarkShape.Drawn -> Canvas(modifier.size(size).semantics { contentDescription = words }) {
            val bounds = shape.path.getBounds()
            val side = maxOf(bounds.width, bounds.height).coerceAtLeast(1f)
            val k = this.size.minDimension / side
            translate((this.size.width - bounds.width * k) / 2f, (this.size.height - bounds.height * k) / 2f) {
                scale(k, k, pivot = androidx.compose.ui.geometry.Offset.Zero) {
                    translate(-bounds.left, -bounds.top) { drawPath(shape.path, tint) }
                }
            }
        }
    }
}

/** The mark of a song's source, while the setting is on; nothing for a file on the phone. */
@Composable
fun SongMark(source: SongSource?, size: Dp = 14.dp) {
    if (source == null || !marksOn()) return
    SourceMark(source, size)
}

/** The source of a server's song from before songs carried their source. */
val ServerSource = SongSource(id = "server", name = "your music server", mark = null, kind = "server")
