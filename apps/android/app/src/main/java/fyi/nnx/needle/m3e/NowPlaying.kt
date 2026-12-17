package fyi.nnx.needle.m3e

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Playback
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.ui.shownCover
import fyi.nnx.needle.ui.showMessage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * What plays, for M3E screens. The whole playback changes about five times a second while a
 * song plays; read [rememberPlayback] only where the place in the song is drawn (and read it in
 * a lambda or at draw time), and the other helpers everywhere else.
 */
object NowPlaying {
    /** The playback, as a State: read `.value` inside a draw lambda so only that part redraws. */
    @Composable
    fun rememberPlayback(): State<Playback?> = NeedleApp.instance.playback.collectAsState()

    /** The playing song (null when nothing plays); changes only when the song does. */
    @Composable
    fun rememberSong(): Song? {
        val playback = rememberPlayback()
        val song by remember { derivedStateOf { playback.value?.current } }
        return song
    }

    /** Playing (not paused). */
    @Composable
    fun rememberPlaying(): Boolean {
        val playing by NeedleApp.instance.isPlaying.collectAsState()
        return playing
    }

    /**
     * A song is there. A new list has no song for a moment until its first plays: this stays
     * true meanwhile, so the bar does not shrink and grow back.
     */
    @Composable
    fun rememberHasSong(): Boolean {
        val now = rememberSong() != null
        var has by remember { mutableStateOf(now) }
        LaunchedEffect(now) {
            if (!now) kotlinx.coroutines.delay(1500)
            has = now
        }
        return has
    }

    /** The playing song's cover (a path or a link), for [CoverTheme] and [fyi.nnx.needle.m3e.kit.CookieCover]. */
    @Composable
    fun rememberCover(): String? = rememberSong()?.shownCover

    /** Where the song is, from 0 to 1. */
    fun fraction(playback: Playback?): Float {
        val p = playback ?: return 0f
        val length = p.current?.duration ?: return 0f
        return if (length > 0) (p.position / length).toFloat().coerceIn(0f, 1f) else 0f
    }
}

/**
 * The song's heart: `null` while it is read (or for a song that cannot be liked, one on the
 * computer), and the toggle. The new state shows at once; the core's answer follows.
 */
@Composable
fun rememberFavorite(song: Song?): Pair<Boolean?, () -> Unit> {
    var favorite by remember(song?.id) { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(song?.id) {
        if (song == null || song.onComputer()) return@LaunchedEffect
        favorite = withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.isFavorite(song.id) }.getOrNull() }
    }
    val toggle: () -> Unit = toggle@{
        val s = song ?: return@toggle
        val was = favorite ?: return@toggle
        favorite = !was
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching { NeedleApp.instance.core.toggleFavorite(s.id) }
                .onSuccess { favorite = it }
                .onFailure { favorite = was; showMessage(it.message ?: "Could not change Favorites") }
        }
    }
    return favorite to toggle
}

/** A time as m:ss (or h:mm:ss), for tabular text. */
fun clock(seconds: Double): String {
    val s = seconds.coerceAtLeast(0.0).toLong()
    val h = s / 3600
    val m = (s % 3600) / 60
    val r = s % 60
    return if (h > 0) "%d:%02d:%02d".format(h, m, r) else "%d:%02d".format(m, r)
}
