package fyi.nnx.needle.m3e.player

import androidx.compose.material3.Surface
import androidx.compose.foundation.layout.size
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.OpenInFull
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.m3e.FloatingMiniPlayer
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.adaptive.Fold
import fyi.nnx.needle.m3e.adaptive.FoldRegions
import fyi.nnx.needle.m3e.kit.ConnectedGroup

internal enum class PlayerSection(val label: String) {
    Playing("Playing"), Lyrics("Lyrics"), Queue("Up next");

    fun displayLook(saved: Look): Look = when {
        this == Lyrics -> Look.Lyrics
        saved == Look.Lyrics -> Look.Cover
        else -> saved
    }

    companion object {
        fun forLook(look: Look) = if (look == Look.Lyrics) Lyrics else Playing

        fun forTool(tool: Tool) = when (tool) {
            Tool.Lyrics -> Lyrics
            Tool.UpNext -> Queue
            else -> Playing
        }
    }
}

internal val Tool.hasSection get() = this == Tool.Lyrics || this == Tool.UpNext

/** One selection per player. The queue and lyrics replace the art and keep a transport footer. */
@Composable
internal fun PlayerPane(onOpenPlayer: () -> Unit, modifier: Modifier = Modifier) {
    val song = NowPlaying.rememberSong() ?: return
    val ui = LocalPlayerUi.current
    val app by NeedleApp.instance.app.collectAsState()
    KeepOn(app.keepScreenOnPlayer)
    val section = ui.section
    val look = section.displayLook(rememberShownLook(song))
    BackHandler(!ui.open && section != PlayerSection.Playing) { ui.section = PlayerSection.Playing }
    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
        BoxWithConstraints(
            modifier.fillMaxHeight().clip(M3Corners.Card).background(MaterialTheme.colorScheme.surfaceContainer),
        ) {
            PlayerBackdrop(song, look)
            val narrow = maxWidth < 328.dp
            val tabs = PlayerSection.entries
            Column(Modifier.fillMaxSize().padding(horizontal = 10.dp, vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    if (!narrow) IconButton(onClick = onOpenPlayer) { Icon(Icons.Rounded.OpenInFull, "Expand player") }
                    ConnectedGroup(tabs.map { it.label }, tabs.indexOf(section),
                        { ui.section = tabs[it] }, Modifier.weight(1f), check = false, compact = true)
                    IconButton(onClick = { ui.more = true }) { Icon(Icons.Rounded.MoreVert, "More") }
                }
                if (section == PlayerSection.Playing) {
                    BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                        val room = maxHeight
                        Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
                            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                                LookArea(song, look, compact = false, hero = false, onCover = onOpenPlayer)
                                if (narrow) IconButton(onClick = onOpenPlayer, modifier = Modifier.align(Alignment.TopEnd)) {
                                    Icon(Icons.Rounded.OpenInFull, "Expand player")
                                }
                            }
                            SongParts(song, look, Modifier.heightIn(max = room - minOf(room * 0.27f, 144.dp)),
                                compact = room < 690.dp, inPane = true)
                        }
                    }
                } else {
                    if (section == PlayerSection.Queue) {
                        UpNextBody(onDone = {}, modifier = Modifier.weight(1f), compact = true, showActions = true)
                    } else {
                        LyricsLook(song, Modifier.weight(1f).fillMaxWidth(), compact = true)
                    }
                    FloatingMiniPlayer({ ui.section = PlayerSection.Playing }, null, Modifier.fillMaxWidth().padding(top = 8.dp))
                }
            }
        }
    }
}

/** Controls stay within reach below the hinge while the library is visible above it. */
@Composable
internal fun TabletopDeck(onOpenPlayer: () -> Unit) {
    val song = NowPlaying.rememberSong() ?: return
    val look = rememberShownLook(song)
    val app by NeedleApp.instance.app.collectAsState()
    KeepOn(app.keepScreenOnPlayer)
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surfaceContainer,
        contentColor = MaterialTheme.colorScheme.onSurface) {
        PlayerBackdrop(song, look)
        BoxWithConstraints(Modifier.fillMaxSize()
            .navigationBarsPadding().padding(horizontal = 16.dp, vertical = 8.dp), contentAlignment = Alignment.Center) {
            if (maxWidth >= 580.dp) {
                val side = minOf(maxWidth * 0.26f, maxHeight, 220.dp)
                Row(Modifier.widthIn(max = 840.dp).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(side)) { LookArea(song, look, compact = true, hero = false, onCover = onOpenPlayer) }
                    SongParts(song, look, Modifier.weight(1f), compact = true, tabletopDeck = true)
                }
            } else {
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    FloatingMiniPlayer(onOpenPlayer, null, Modifier.fillMaxWidth())
                    WavySeek(rememberToolsOn().speed)
                }
            }
        }
    }
}

@Composable
internal fun TabletopPlayer(fold: Fold, onClose: () -> Unit) {
    val song = NowPlaying.rememberSong() ?: return
    val ui = LocalPlayerUi.current
    val app by NeedleApp.instance.app.collectAsState()
    KeepOn(app.keepScreenOnPlayer)
    val look = rememberShownLook(song)
    val queue = ui.tool == Tool.UpNext
    BackHandler(queue) { ui.tool = null }
    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
        BoxWithConstraints(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
            PlayerBackdrop(song, look)
            val titleAbove = maxWidth >= 580.dp && look != Look.Lyrics && look != Look.Video && !queue
            FoldRegions(fold, first = {
                Column(Modifier.fillMaxSize()
                    .then(if (PlayerStyle.backdrop || look == Look.Video) Modifier else Modifier.background(MaterialTheme.colorScheme.surfaceContainer))
                    .statusBarsPadding()
                    .padding(horizontal = 8.dp, vertical = 6.dp)) {
                    PlayerTop(song, { if (queue) ui.tool = null else onClose() }, queue = queue)
                    if (queue) {
                        UpNextBody(onDone = { ui.tool = null }, modifier = Modifier.weight(1f), compact = true, showActions = true)
                    } else {
                        Row(Modifier.weight(1f).fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) {
                                LookArea(song, look, compact = true, hero = true)
                            }
                            if (titleAbove) Box(Modifier.weight(1f).padding(end = 16.dp)) { TitleRow(song) }
                        }
                    }
                }
            }, second = {
                Box(Modifier.fillMaxSize().navigationBarsPadding()
                    .padding(horizontal = 12.dp, vertical = 8.dp), contentAlignment = Alignment.Center) {
                    SongParts(song, look, Modifier.widthIn(max = 560.dp), compact = true, showTitle = !titleAbove)
                }
            })
        }
    }
}
