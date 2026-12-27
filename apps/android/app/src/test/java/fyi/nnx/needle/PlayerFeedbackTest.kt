package fyi.nnx.needle

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.ui.DayColors
import fyi.nnx.needle.ui.MidnightColors
import fyi.nnx.needle.ui.NeedleColors
import fyi.nnx.needle.ui.miniPlayerColors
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

    private fun contrast(a: Color, b: Color): Float {
        val x = a.luminance()
        val y = b.luminance()
        return (maxOf(x, y) + 0.05f) / (minOf(x, y) + 0.05f)
    }

    @Test fun coloredMiniPlayerSharesTheDockInEveryTheme() {
        for (theme in listOf(DayColors, NeedleColors, MidnightColors)) {
            val colors = miniPlayerColors(theme, colored = true, docked = true)
            assertEquals(Color.Transparent, colors.surface)
            assertEquals(if (theme == DayColors) theme.primary else Color.White, colors.play)
            assertTrue(contrast(colors.play, colors.playIcon) >= 4.5f)
            // Either a solid dock or the left side of its glass with the cover's tint.
            for (tint in listOf(Color.Transparent, Color(0xFFFFCC63), Color(0xFF3388BB))) {
                val strength = if (theme == DayColors) 0.3f else 0.42f
                val glass = tint.copy(alpha = tint.alpha * strength).compositeOver(theme.surfaceContainer)
                assertTrue(contrast(colors.ink, glass) >= 4.5f)
                assertTrue(contrast(colors.artist.compositeOver(glass), glass) >= 4.5f)
                assertTrue(contrast(colors.play, glass) >= 3f)
            }
        }
    }

    @Test fun neutralMiniPlayerKeepsTheExistingGlassAndAccent() {
        for (scheme in listOf(DayColors, NeedleColors, MidnightColors)) {
            val colors = miniPlayerColors(scheme, colored = false, docked = true)
            assertEquals(Color.Transparent, colors.surface)
            assertEquals(scheme.onSurface, colors.ink)
            assertEquals(scheme.primary, colors.play)
            assertEquals(scheme.onPrimary, colors.playIcon)
        }
    }
}
