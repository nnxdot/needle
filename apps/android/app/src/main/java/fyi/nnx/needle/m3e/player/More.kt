package fyi.nnx.needle.m3e.player

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.LibraryAdd
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.CookieCover
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.ToolSheetHost
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Sheet
import fyi.nnx.needle.ui.SongFileRows
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.VideoUi
import fyi.nnx.needle.ui.addSourceSongs
import fyi.nnx.needle.ui.asCatalogueSong
import fyi.nnx.needle.ui.ratingWrite
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.ui.openAlbumOf
import fyi.nnx.needle.ui.openArtistOf
import fyi.nnx.needle.ui.openIn
import fyi.nnx.needle.ui.openInBrowser
import fyi.nnx.needle.ui.openSongArtist
import fyi.nnx.needle.ui.rememberNotInLibrary
import fyi.nnx.needle.ui.restNote
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.shownCover
import fyi.nnx.needle.ui.songCommands
import fyi.nnx.needle.ui.sourceRadio
import fyi.nnx.needle.ui.startRadioFrom
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import fyi.nnx.needle.ui.Tool as RestTool

private val core get() = NeedleApp.instance.core

/**
 * The player's More sheet (more "More"): every item of today's player menu, in M3E's parts.
 * The song first (its small cookie, its name, its stars or "Not in your library"); what is done
 * with it and where it goes, as tonal pills; the look as a connected group; a row for each tool
 * not in the tools bar (with what it is set to); then the rare ones (keep or save the file, edit
 * tags, time the lyrics, open in its source, the plugins' commands). A tool the song cannot use
 * rests: dim, with its one quiet line.
 */
@Composable
internal fun MoreSheet(song: Song, inPane: Boolean) {
    val ui = LocalPlayerUi.current
    val open = rememberOpenFromPlayer()
    val playback = NowPlaying.rememberPlayback()
    val tools = rememberToolsOn()
    val look = rememberShownLook(song)
    val shown = if (inPane) ui.section.displayLook(look) else look
    val inBar = rememberChosenTools(song).toSet()
    val mine = !song.onComputer()
    val video = song.isVideo
    val outside = mine && !video && rememberNotInLibrary(song)
    val fromSource = if (outside) song.asCatalogueSong() else null
    val other = playback.value?.otherVersion
    val speaker = speakerInUse()
    val close = { ui.more = false }
    // What opens something else (a page, another sheet) closes this sheet first.
    fun act(work: () -> Unit) {
        close()
        work()
    }
    ToolSheetHost(onDismiss = close) {
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(horizontal = 16.dp).padding(bottom = 16.dp)) {
            // The song.
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                CookieCover(song.shownCover, Modifier.size(56.dp))
                Column(Modifier.weight(1f)) {
                    Text(
                        song.shownTitle.ifEmpty { song.title },
                        style = MaterialTheme.typography.titleLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.semantics { heading() },
                    )
                    when {
                        outside -> Text("Not in your library", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        mine -> Stars(song)
                        else -> Text("On your computer", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
            if (mine) {
                Column(Modifier.fillMaxWidth().padding(top = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (fromSource != null) {
                            Pill(Icons.Rounded.LibraryAdd, "Add to library", "Add to library", Modifier.weight(1f)) { act { addSourceSongs(listOf(fromSource)) } }
                            if (Sources.named(fromSource.source.id)?.canRadio == true) {
                                Pill(Icons.Rounded.Radio, "Radio", "Start radio", Modifier.weight(1f)) { act { sourceRadio(fromSource.source.id, "song", song.sourceItemId, song.title) } }
                            }
                        } else if (!outside) {
                            Pill(Icons.AutoMirrored.Rounded.PlaylistAdd, "Playlist", "Add to a playlist", Modifier.weight(1f)) { act { Ui.sheet.value = Sheet.AddToPlaylist(listOf(song.id)) } }
                            Pill(Icons.Rounded.Radio, "Radio", "Start radio", Modifier.weight(1f)) { act { startRadioFrom(song) } }
                        }
                    }
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        val album = song.album.ifBlank { "Unknown album" }
                        val artist = song.artist.ifBlank { "Unknown artist" }
                        Pill(Icons.Rounded.Album, album, "Go to the album, $album", Modifier.weight(1f)) { act { openAlbumOf(song, open) } }
                        if (song.artists.size < 2) Pill(Icons.Rounded.Person, artist, "Go to the artist, $artist", Modifier.weight(1f)) { act { openArtistOf(song, open) } }
                    }
                    if (song.artists.size >= 2) Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        song.artists.forEach { a -> Pill(Icons.Rounded.Person, a.name, "Go to the artist, ${a.name}", Modifier.widthIn(max = 220.dp)) { act { openSongArtist(song, a, open) } } }
                    }
                }
            }
            // The look.
            Text("Look", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(start = 8.dp, top = 20.dp, bottom = 8.dp))
            val looks = playerLooks(song)
            ConnectedGroup(looks.map { it.label }, looks.indexOf(shown), { index ->
                val next = looks[index]
                if (inPane) {
                    ui.section = PlayerSection.forLook(next)
                    close()
                }
                if (!inPane || next != Look.Lyrics) ui.pick(next, song)
            })
            // The tools not in the bar, and the player's own rows.
            Column(Modifier.padding(top = 12.dp)) {
                if (!inPane && Tool.Lyrics !in inBar) MoreRow(Tool.Lyrics.icon, "Lyrics", if (shown == Look.Lyrics) "Showing" else null) {
                    close()
                    ui.pick(if (shown == Look.Lyrics) Look.Cover else Look.Lyrics, song)
                }
                if (!inPane && Tool.UpNext !in inBar) MoreRow(Tool.UpNext.icon, "Up next") { close(); ui.tool = Tool.UpNext }
                if (other != null && fyi.nnx.needle.video.VideoClock.offered() && Tool.Video !in inBar) {
                    MoreRow(Tool.Video.icon, if (other.isVideo) "Switch to the video" else "Switch to the song") { act { runCatching { core.switchVersion() } } }
                }
                if (Tool.Loop !in inBar) MoreRow(Tool.Loop.icon, "A-B loop", loopText(song.id, tools.loop), rest = restNote(RestTool.AbLoop)) { act { loopStep(song.id) } }
                if (mine && Tool.Speed !in inBar) MoreRow(Tool.Speed.icon, "Speed and pitch", speedName(tools.speed), rest = restNote(RestTool.Speed)) { close(); ui.tool = Tool.Speed }
                if (mine && Tool.Eq !in inBar) MoreRow(Tool.Eq.icon, "Equalizer", if (tools.eq) "On" else "Off", rest = restNote(RestTool.Eq)) { close(); ui.tool = Tool.Eq }
                MoreRow(Icons.Rounded.Fullscreen, "Full screen") {
                    act { if (shown == Look.Video) { VideoUi.full.value = true } else openFullVisualizer() }
                }
                if (shown == Look.Video) MoreRow(Tool.Video.icon, "Video quality and glow") { close(); ui.tool = Tool.Video }
                if (Tool.Sleep !in inBar) MoreRow(Tool.Sleep.icon, "Sleep timer", tools.sleep?.let { minutesLeft(it.remaining) } ?: "Off") { close(); ui.tool = Tool.Sleep }
                if (Tool.Speakers !in inBar) MoreRow(Tool.Speakers.icon, "Play on", speaker, rest = restNote(RestTool.Speakers)) { close(); ui.tool = Tool.Speakers }
            }
            if (mine) {
                Box(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp).height(1.dp).background(MaterialTheme.colorScheme.outlineVariant))
                SongFileRows(song, { _, work -> act(work) }, fromPlayer = true) { icon, label, click -> MoreRow(icon, label, onClick = click) }
                if (Tool.Timing !in inBar) MoreRow(Tool.Timing.icon, "Time the lyrics", rest = restNote(RestTool.TimingEditor)) { act { open(Route.Timing(song.id)) } }
                if (video) song.source?.let { s -> openIn(s.name, song.webUrl) }?.let { (label, url) ->
                    MoreRow(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } }
                }
                fromSource?.let { s -> openIn(s.source.name, s.webUrl) }?.let { (label, url) ->
                    MoreRow(Icons.AutoMirrored.Rounded.OpenInNew, label) { act { openInBrowser(url) } }
                }
                if (!outside) songCommands().forEach { (plugin, command) ->
                    MoreRow(Icons.Rounded.Extension, command.title) { act { runCatching { core.runPluginCommand(plugin, command.id, listOf(song.id)) } } }
                }
            }
        }
    }
}

