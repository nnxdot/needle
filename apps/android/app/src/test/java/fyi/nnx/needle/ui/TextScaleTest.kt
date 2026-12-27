package fyi.nnx.needle.ui

import androidx.compose.ui.unit.Density
import org.junit.Assert.assertEquals
import org.junit.Test

class TextScaleTest {
    @Test
    fun textSizeRespectsAndroidAndLeavesLayoutDensityAlone() {
        val device = Density(density = 3f, fontScale = 1.2f)
        for (scale in listOf(0.85f, 1f, 1.3f)) {
            val result = device.withTextScale(scale)
            assertEquals(3f, result.density, 0f)
            assertEquals(1.2f * scale, result.fontScale, 0.0001f)
        }
    }

    @Test
    fun invalidSizeFallsBackToAndroid() {
        val device = Density(density = 2f, fontScale = 1.3f)
        for (scale in listOf(Float.NaN, 0f, -1f, 20f)) {
            assertEquals(device.fontScale, device.withTextScale(scale).fontScale, 0f)
        }
    }
}
