package fyi.nnx.needle

import androidx.test.ext.junit.runners.AndroidJUnit4
import fyi.nnx.needle.applemusic.AppleMusicToken
import fyi.nnx.needle.ui.AppleMusicId
import fyi.nnx.needle.ui.Sources
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Streaming with the real core on a device (an emulator), with no sign-in and no plugin: Apple
 * Music is started but asks nothing, its refusals are the core's own lines, and nothing plays.
 */
@RunWith(AndroidJUnit4::class)
class StreamingCoreTest {
    private val core get() = NeedleApp.instance.core

    @Test
    fun withNoSignInAppleIsAskedNothingAndTheAppIsAsBefore() {
        val status = core.appleMusicStatus()
        assertTrue("the app started Apple Music", status.started)
        assertFalse(status.signedIn)
        assertFalse(AppleMusicToken.gate.open)
        // No pass while not signed in: Needle's token service is not asked.
        var asked = 0
        AppleMusicToken.ask = { asked++; fyi.nnx.needle.applemusic.TokenAnswer.NoNetwork }
        try {
            assertNull(AppleMusicToken.developerToken(false))
            // The core's search of every source: Apple Music answers with no request (no pass).
            val groups = core.catalogueSearch("open window", 0u)
            val apple = groups.firstOrNull { it.source.id == AppleMusicId }
            if (apple != null) assertTrue(apple.songs.isEmpty() && apple.albums.isEmpty())
            assertEquals(0, asked)
        } finally {
            AppleMusicToken.ask = null
        }
        // Search asks only the sources that may be asked: not Apple Music.
        assertTrue(Sources.searching(core.catalogueSources()).none { it.id == AppleMusicId })
    }

    @Test
    fun appleMusicRefusalsComeFromTheCore() {
        for (change in listOf("delete_playlist", "rename_playlist", "remove_from_playlist", "reorder_playlist")) {
            val line = core.catalogueRefusal(AppleMusicId, change)
            assertNotNull(change, line)
            assertTrue(line, line!!.endsWith("Do this in Apple Music."))
        }
        // A source with no such rule refuses nothing.
        assertNull(core.catalogueRefusal("no-such-source", "delete_playlist"))
    }
}
