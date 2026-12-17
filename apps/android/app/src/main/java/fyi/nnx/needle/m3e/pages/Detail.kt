package fyi.nnx.needle.m3e.pages

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ColorFilter
import fyi.nnx.needle.ui.fileUri
import fyi.nnx.needle.ui.fileRequest
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.ui.movingCover
import fyi.nnx.needle.m3e.player.MovingPicture
import fyi.nnx.needle.NeedleApp
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.lerp
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import fyi.nnx.needle.m3e.kit.pressSquash
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.CoverTheme
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.LocalBarRoom
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.Margin

/** From this width a page's head lays the cover at the left, the words and buttons beside it. */
val WideHeadFrom = 530.dp

/**
 * An album, artist or playlist page (drawings calm2 "Album", pages-real "Album, scrolled",
 * "Artist", "Playlist"; more "Album, light"): all of it in the cover's colours as a full tonal
 * scheme (rule 4), a soft wash of the cover's colour at the top that fades out under the head.
 * Back and ⋯ at the top; once the head has scrolled away, the top bar fills, with a small cover,
 * the name and a small Play. The list scrolls under the morphing bar, which folds (the shell
 * watches every list).
 */
@Composable
fun DetailPage(
    art: String?,
    title: String,
    seed: String = title,
    state: LazyListState = rememberLazyListState(),
    round: Boolean = false,
    onPlay: (() -> Unit)? = null,
    onMenu: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    content: LazyListScope.() -> Unit,
) {
    val nav = LocalNav.current
    CoverTheme(art) {
        val scheme = MaterialTheme.colorScheme
        val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
        val folded by remember(state) { derivedStateOf { state.firstVisibleItemIndex > 0 } }
        Box(Modifier.fillMaxSize().background(scheme.background)) {
            Box(
                Modifier.fillMaxWidth().height(top + 420.dp)
                    .background(Brush.verticalGradient(0f to lerp(scheme.background, scheme.primary, 0.18f), 0.56f to lerp(scheme.background, scheme.primary, 0.08f), 1f to scheme.background)),
            )
            LazyColumn(
                Modifier.fillMaxSize(),
                state = state,
                contentPadding = PaddingValues(top = top + 64.dp, bottom = LocalBarRoom.current + 24.dp + WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()),
                content = content,
            )
            // The top bar: Back, then (scrolled) the small cover, the name and Play; ⋯ at the end.
            Row(
                Modifier
                    .fillMaxWidth()
                    .background(if (folded) scheme.surfaceContainer else androidx.compose.ui.graphics.Color.Transparent)
                    .statusBarsPadding()
                    .height(64.dp)
                    .padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                nav.backOrNull()?.let { back -> IconButton(onClick = back) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") } }
                val shown by animateFloatAsState(if (folded) 1f else 0f, label = "head")
                Row(
                    Modifier.weight(1f).graphicsLayer { alpha = shown },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (shown > 0f) {
                        Cover(art, seed, Modifier.size(32.dp), if (round) androidx.compose.foundation.shape.CircleShape else M3Corners.Thumb)
                        Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    }
                }
                if (folded && onPlay != null) FilledIconButton(
                    onClick = onPlay,
                    colors = IconButtonDefaults.filledIconButtonColors(containerColor = scheme.primary, contentColor = scheme.onPrimary),
                ) { Icon(Icons.Rounded.PlayArrow, "Play") }
                actions()
                if (onMenu != null) IconButton(onClick = onMenu) { Icon(Icons.Rounded.MoreVert, "More") }
            }
        }
    }
}

/**
 * The head of an album, artist or playlist page: the big cover (28 dp corners, or a circle for
 * an artist), a small kicker ("SMART PLAYLIST"), the title (the page's one title, at 30), the
 * line under it in the accent when it is a link (the album's artist), the facts ("2018 · 9 songs
 * · 38 min"), then the buttons. Centred on a phone; on a wide page the cover at the left.
 */
@Composable
fun DetailHead(
    cover: @Composable (Modifier) -> Unit,
    title: String,
    kicker: String? = null,
    sub: String? = null,
    onSub: (() -> Unit)? = null,
    facts: String? = null,
    note: String? = null,
    coverSize: Dp = 240.dp,
    logo: String? = null,
    landscapeArt: Boolean = false,
    buttons: (@Composable () -> Unit)? = null,
) {
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val width = maxWidth
        val wide = width >= WideHeadFrom
        if (wide) {
            val side = (width * 0.32f).coerceIn(160.dp, 248.dp)
            val gutter = if (width < 680.dp) Margin else 24.dp
            Row(Modifier.fillMaxWidth().padding(horizontal = gutter, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(gutter), verticalAlignment = Alignment.CenterVertically) {
                cover(if (landscapeArt && width >= 680.dp) Modifier.size(284.dp, 208.dp) else Modifier.size(side))
                Column(Modifier.weight(1f)) {
                    HeadWords(title, logo, kicker, sub, onSub, facts, note, TextAlign.Start)
                    if (buttons != null) Box(Modifier.padding(top = 12.dp).widthIn(max = 480.dp)) { buttons() }
                }
            }
        } else {
            Column(Modifier.fillMaxWidth().padding(horizontal = Margin), horizontalAlignment = Alignment.CenterHorizontally) {
                cover(if (landscapeArt) Modifier.widthIn(max = 460.dp).fillMaxWidth().height(200.dp) else Modifier.size(minOf(coverSize, width * 0.56f)))
                Spacer(Modifier.height(18.dp))
                HeadWords(title, logo, kicker, sub, onSub, facts, note, TextAlign.Center)
                if (buttons != null) Box(Modifier.padding(top = 14.dp)) { buttons() }
            }
        }
    }
}

@Composable
private fun HeadWords(title: String, logo: String?, kicker: String?, sub: String?, onSub: (() -> Unit)?, facts: String?, note: String?, align: TextAlign) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth(), horizontalAlignment = if (align == TextAlign.Center) Alignment.CenterHorizontally else Alignment.Start) {
        if (kicker != null) Text(kicker.uppercase(), style = MaterialTheme.typography.labelMedium, color = scheme.primary, textAlign = align)
        val wordmark = logo?.let { fileRequest(fileUri(it)) }
        var failed by remember(wordmark) { mutableStateOf(false) }
        if (wordmark != null && !failed) {
            coil3.compose.AsyncImage(
                wordmark, title,
                modifier = Modifier.widthIn(max = 280.dp).heightIn(max = 84.dp).semantics { heading() },
                colorFilter = if (logo.endsWith(".own")) null else ColorFilter.tint(scheme.onSurface),
                onError = { failed = true },
            )
        } else {
            Text(title, style = MaterialTheme.typography.headlineMedium, textAlign = align, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
        }
        if (sub != null) {
            val m = if (onSub != null) Modifier.heightIn(min = 32.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(8.dp)).clickable(onClickLabel = "Open", role = androidx.compose.ui.semantics.Role.Button, onClick = onSub).padding(horizontal = 6.dp, vertical = 4.dp) else Modifier
            Text(sub, style = MaterialTheme.typography.titleMedium, color = if (onSub != null) scheme.primary else scheme.onSurfaceVariant, textAlign = align, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = m)
        }
        if (facts != null) Text(facts, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant, textAlign = align, modifier = Modifier.padding(top = 2.dp))
        if (note != null) Text(note, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant, textAlign = align, modifier = Modifier.padding(top = 2.dp))
    }
}

