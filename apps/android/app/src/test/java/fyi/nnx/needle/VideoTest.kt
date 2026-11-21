package fyi.nnx.needle

import fyi.nnx.needle.core.PlaybackClock
import fyi.nnx.needle.ui.videoKind
import fyi.nnx.needle.video.clockAt
import org.junit.Assert.assertEquals
import org.junit.Test

class VideoTest {
    private fun clock(position: Double, atNs: Long, rate: Double = 1.0, playing: Boolean = true, waiting: Boolean = false) =
        PlaybackClock(position, atNs.toULong(), rate, playing, waiting, 0.0, 1uL)

    // ---- The picture follows Needle's clock: its place moves on at its rate, and stands still

    @Test
    fun theClockMovesOnAtItsRate() {
        val c = clock(10.0, 1_000_000_000L)
        assertEquals(10.0, clockAt(c, 1_000_000_000L), 1e-9)
        assertEquals(10.5, clockAt(c, 1_500_000_000L), 1e-9)
        assertEquals(11.25, clockAt(clock(10.0, 1_000_000_000L, rate = 1.25), 2_000_000_000L), 1e-9)
    }

    @Test
    fun theClockStandsWhilePausedOrWaiting() {
        assertEquals(10.0, clockAt(clock(10.0, 0L, playing = false), 5_000_000_000L), 1e-9)
        assertEquals(10.0, clockAt(clock(10.0, 0L, waiting = true), 5_000_000_000L), 1e-9)
        // A host time before the stamp never moves it back.
        assertEquals(10.0, clockAt(clock(10.0, 5_000_000_000L), 1_000_000_000L), 1e-9)
    }

    // ---- A video's kind in the app's words

    @Test
    fun aVideosKindIsSaidPlainly() {
        assertEquals("Official video", videoKind("omv"))
        assertEquals("Official video", videoKind("music_video"))
        assertEquals("Live", videoKind("live"))
        assertEquals("Performance", videoKind("Performance"))
        assertEquals("Video", videoKind("ugc"))
        assertEquals("Video", videoKind(""))
        assertEquals("Lyric video", videoKind("lyric video"))
    }
}
