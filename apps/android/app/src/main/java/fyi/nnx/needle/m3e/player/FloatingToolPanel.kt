package fyi.nnx.needle.m3e.player

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.CoverTheme
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.ui.Route

/** A sibling of the bar, anchored to the two shortcuts at its trailing end. */
@Composable
internal fun BoxScope.FloatingToolPanel(player: PlayerUi, page: Route, modifier: Modifier) {
    val tool = player.floatingTool
    val reduce = LocalReduceMotion.current
    LaunchedEffect(page) { player.dismissFloatingTool() }
    BackHandler(tool != null) { player.dismissFloatingTool() }
    if (tool != null) {
        // Consume the dismissing tap before it can start a song underneath. The bar is above this.
        Box(Modifier.matchParentSize().pointerInput(player) {
            detectTapGestures { player.dismissFloatingTool() }
        })
    }
    Box(modifier.statusBarsPadding().padding(top = 12.dp), contentAlignment = Alignment.BottomEnd) {
        AnimatedContent(
            tool, contentAlignment = Alignment.BottomEnd, label = "Floating player tool",
            transitionSpec = {
                (fadeIn(tween(150)) togetherWith fadeOut(tween(100))).using(
                    SizeTransform(clip = false) { _, _ -> if (reduce) snap() else tween(200) },
                )
            },
        ) { active ->
            if (active != null) {
                val song = NowPlaying.rememberSong() ?: return@AnimatedContent
                CoverTheme(NowPlaying.rememberCover(), mini = true) {
                    val colors = MaterialTheme.colorScheme
                    Surface(
                        modifier = Modifier.widthIn(max = 400.dp).fillMaxWidth().heightIn(max = 400.dp)
                            .semantics { paneTitle = active.label },
                        color = colors.surfaceContainerHigh, contentColor = colors.onSurface,
                        shape = M3Corners.Card, shadowElevation = 8.dp,
                        border = BorderStroke(1.dp, colors.outlineVariant.copy(alpha = 0.45f)),
                    ) {
                        Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                Icon(active.icon, null, tint = colors.primary)
                                Text(active.label, Modifier.weight(1f).padding(start = 12.dp),
                                    style = MaterialTheme.typography.titleLarge)
                                IconButton(onClick = { player.dismissFloatingTool() }) {
                                    Icon(Icons.Rounded.Close, "Close " + active.label)
                                }
                            }
                            if (active == Tool.Lyrics) {
                                LyricsLook(song, Modifier.weight(1f), compact = true)
                            } else {
                                UpNextBody(onDone = {}, modifier = Modifier.weight(1f, fill = false),
                                    compact = true, showActions = true)
                            }
                        }
                    }
                }
            }
        }
    }
}
