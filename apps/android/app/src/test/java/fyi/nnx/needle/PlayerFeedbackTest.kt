package fyi.nnx.needle

import androidx.compose.ui.unit.dp
import fyi.nnx.needle.core.SpeedPitch
import fyi.nnx.needle.m3e.player.ToolsOn
import fyi.nnx.needle.m3e.player.compactTransportWidth
import fyi.nnx.needle.ui.Translated
import fyi.nnx.needle.ui.adjusted
import fyi.nnx.needle.ui.buttonLabel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayerFeedbackTest {
    private val normal = SpeedPitch(1f, 0f, keepPitch = true, onlyThisSong = false, available = true)

    @Test fun speedAndPitchIndependentlyActivateTheTool() {
        assertFalse(normal.adjusted)
        assertTrue(normal.copy(speed = 0.95f).adjusted)
        assertTrue(normal.copy(semitones = -1f).adjusted)
        assertTrue(normal.copy(semitones = 1f).adjusted)
        assertFalse(normal.copy(onlyThisSong = true, keepPitch = false).adjusted)
    }

    @Test fun unavailableTempoDoesNotShowASavedAdjustment() {
        val disabled = ToolsOn(tempo = normal.copy(speed = 0.95f, semitones = 2f, available = false))
        assertFalse(disabled.tempo.adjusted)
        assertEquals(1f, disabled.speed)
        assertFalse(ToolsOn().tempo.adjusted)
        assertEquals(0.95f, ToolsOn(tempo = normal.copy(speed = 0.95f)).speed)
    }

    @Test fun compactTransportReservesEveryTouchTargetAndGap() {
        assertEquals(48.dp, compactTransportWidth(1))
        assertEquals(102.dp, compactTransportWidth(2))
        assertEquals(156.dp, compactTransportWidth(3))
    }

    @Test fun onlyCompletedTranslationsSayTranslated() {
        assertEquals("Translate", null.buttonLabel())
        assertEquals("Translating…", Translated.Working.buttonLabel())
        assertEquals("Already in English", Translated.AlreadyIn("en").buttonLabel())
        assertEquals("Translation unavailable", Translated.Failed("offline").buttonLabel())
        assertEquals("Translated · EN", Translated.Lines(listOf("Hello"), "en").buttonLabel())
    }
}
