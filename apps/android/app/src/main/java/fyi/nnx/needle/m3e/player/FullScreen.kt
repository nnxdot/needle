package fyi.nnx.needle.m3e.player

import androidx.activity.compose.BackHandler
import fyi.nnx.needle.m3e.adaptive.LocalFold
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.CoverTheme
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.kit.CookieCover
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.VideoUi
import fyi.nnx.needle.ui.showsVideo
import fyi.nnx.needle.ui.shownCover
import kotlinx.coroutines.delay

/**
 * What covers the whole screen from the player: the music video's picture full screen
 * (`VideoUi.full`, also when the phone turns on its side) and the visual full screen
 * (`Ui.fullVisualizer`). Both on black with the system bars hidden and the screen kept on; a tap
 * shows Close and the song's name for 3 s; Back closes.
 */
@Composable
fun FullScreens(hasSong: Boolean) {
    val video by VideoUi.full.collectAsState()
    val visualizer by Ui.fullVisualizer.collectAsState()
    when {
        !hasSong -> Unit
        video -> FullVideo {
            // Closed while the phone lies on its side: it stays closed for this item.
            if (VideoUi.fullBySide) VideoUi.sideClosed = NeedleApp.instance.playback.value?.current?.id
            VideoUi.fullBySide = false
            VideoUi.full.value = false
        }
        visualizer -> CoverTheme(NowPlaying.rememberCover()) { FullVisual { Ui.fullVisualizer.value = false } }
    }
}

/** The video's picture on black, as large as the screen lets it; its glow behind when chosen. */
@Composable
private fun FullVideo(onClose: () -> Unit) {
    val playback = NowPlaying.rememberPlayback()
    val current = playback.value?.current
    // The last item stays while the playback has none for a moment (a switch).
    var last by remember { mutableStateOf<Song?>(null) }
    SideEffect { if (current != null) last = current }
    val song = current ?: last ?: return
    val glow by VideoUi.glow.collectAsState()
    FullCover(song, "Close full screen", onClose) {
        if (playback.value.showsVideo()) {
            if (glow) VideoGlow()
            VideoPicture(Modifier.fillMaxSize(), full = true)
        } else CookieCover(song.shownCover, Modifier.align(Alignment.Center).size(240.dp))
    }
}

/** The visual on black: the spectrum ring as large as the screen lets it, the song's cookie in it. */
@Composable
private fun FullVisual(onClose: () -> Unit) {
    val song = NowPlaying.rememberSong() ?: return
    FullCover(song, "Close the visual", onClose) {
        androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
            VisualLook(song, minOf(maxWidth, maxHeight), button = false)
        }
    }
}

@Composable
private fun FullCover(song: Song, closeLabel: String, onClose: () -> Unit, content: @Composable androidx.compose.foundation.layout.BoxScope.() -> Unit) {
    KeepOn(true)
    BackHandler(onBack = onClose)
    val view = LocalView.current
    // Immersive mode affects the whole window, including the browser on the other side.
    if (LocalFold.current?.tabletop != false) DisposableEffect(Unit) {
        val window = (view.context as? android.app.Activity)?.window
        val bars = window?.let { WindowCompat.getInsetsController(it, view) }
        bars?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        bars?.hide(WindowInsetsCompat.Type.systemBars())
        onDispose { bars?.show(WindowInsetsCompat.Type.systemBars()) }
    }
    var chrome by remember { mutableStateOf(true) }
    LaunchedEffect(chrome) {
        if (chrome) {
            delay(3000)
            chrome = false
        }
    }
    Box(
        Modifier
            .fillMaxSize()
            .background(Color.Black)
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) { chrome = !chrome },
    ) {
        content()
        AnimatedVisibility(chrome, Modifier.align(Alignment.BottomStart), enter = fadeIn(), exit = fadeOut()) {
            Column(Modifier.navigationBarsPadding().padding(24.dp)) {
                Text(song.shownTitle.ifEmpty { song.title }, color = Color.White, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(song.artist, color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        AnimatedVisibility(chrome, Modifier.align(Alignment.TopEnd), enter = fadeIn(), exit = fadeOut()) {
            FilledTonalIconButton(onClick = onClose, modifier = Modifier.statusBarsPadding().padding(12.dp)) {
                Icon(Icons.Rounded.Close, contentDescription = closeLabel)
            }
        }
    }
}