/** A song's five stars: a tap sets them, a tap on the same one clears them. */
@Composable
private fun Stars(song: Song) {
    val haptic = rememberHaptic()
    var stars by remember(song.id) { mutableIntStateOf(song.rating.toInt()) }
    LaunchedEffect(song.id) {
        withContext(Dispatchers.IO) { runCatching { core.rating(song.id).toInt() }.getOrNull() }?.let { stars = it }
    }
    Row(Modifier.padding(top = 2.dp)) {
        (1..5).forEach { n ->
            IconButton(
                onClick = {
                    Haptics.tick(haptic)
                    val want = if (stars == n) 0 else n
                    val was = stars
                    stars = want
                    ratingWrite(song, { core.rate(song.id, want.toUByte()) }, { stars = was; showMessage("Could not rate it: ${it.message}") }) {
                        showMessage(if (want == 0) "Stars taken off" else "Rated ${"★".repeat(want)}")
                    }
                },
                modifier = Modifier.size(36.dp).semantics { selected = n == stars },
            ) {
                Icon(
                    if (n <= stars) Icons.Rounded.Star else Icons.Rounded.StarBorder,
                    contentDescription = if (n == 1) "1 star" else "$n stars",
                    tint = if (n <= stars) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(22.dp),
                )
            }
        }
    }
}

/** One of More's pills: a tonal full pill with an icon and one line. `job`: what a screen reader says. */
@Composable
private fun Pill(icon: ImageVector, label: String, job: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Row(
        modifier
            .heightIn(min = 48.dp)
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.secondaryContainer)
            .clickable(role = Role.Button, onClick = onClick)
            .clearAndSetSemantics { contentDescription = job }
            .padding(start = 16.dp, end = 18.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.onSecondaryContainer, modifier = Modifier.size(20.dp))
        Text(label, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSecondaryContainer, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A plain row of More: an icon, the words, and what it is set to; resting, it is dim with its line. */
@Composable
private fun MoreRow(icon: ImageVector, label: String, value: String? = null, rest: String? = null, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clip(CircleShape)
            .then(if (rest == null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .semantics(mergeDescendants = true) { if (value != null) stateDescription = value }
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.alpha(if (rest != null) 0.45f else 1f))
        Column(Modifier.weight(1f).padding(vertical = 6.dp)) {
            Text(label, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.alpha(if (rest != null) 0.45f else 1f))
            if (rest != null) Text(rest, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (value != null && rest == null) Text(value, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 180.dp).clearAndSetSemantics {})
    }
}
