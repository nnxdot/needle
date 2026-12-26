package fyi.nnx.needle.m3e.player

import fyi.nnx.needle.ui.toolHere
import android.view.View
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.AvTimer
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.SyncAlt
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalView
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.SleepTimerState
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.ui.VideoUi
import fyi.nnx.needle.ui.chosenPillTools
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/**
 * The player's looks (rule 8), with their names in today's `LibraryChoices.big_look`. Video takes
 * Visual's place when the song is a video; it is never saved (a video brings it by itself).
 */
enum class Look(val label: String, val saved: String) {
    Cover("Cover", "cover"),
    Record("Record", "record"),
    Lyrics("Lyrics", "lyrics"),
    Visual("Visual", "visualizer"),
    Video("Video", "video"),
    ;

    companion object {
        fun of(saved: String): Look = entries.firstOrNull { it.saved == saved && it != Video } ?: Cover
    }
}

/**
 * The tools the tools bar can hold (rule 8), by the core's names (`player_tools`, the same on
 * every app). Which ones show, and in what order, is the listener's choice in Settings ›
 * Appearance › Player buttons ([rememberChosenTools]). Each opens the shared tool sheet
 * (player/Tools.kt), except Lyrics (a look) and Time the lyrics (a page).
 */
enum class Tool(val id: String, val label: String, val icon: ImageVector) {
    Lyrics("lyrics", "Lyrics", Icons.Rounded.Lyrics),
    UpNext("queue", "Up next", Icons.AutoMirrored.Rounded.QueueMusic),
    Speakers("speakers", "Play on", Icons.Rounded.Speaker),
    Sleep("sleep", "Sleep timer", Icons.Rounded.Bedtime),
    Speed("speed", "Speed and pitch", Icons.Rounded.Speed),
    Eq("sound", "Equalizer", Icons.Rounded.Equalizer),
    Loop("loop", "A-B loop", Icons.Rounded.SyncAlt),
    Video("video", "Song or video", Icons.Rounded.Movie),
    Timing("timing", "Time the lyrics", Icons.Rounded.AvTimer),
}

/** Out of the box, as today's pill: Lyrics, Up next, Play on, Sleep timer. */

/**
 * The tools bar's tools: the ones chosen in the Player buttons editor (`LibraryChoices.playerTools`,
 * checked by today's `chosenPillTools`), those that fit this song (no speed, EQ or timing for a song
 * on your computer; Song or video only when the song has its other version to switch to).
 */
@Composable
fun rememberChosenTools(song: Song): List<Tool> {
    val more by NeedleApp.instance.more.collectAsState()
    val playback = NowPlaying.rememberPlayback()
    val hasOther = playback.value?.otherVersion != null
    val chosen = chosenPillTools(more.playerTools).mapNotNull { id -> Tool.entries.firstOrNull { it.id == id } }
    return chosen.filter { toolHere(it.id, song, hasOther) }
}

/**
 * The player's state for the whole app: open or shut, the look, the tool sheet open, the More
 * sheet, and Add songs. Any M3E screen can open the player with `LocalPlayerUi.current.show()`
 * (or `Ui.showPlayer`).
 */
@Stable
class PlayerUi(initialLook: String = NeedleApp.instance.more.value.bigLook) {
    var look by mutableStateOf(Look.of(initialLook))
    internal var section by mutableStateOf(PlayerSection.forLook(look))
    // The floating bar owns this selection. It never changes the saved look or expands the player.
    internal var floatingTool by mutableStateOf<Tool?>(null)
        private set

    internal fun toggleFloatingTool(next: Tool) {
        if (!open && next.hasSection) floatingTool = if (floatingTool == next) null else next
    }

    internal fun dismissFloatingTool(moveToPane: Boolean = false) {
        val current = floatingTool ?: return
        if (moveToPane) section = PlayerSection.forTool(current)
        floatingTool = null
    }

    var open by mutableStateOf(false)
    var tool by mutableStateOf<Tool?>(null)
    var more by mutableStateOf(false)
    var adding by mutableStateOf(false)
    /** A lyric line held long: its sheet (share as a card). */
    var card by mutableStateOf<String?>(null)
    /** The look last saved, so a saved change from elsewhere (Settings) still comes through. */
    internal var savedLook: String = initialLook