/** A big cover for a page's head (28 dp corners), or a circle for an artist. */
@Composable
fun HeadCover(path: String?, seed: String, modifier: Modifier, shape: Shape = M3Corners.BigCover, moving: Song? = null) {
    Box(modifier.shadow(12.dp, shape, clip = false, spotColor = MaterialTheme.colorScheme.primary.copy(alpha = 0.42f)).clip(shape)) {
        Cover(path, seed, Modifier.matchParentSize(), shape)
        if (moving != null) {
            val app by NeedleApp.instance.app.collectAsState()
            movingCover(moving, app.animatedCovers && !LocalReduceMotion.current)?.let { path ->
                MovingPicture(path, Modifier.matchParentSize())
            }
        }
    }
}

/** A gap of a given height in a page's list. */
@Composable
fun Gap(height: Dp) = Spacer(Modifier.height(height).width(1.dp))

/**
 * A page's buttons under its head: Play (filled, the cover's colour: the area's one strong
 * colour), Shuffle (tonal), then the page's own round buttons ([extra]).
 */
@Composable
fun PlayButtons(onPlay: () -> Unit, onShuffle: (() -> Unit)?, extra: (@Composable RowScope.() -> Unit)? = null) {
    Row(Modifier.widthIn(max = 480.dp).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        val playPress = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
        val shufflePress = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
        androidx.compose.material3.Button(onClick = onPlay, interactionSource = playPress, contentPadding = PaddingValues(horizontal = 8.dp), modifier = Modifier.weight(1f).heightIn(min = 52.dp).pressSquash(playPress)) {
            Icon(Icons.Rounded.PlayArrow, null, Modifier.size(22.dp)); Spacer(Modifier.width(8.dp)); Text("Play", style = MaterialTheme.typography.titleSmall, maxLines = 1)
        }
        if (onShuffle != null) androidx.compose.material3.FilledTonalButton(onClick = onShuffle, interactionSource = shufflePress, contentPadding = PaddingValues(horizontal = 8.dp), modifier = Modifier.weight(1f).heightIn(min = 52.dp).pressSquash(shufflePress)) {
            Icon(Icons.Rounded.Shuffle, null, Modifier.size(22.dp)); Spacer(Modifier.width(8.dp)); Text("Shuffle", style = MaterialTheme.typography.titleSmall, maxLines = 1)
        }
        extra?.invoke(this)
    }
}

/** A round tonal button beside Play and Shuffle (Add to a playlist, Artist radio, Edit). */
@Composable
fun RoundButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, on: Boolean = false, onClick: () -> Unit) {
    val press = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    androidx.compose.material3.FilledTonalIconButton(
        onClick = onClick,
        interactionSource = press,
        modifier = Modifier.size(52.dp).pressSquash(press),
        shape = if (on) M3Corners.Thumb else androidx.compose.foundation.shape.CircleShape,
    ) { Icon(icon, label) }
}

/** A quiet line on a page's list (what it holds, a note, "Released 2018"). */
@Composable
fun PageNote(text: String, modifier: Modifier = Modifier) = Text(
    text,
    style = MaterialTheme.typography.bodyMedium,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    modifier = modifier.fillMaxWidth().padding(horizontal = Margin + 4.dp, vertical = 16.dp),
)
