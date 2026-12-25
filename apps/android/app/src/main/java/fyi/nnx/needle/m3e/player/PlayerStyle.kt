package fyi.nnx.needle.m3e.player

import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.shape.CircleShape
import fyi.nnx.needle.m3e.CookieShape
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.ui.chosenButtons
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.ui.SeekStyle

/** Cosmetic overrides belong to this interface. Transport, tools and queue are shared. */
internal enum class CoverStyle(val label: String) {
    Cookie("Cookie"), Square("Square"), Round("Round"), Fill("Immersive")
}

internal fun CoverStyle.mask(small: Boolean, cookie: Shape = CookieShape.Default): Shape = when (this) {
    CoverStyle.Cookie -> cookie
    CoverStyle.Round -> CircleShape
    CoverStyle.Square, CoverStyle.Fill -> if (small) M3Corners.Thumb else M3Corners.BigCover
}

// Keep Play available in tight layouts. Select neighbours by priority, then render in saved order.
internal fun compactButtons(stored: List<String>, capacity: Int): List<String> {
    val chosen = chosenButtons(stored)
    val keep = listOf("play", "next", "previous", "shuffle", "repeat")
        .filter { it in chosen }.take(capacity.coerceAtLeast(1))
    return chosen.filter { it in keep }
}

internal val CompactButtonGap = 6.dp

internal fun compactTransportWidth(count: Int) = 48.dp * count + CompactButtonGap * (count - 1).coerceAtLeast(0)

internal enum class PlayStyle(val label: String) {
    Morph("Expressive"), Circle("Circle"), Tonal("Tonal"), Wide("Wide"), Ring("Ring"), Square("Square"), Trio("Grouped")
}

internal object PlayerStyle {
    private val preferences = NeedleApp.instance.getSharedPreferences("material_player", Context.MODE_PRIVATE)

    var backdrop by mutableStateOf(preferences.getBoolean("backdrop", false))
        private set

    fun enableBackdrop(value: Boolean) {
        backdrop = value
        preferences.edit().putBoolean("backdrop", value).apply()
    }

    var seek by mutableStateOf(SeekStyle.entries.firstOrNull { it.id == preferences.getString("seek", null) } ?: SeekStyle.Wave)
        private set
    var cover by mutableStateOf(CoverStyle.entries.firstOrNull { it.name == preferences.getString("cover", null) } ?: CoverStyle.Cookie)
        private set
    var play by mutableStateOf(PlayStyle.entries.firstOrNull { it.name == preferences.getString("play", null) } ?: PlayStyle.Morph)
        private set

    fun choose(value: SeekStyle) {
        seek = value
        preferences.edit().putString("seek", value.id).apply()
    }

    fun choose(value: CoverStyle) {
        cover = value
        preferences.edit().putString("cover", value.name).apply()
    }

    fun choose(value: PlayStyle) {
        play = value
        preferences.edit().putString("play", value.name).apply()
    }
}
