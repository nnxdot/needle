package fyi.nnx.needle.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf

/*
 * Settings › Appearance › Look › Style: how what floats is drawn, apart from the theme (Night,
 * Midnight, Day) and the accent, so every colour choice works with both.
 * - Glass (the default): the Needle look, DESIGN.md › Glass.
 * - Material: plain Material 3, as before 2.0: a navigation bar at the foot with the mini player
 *   just above it, solid sheets and dialogs, tonal surfaces for pills and round buttons, and no
 *   blur anywhere (also the light choice for slow phones). The pages and what they do are the same.
 * The Material parts are in this folder; the glass parts call them at their entry points.
 */

/** The style of what floats over the pages (kept in the app's settings as "glass" or "material"). */
enum class UiStyle(val id: String) {
    Glass("glass"),
    Material("material");

    companion object {
        /** An unknown or empty value (a settings file from before 2.1) is Glass. */
        fun of(id: String?): UiStyle = entries.firstOrNull { it.id == id } ?: Glass
    }
}

/** The style chosen in Settings, set by `NeedleTheme` for everything under it (sheets and dialogs too). */
val LocalStyle = staticCompositionLocalOf { UiStyle.Glass }

/** The Material style is chosen. */
@Composable
@ReadOnlyComposable
fun materialStyle(): Boolean = LocalStyle.current == UiStyle.Material
