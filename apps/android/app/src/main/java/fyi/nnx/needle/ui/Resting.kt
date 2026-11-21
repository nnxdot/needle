package fyi.nnx.needle.ui

import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Playback
import fyi.nnx.needle.core.SongAbilities

/*
 * Tools that rest for one song (DESIGN part 8). The core says what the playing song can do
 * (`Playback.current.abilities`); a tool it cannot use is greyed while that song plays, with
 * one quiet line, and works again by itself with the next song that can use it. One way for
 * every tool. No setting is ever written here, and nothing is said at a song change.
 */

/** A tool that may rest. */
enum class Tool { Eq, Crossfade, Speed, Stems, RealVisualizer, AbLoop, Speakers, TimingEditor, Volume }

/** The one line every resting tool shows: `from` is where the song is from ("Apple Music"). */
fun restLine(from: String) = "Not for $from songs. It comes back with the next song that can use it."

/** Whether `tool` rests with these abilities (none: nothing plays, nothing rests). */
fun rests(abilities: SongAbilities?, tool: Tool): Boolean {
    val a = abilities ?: return false
    return !when (tool) {
        Tool.Eq -> a.eqAndEffects
        Tool.Crossfade -> a.crossfade
        Tool.Speed -> a.speed && a.pitch
        Tool.Stems -> a.stems
        Tool.RealVisualizer -> a.realVisualizer
        Tool.AbLoop -> a.abLoop
        Tool.Speakers -> a.needleSpeakers
        Tool.TimingEditor -> a.lyricsTimingEditor
        Tool.Volume -> a.needleVolume
    }
}

/** Where the playing song is from, for the line. */
fun playingFrom(playback: Playback?): String =
    playback?.outside?.name ?: playback?.current?.source?.name ?: "these"

/** The quiet line for `tool` while the playing song cannot use it, or null when it works. */
@Composable
fun restNote(tool: Tool): String? {
    val playback by NeedleApp.instance.playback.collectAsState()
    val p = playback ?: return null
    // The computer's player shown on the phone: its own tools, not these.
    if (NeedleApp.instance.remoteShown.collectAsState().value) return null
    return if (rests(p.current?.abilities, tool)) restLine(playingFrom(p)) else null
}

/** The line under a resting tool's row, in the row's text column. */
@Composable
fun RestNote(tool: Tool, start: Dp = 68.dp) {
    val note = restNote(tool) ?: return
    Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = start, end = 16.dp, bottom = 10.dp))
}

/**
 * Whether a library song may be kept on this phone and saved as a file, as the core says
 * (`song_abilities`): a stream-only source's songs may not (no row offers it).
 */
@Composable
fun keepAndSave(id: String): Pair<Boolean, Boolean>? {
    val answer by produceState<Pair<Boolean, Boolean>?>(null, id) {
        value = offMain { core.songAbilities(listOf(id)).firstOrNull() }.getOrNull()?.let { it.keep to it.save }
    }
    return answer
}

/**
 * Which file rows a server or source song's menu offers, from what the core says alone
 * (`keep`, `save` from `song_abilities`; `kept`: it is kept now and may be let go). The app
 * adds no rule of its own about any source.
 */
fun fileRows(keep: Boolean, save: Boolean, kept: Boolean): List<String> = buildList {
    if (keep || kept) add(if (kept) "Stop keeping on this phone" else "Keep on this phone")
    if (save) add("Save to my music")
}
