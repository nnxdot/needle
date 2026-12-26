package fyi.nnx.needle

import fyi.nnx.needle.core.PlaybackClock
import fyi.nnx.needle.ui.videoKind
import fyi.nnx.needle.video.PictureDeferred
import fyi.nnx.needle.video.PictureWaits
import fyi.nnx.needle.video.clockAt
import fyi.nnx.needle.video.pictureRate
import fyi.nnx.needle.video.pictureRetrySeconds
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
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

    @Test
    fun retryAfterIsConvertedOnceAtResponseTime() {
        fun delay(code: Int, value: String?) = pictureRetrySeconds(code, value, 784111777L)
        assertEquals(300L, delay(429, null))
        assertEquals(300L, delay(429, "-1"))
        assertEquals(1L, delay(429, " 0 "))
        assertEquals(7200L, delay(503, " 7200 "))
        assertEquals(86400L, delay(503, "999999999999999999999"))
        assertEquals(10L, delay(503, "Sun, 06 Nov 1994 08:49:47 GMT"))
        assertEquals(null, delay(503, "Sun, 06 Nov 1994 08:49:36 GMT"))
        assertEquals(null, delay(503, "n/a"))
        assertEquals(null, delay(403, "90"))
    }

    @Test
    fun pictureWaitSurvivesNewReadersAndAllowsOnlyOneProbe() {
        val waits = PictureWaits()
        val server = "https://media.invalid"
        waits.defer(server, 2000, 10)
        waits.defer(server, 3000, 1)
        assertTrue(waits.blocked(server, 11999))
        assertFalse(waits.blocked("https://elsewhere.invalid", 3000))
        assertThrows(PictureDeferred::class.java) { waits.enter(server, 11999, warm = false) }
        assertThrows(PictureDeferred::class.java) { waits.enter(server, 12000, warm = true) }
        assertTrue(waits.enter(server, 12000, warm = false))
        assertThrows(PictureDeferred::class.java) { waits.enter(server, 12001, warm = false) }
        waits.defer(server, 12002, 20)
        waits.finishProbe(server, 12003)
        assertTrue(waits.blocked(server, 32001))
        assertTrue(waits.enter(server, 32002, warm = false))
        waits.finishProbe(server, 32003)
        assertFalse(waits.enter(server, 32004, warm = false))
    }

    @Test
    fun aLatePictureNeverRacesToTheClock() {
        assertEquals(1f, pictureRate(1f, -8.0))
        assertEquals(1.75f, pictureRate(1.75f, -0.31))
        assertEquals(1.04f, pictureRate(1f, -0.1))
        assertEquals(4f, pictureRate(4f, -0.1))
        assertEquals(0.25f, pictureRate(0.25f, 0.1))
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