    fun show() {
        floatingTool = null
        open = true
    }

    fun close() {
        tool = null
        more = false
        adding = false
        card = null
        open = false
        floatingTool = null
        section = PlayerSection.forLook(look)
    }

    /**
     * Picks a look. Cover, Record, Lyrics and Visual are kept (`big_look`, as today's Look row);
     * while a video plays, a look other than Video is the listener's choice for that video
     * (`VideoUi.optedOut`), and Video brings its picture back.
     */
    fun pick(next: Look, song: Song?) {
        section = PlayerSection.forLook(next)
        if (song?.isVideo == true) VideoUi.optedOut.value = if (next == Look.Video) null else song.id
        if (next == Look.Video) return
        look = next
        if (next.saved != savedLook) {
            savedLook = next.saved
            NeedleApp.instance.updateMore { it.copy(bigLook = next.saved) }
        }
    }
}

val LocalPlayerUi = staticCompositionLocalOf { PlayerUi() }

/** The four looks of the group: Video in Visual's place when the song is a video. */
fun playerLooks(song: Song): List<Look> =
    listOf(Look.Cover, Look.Record, Look.Lyrics, if (song.isVideo) Look.Video else Look.Visual)

/**
 * The look shown now: the listener's, with Video in Visual's place for a video, and a playing
 * video's picture first unless the listener chose another look for it (as today).
 */
@Composable
fun rememberShownLook(song: Song): Look {
    val ui = LocalPlayerUi.current
    val more by NeedleApp.instance.more.collectAsState()
    // A look saved elsewhere (Settings › Appearance) comes through.
    LaunchedEffect(more.bigLook) {
        if (more.bigLook != ui.savedLook) {
            ui.savedLook = more.bigLook
            ui.look = Look.of(more.bigLook)
            if (ui.section != PlayerSection.Queue) ui.section = PlayerSection.forLook(ui.look)
        }
    }
    val optedOut by VideoUi.optedOut
    return if (song.isVideo && (optedOut != song.id || ui.look == Look.Visual)) Look.Video else ui.look
}

/** What the tools bar lights up (rule 8: a tool is lit while it is on). */
data class ToolsOn(
    val tempo: fyi.nnx.needle.core.SpeedPitch? = null,
    val eq: Boolean = false,
    val sleep: SleepTimerState? = null,
    val loop: List<Double> = emptyList(),
) {
    val speed: Float get() = tempo?.takeIf { it.available }?.speed ?: 1f
}

/** The tools' state, read from the core about once a second while the player shows. */
@Composable
fun rememberToolsOn(): ToolsOn {
    val state by produceState(ToolsOn()) {
        val core = NeedleApp.instance.core
        while (true) {
            value = withContext(Dispatchers.IO) {
                ToolsOn(
                    tempo = runCatching { core.speedAndPitch() }.getOrNull(),
                    eq = runCatching { core.soundSettings().eq }.getOrDefault(false),
                    sleep = runCatching { core.sleepTimer() }.getOrNull(),
                    loop = runCatching { core.loopRange() }.getOrDefault(emptyList()),
                )
            }
            delay(if (value.sleep != null) 500 else 1000)
        }
    }
    return state
}

/** Who keeps the screen on now (the player, its lyrics, a full screen): on while one does. */
private val keepingOn = mutableSetOf<Any>()

/**
 * Keeps the screen on while this shows and [on] holds (Settings › Appearance › Player › Keep the
 * screen on; full screens always). Several can ask at once: one going does not turn it off.
 */
@Composable
fun KeepOn(on: Boolean) {
    val view: View = LocalView.current
    val token = remember { Any() }
    DisposableEffect(on, token) {
        if (on) keepingOn += token else keepingOn -= token
        view.keepScreenOn = keepingOn.isNotEmpty()
        onDispose {
            keepingOn -= token
            view.keepScreenOn = keepingOn.isNotEmpty()
        }
    }
}

/** "1×", "1.25×", "0.8×". */
fun speedName(speed: Float): String = "%.2f".format(java.util.Locale.ROOT, speed).trimEnd('0').trimEnd('.') + "×"
