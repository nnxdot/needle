package fyi.nnx.needle.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf

/** The Android interface, independent of theme and accent. TV uses the classic layouts. */
enum class UiStyle(val id: String) {
    Glass("glass"),
    Material("material");

    companion object {
        fun of(id: String?, tv: Boolean = false): UiStyle =
            entries.firstOrNull { it.id == id } ?: if (tv) Glass else Material
    }
}

/** The style chosen in Settings, set by `NeedleTheme` for everything under it (sheets and dialogs too). */
val LocalStyle = staticCompositionLocalOf { UiStyle.Glass }

/** The Material style is chosen. */
@Composable
@ReadOnlyComposable
fun materialStyle(): Boolean = LocalStyle.current == UiStyle.Material
