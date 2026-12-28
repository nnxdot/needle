package fyi.nnx.needle

import fyi.nnx.needle.core.OtherVersion
import fyi.nnx.needle.core.PictureLink
import fyi.nnx.needle.core.Playback
import fyi.nnx.needle.core.RepeatMode
import fyi.nnx.needle.core.Song
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaybackPollingTest {
    private val song = Song("a", "A", "Artist", "Album", 180.0, 1, "FLAC", null, 0)
    private val playing = Playback(song, true, 0.0, 1f, RepeatMode.OFF, false, 0u, 1uL, false, null)

    @Test fun onlyFreshLocalNotificationSamplesCanSupplyBackgroundPlayback() {
        val sample = LocalSample(playing, 1000)
        assertSame(playing, sample.fresh(1500, true, false))
        assertNull(sample.fresh(1501, true, false))
        assertNull(sample.fresh(1100, false, false))
        assertNull(sample.fresh(1100, true, true))
        assertFalse(LocalSample(playing.copy(position = 2.0), 1200).changedSince(sample))
        assertTrue(LocalSample(playing.copy(playing = false), 1200).changedSince(sample))
        assertTrue(LocalSample(playing.copy(queueVersion = 2uL), 1200).changedSince(sample))
    }

    @Test fun onlyIdleBackgroundNotificationsSlowDown() {
        val paused = playing.copy(playing = false)
        assertEquals(2000L, NotificationTick.interval(paused, true, false))
        assertEquals(500L, NotificationTick.interval(paused, false, false))
        assertEquals(500L, NotificationTick.interval(paused, true, true))
        for (state in listOf(playing, paused.copy(loading = true), paused.copy(networkOutput = true),
            paused.copy(switchState = "getting_ready"), null)) {
            assertEquals(500L, NotificationTick.interval(state, true, false))
        }
    }

    @Test fun eightHoursOfLocalTicksReadOnceEachAndKeepUpdatingPosition() {
        val ticks = 8 * 60 * 60 * 2
        var reads = 0
        val tick = NotificationTick { playing.copy(position = (reads++ % 360) * 0.5) }
        val buttons = NotificationButtons()
        val stored = listOf("previous", "play", "next", "repeat")
        var updates = 0
        repeat(ticks) { i ->
            lateinit var state: Playback
            val local = tick.refresh { state = tick.localPlayback() }
            assertSame(state, local)
            assertEquals((i % 360) * 0.5, state.position, 0.0)
            if (buttons.changed(stored, state.repeat, false, false) != null) updates++
        }
        assertEquals(ticks, reads)
        assertEquals(1, updates)
    }

    @Test fun aSkippedOrRemoteStateReadStillGetsLocalButtons() {
        var current = playing
        val tick = NotificationTick { current }
        assertSame(current, tick.refresh { tick.localPlayback() })
        // An independent command or cover refresh between ticks must not seed the next one.
        current = playing.copy(playing = false)
        assertSame(current, tick.localPlayback())
        current = current.copy(repeat = RepeatMode.ONE)
        assertSame(current, tick.refresh { /* Media3 has a pending command */ })
        current = current.copy(shuffle = true)
        assertSame(current, tick.refresh { /* The player used the computer's state */ })
    }

    @Test fun aFailedRefreshCannotLeaveAnOldReadForLater() {
        var current: Playback? = playing
        val tick = NotificationTick { checkNotNull(current) }
        assertThrows(IllegalStateException::class.java) {
            tick.refresh {
                tick.localPlayback()
                error("interrupted")
            }
        }
        current = null
        assertNull(tick.refresh {})
        current = playing.copy(playing = false)
        assertSame(current, tick.refresh {})
    }

    @Test fun aDisconnectAndBluetoothSwitchCanChangeStateWithoutChangingTheQueue() {
        val paused = playing.copy(playing = false)
        val gap = paused.copy(current = null)
        val bluetooth = playing.copy(outputLatency = 0.21, position = 42.0)
        var current = playing
        val tick = NotificationTick { current }
        for (sample in listOf(playing, paused, gap, bluetooth, bluetooth.copy(outputLatency = 0.16), paused)) {
            current = sample
            assertSame(sample, tick.refresh { assertSame(sample, tick.localPlayback()) })
        }
        assertTrue(paused.widgetsChangedSince(playing))
        assertTrue(gap.widgetsChangedSince(paused))
        assertTrue(bluetooth.widgetsChangedSince(gap))
        assertFalse(bluetooth.widgetsChangedSince(playing))
        assertFalse(bluetooth.followVideoAfter(playing))
        assertTrue(gap.followVideoAfter(paused))
        assertTrue(playing.followVideoAfter(gap))
    }

    @Test fun onlyChangesToEffectiveButtonsArePublished() {
        val buttons = NotificationButtons()
        val stored = mutableListOf("repeat", "favorite", "repeat", "unknown")
        val chosen = listOf("play", "repeat", "favorite")
        assertEquals(chosen, buttons.changed(stored, RepeatMode.OFF, false, false))
        assertNull(buttons.changed(chosen, RepeatMode.OFF, false, false))
        assertEquals(chosen, buttons.changed(chosen, RepeatMode.ONE, false, false))
        assertEquals(chosen, buttons.changed(chosen, RepeatMode.ONE, true, false))
        assertEquals(chosen, buttons.changed(stored, RepeatMode.ONE, true, true))
        stored.add(0, "shuffle")
        assertEquals(listOf("play", "shuffle", "repeat", "favorite"), buttons.changed(stored, RepeatMode.ONE, true, true))
        assertNull(buttons.changed(stored, RepeatMode.ONE, true, true))
    }

    @Test fun localVideoAndShownWidgetsStillFollowTheirOwnChanges() {
        assertTrue(playing.widgetsChangedSince(null))
        assertTrue(playing.followVideoAfter(null))
        val remote = playing.copy(current = song.copy(id = "pc:a"))
        assertTrue(remote.widgetsChangedSince(playing))
        assertFalse(playing.followVideoAfter(playing))
        assertTrue(playing.copy(playing = false).followVideoAfter(playing))
        assertTrue(playing.copy(current = song.copy(isVideo = true)).followVideoAfter(playing))
        assertTrue(playing.copy(switchState = "getting_ready").followVideoAfter(playing))
        val link = PictureLink("test", emptyList(), null, "", "", 0u, 0u, 0.0, 0uL, 0uL)
        for (active in listOf(
            playing.copy(picture = link),
            playing.copy(switchPicture = link),
            playing.copy(otherVersion = OtherVersion(true, "Video", picture = link)),
        )) {
            assertTrue(active.followVideoAfter(playing))
            assertTrue(active.followVideoAfter(active))
            assertTrue(playing.followVideoAfter(active))
            assertFalse(active.widgetsChangedSince(playing))
        }
    }
}
