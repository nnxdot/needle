package fyi.nnx.needle.m3e.kit

import fyi.nnx.needle.m3e.player.PlayerStyle
import fyi.nnx.needle.m3e.player.mask
import fyi.nnx.needle.ui.coverRequest
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import coil3.compose.AsyncImage
import fyi.nnx.needle.m3e.CookieShape
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.ui.fileUri

/**
 * A cover: a song's, an album's, a playlist's. Rounded on the corner scale ([M3Corners.Thumb] for
 * list rows up to 56 dp, [M3Corners.Cover] in grids and shelves, [M3Corners.BigCover] on a page's
 * header). No frame and no shadow. Use [CookieCover] instead only for what is playing.
 *
 * `path` is a file path or a link, as the core gives it (`Song.shownCover`, `Album.artwork`).
 */
@Composable
fun CoverImage(path: String?, modifier: Modifier = Modifier, shape: Shape = M3Corners.Cover, contentDescription: String? = null, fallback: (@Composable () -> Unit)? = null) {
    Box(modifier.clip(shape).background(MaterialTheme.colorScheme.surfaceContainerHighest), contentAlignment = Alignment.Center) {
        val request = if (path.isNullOrBlank()) null else coverRequest(fileUri(path))
        var failed by remember(request) { mutableStateOf(false) }
        if (request == null || failed) {
            if (fallback != null) fallback() else Icon(Icons.Rounded.MusicNote, contentDescription, Modifier.fillMaxSize(0.44f), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        } else {
            AsyncImage(request, contentDescription, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, onError = { failed = true })
        }
    }
}

/**
 * The playing song’s chosen shape (the 12-lobe cookie by default). Only for what plays: the bar,
 * the player, the playing row in Up next and History, the Record look's label, the Visual look.
 * Never for anything else. [turn] (degrees) and [depth] are for the hero motion and the Visual
 * look's breathing; leave them alone elsewhere.
 */
@Composable
fun CookieCover(path: String?, modifier: Modifier = Modifier, turn: Float = 0f, depth: Float = CookieShape.DefaultDepth) {
    val shape = remember(turn, depth) { if (turn == 0f && depth == CookieShape.DefaultDepth) CookieShape.Default else CookieShape(depth, turn) }
    CoverImage(path, modifier, PlayerStyle.cover.mask(small = true, cookie = shape), contentDescription = "Playing now")
}

/**
 * An artist: always a circle (M3E.md rule 1). Without a picture, the name's first letter on a
 * tonal circle.
 */
@Composable
fun ArtistCircle(path: String?, name: String, modifier: Modifier = Modifier) {
    if (path != null) {
        CoverImage(path, modifier, CircleShape, contentDescription = null)
        return
    }
    Box(modifier.clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
        val letter = name.trim().firstOrNull()?.uppercaseChar()
        if (letter != null) {
            Text(letter.toString(), style = MaterialTheme.typography.headlineSmall, color = MaterialTheme.colorScheme.onSecondaryContainer)
        } else {
            Icon(Icons.Rounded.Person, null, tint = MaterialTheme.colorScheme.onSecondaryContainer)
        }
    }
}

/**
 * Your picture: on Home's top bar (and at the foot of a tablet's rail); it opens Settings and
 * your account (rule 7). Needle has no account picture yet, so a person on a tonal circle.
 */
@Composable
fun AvatarButton(onClick: () -> Unit, modifier: Modifier = Modifier) {
    androidx.compose.material3.FilledTonalIconButton(
        onClick = onClick,
        modifier = modifier.size(40.dp),
        shape = CircleShape,
        colors = androidx.compose.material3.IconButtonDefaults.filledTonalIconButtonColors(
            containerColor = MaterialTheme.colorScheme.tertiaryContainer,
            contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
        ),
    ) { Icon(Icons.Rounded.Person, "Settings and your account") }
}
