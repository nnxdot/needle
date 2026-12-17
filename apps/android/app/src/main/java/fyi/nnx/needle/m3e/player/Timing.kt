package fyi.nnx.needle.m3e.player

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.LyricTimer
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.clock
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.CookieCover
import fyi.nnx.needle.m3e.kit.CoverImage
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.libraryWrite
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.shownCover

private val core get() = NeedleApp.instance.core

/** A line's time as the editor shows it: 01:13.62. */
private fun stamp(seconds: Double): String {
    val cs = (seconds * 100).toLong().coerceAtLeast(0)
    return "%02d:%02d.%02d".format(cs / 6000, cs / 100 % 60, cs % 100)
}

/**
 * Time the lyrics (Route.Timing; today's ui/Timing.kt, in M3E's parts): tap as each line starts,
 * or each word in Words; −0.2 s and +0.2 s move the line last tapped, Line taps it again, Undo
 * takes the last tap back. The steps are the core's (`LyricTimer`); saved to whose lyrics show.
 * Starts from the song's lyrics (timed ones to fix them), or lines pasted in.
 */
@Composable
fun TimingScreen(route: Route.Timing) {
    val songId = route.songId
    val playback = NowPlaying.rememberPlayback()
    val tags by rememberLoaded(songId) { songTags(songId) }
    val lyricsLoad = rememberLoaded(songId) { lyrics(songId) }
    val lyrics by lyricsLoad
    var pasted by remember { mutableStateOf("") }
    var timer by remember { mutableStateOf<LyricTimer?>(null) }
    var version by remember { mutableIntStateOf(0) }
    LaunchedEffect(lyrics) {
        val l = lyrics ?: return@LaunchedEffect
        if (timer == null && (l.lines.isNotEmpty() || l.plain.isNotBlank())) timer = LyricTimer(l, "")
    }
    val t = timer
    val p = playback.value
    val thisSong = p?.current?.id == songId
    fun step(work: LyricTimer.() -> Unit) {
        t?.work()
        version++
    }
    val canSave = remember(version, t) { t?.changed() == true }
    M3Page(
        "Time the lyrics",
        actions = {
            TextButton(enabled = canSave, onClick = {
                val timed = t ?: return@TextButton
                val owner = lyrics?.belongsTo?.ifEmpty { null } ?: songId
                libraryWrite({ core.saveLyricTimer(owner, timed) }, { showMessage(it.message ?: "Could not save them") }) { saved ->
                    showMessage(if (saved) "Saved the timed lyrics" else "Nothing was tapped yet")
                }
            }) { Text("Save") }
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            // The song, where it is, and how far.
            val s = p?.current?.takeIf { it.id == songId }
            val title = s?.title ?: tags?.title
            if (title != null) {
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (s != null) CookieCover(s.shownCover, Modifier.size(48.dp)) else CoverImage(null, Modifier.size(48.dp), M3Corners.Thumb)
                    Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                        Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(s?.artist ?: tags?.artist.orEmpty(), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                    }
                    if (s != null) Text(
                        if (s.duration > 0) "${clock(p.position)} / ${clock(s.duration)}" else clock(p.position),
                        style = MaterialTheme.typography.labelLarge.tabular,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (s != null && s.duration > 0) LinearWavyProgressIndicator(
                    progress = { (p.position / s.duration).toFloat().coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                )
            }
            if (t == null) {
                Column(Modifier.weight(1f).padding(16.dp)) {
                    Text(
                        if (lyricsLoad.loading) "Loading the lyrics…" else "This song has no lyrics to time. Paste them here, one line per line.",
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (!lyricsLoad.loading) {
                        OutlinedTextField(pasted, { pasted = it }, label = { Text("Lyrics") }, minLines = 6, modifier = Modifier.fillMaxWidth().padding(top = 12.dp))
                        FilledTonalButton(enabled = pasted.isNotBlank(), onClick = { timer = LyricTimer(null, pasted) }, modifier = Modifier.padding(top = 12.dp)) { Text("Use these lines") }
                    }
                }
                return@Column
            }
            val lines = remember(version, t) { t.lines() }
            val next = remember(version, t) { t.nextLine().toInt() }
            val wordMode = remember(version, t) { t.wordMode() }
            val done = remember(version, t) { t.done() }
            ConnectedGroup(
                listOf("Lines", "Words"),
                if (wordMode) 1 else 0,
                { step { setWordMode(it == 1) } },
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                fill = false,
            )
            if (!thisSong) Text(
                "Play this song, then tap as each line starts.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
            )
            val state = rememberLazyListState()
            LaunchedEffect(next) { if (next > 2) state.animateScrollToItem(next - 2) }
            LazyColumn(Modifier.weight(1f), state = state, contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)) {
                itemsIndexed(lines) { i, line ->
                    val isNext = i == next && !done
                    val timed = line.time != null
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .heightIn(min = 48.dp)
                            .clip(RoundedCornerShape(16.dp))
                            .background(if (isNext) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.background)
                            .clickable(onClickLabel = "Time from this line") { step { select(i.toUInt()) } }
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.Top,
                    ) {
                        Text(
                            line.time?.let { stamp(it) } ?: "--:--.--",
                            style = MaterialTheme.typography.labelLarge.tabular,
                            color = if (isNext) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = if (timed) 0.9f else 0.5f),
                            modifier = Modifier.width(80.dp).padding(top = 3.dp),
                        )
                        Text(
                            line.text.ifBlank { "♪" },
                            style = MaterialTheme.typography.titleMedium,
                            color = if (isNext) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurface.copy(alpha = if (timed) 1f else 0.5f),
                        )
                    }
                }
            }
            // The fixes, then the one big tap.
            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                    FilledTonalButton(onClick = { step { earlier() } }, modifier = Modifier.weight(1f)) { Text("− 0.2 s") }
                    FilledTonalButton(onClick = { step { redoLine() } }, modifier = Modifier.weight(1f)) { Text("Line") }
                    FilledTonalButton(onClick = { step { later() } }, modifier = Modifier.weight(1f)) { Text("+ 0.2 s") }
                    IconButton(onClick = { step { undo() } }) { Icon(Icons.AutoMirrored.Rounded.Undo, contentDescription = "Undo") }
                }
                // A video of a song times its song's lyrics, on the lyrics' clock, only while known.
                val clockKnown = p?.lyricsTimed != false
                Button(
                    enabled = thisSong && !done && clockKnown,
                    onClick = { step { tap(runCatching { core.playback().let { q -> if (q.lyricsTimed) q.position + q.lyricsShift else null } }.getOrNull() ?: return@step) } },
                    modifier = Modifier.fillMaxWidth().height(72.dp),
                ) {
                    Text(
                        when {
                            done -> "All timed"
                            wordMode -> "Tap as the next word starts"
                            else -> "Tap as the next line starts"
                        },
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
            }
        }
    }
}
