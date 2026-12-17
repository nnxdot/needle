package fyi.nnx.needle.m3e.kit

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.ListItemShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.dp

/**
 * The rows of one [SettingsGroup], added in order. Each is one of Material's segmented list
 * items: the group's first and last get the big outer corners, the rows between small ones.
 */
class SettingsGroupScope internal constructor() {
    internal val rows = mutableListOf<@Composable (ListItemShapes) -> Unit>()

    /** An on/off row: the whole row toggles; the switch shows a check when on. */
    fun switchRow(icon: ImageVector, title: String, subtitle: String? = null, checked: Boolean, enabled: Boolean = true, onCheckedChange: (Boolean) -> Unit) {
        rows += { shapes ->
            val haptic = rememberHaptic()
            SegmentedListItem(
                onClick = { Haptics.toggle(haptic, !checked); onCheckedChange(!checked) },
                shapes = shapes,
                modifier = Modifier.semantics {
                    role = Role.Switch
                    toggleableState = ToggleableState(checked)
                },
                enabled = enabled,
                leadingContent = { SettingsIcon(icon) },
                trailingContent = { CheckSwitch(checked, null, enabled = enabled) },
                supportingContent = subtitle?.let { { Text(it) } },
                colors = groupColors(),
            ) { Text(title, style = MaterialTheme.typography.titleMedium) }
        }
    }

    /** A row that opens something (a page, a sheet): a chevron at its end, or [trailing]. */
    fun linkRow(icon: ImageVector, title: String, subtitle: String? = null, enabled: Boolean = true, trailing: (@Composable () -> Unit)? = null, onClick: () -> Unit) {
        rows += { shapes ->
            SegmentedListItem(
                onClick = onClick,
                shapes = shapes,
                enabled = enabled,
                leadingContent = { SettingsIcon(icon) },
                trailingContent = trailing ?: { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null) },
                supportingContent = subtitle?.let { { Text(it) } },
                colors = groupColors(),
            ) { Text(title, style = MaterialTheme.typography.titleMedium) }
        }
    }

    /** A row that only tells something (the version), or holds its own control in [trailing]. */
    fun infoRow(icon: ImageVector, title: String, subtitle: String? = null, trailing: (@Composable () -> Unit)? = null) {
        rows += { shapes ->
            SegmentedListItem(
                shapes = shapes,
                leadingContent = { SettingsIcon(icon) },
                trailingContent = trailing,
                supportingContent = subtitle?.let { { Text(it) } },
                colors = groupColors(),
            ) { Text(title, style = MaterialTheme.typography.titleMedium) }
        }
    }

    /**
     * Anything else in the group's shape (a connected group of choices, a slider): draw it with
     * the given shapes, e.g. `Box(Modifier.clip(shapes.shape).background(...))`.
     */
    fun row(content: @Composable (shapes: ListItemShapes) -> Unit) {
        rows += content
    }
}

/**
 * A short group of settings (rule 6, the drawing "Settings › Appearance"): a small title in the
 * accent, then segmented rows, each with the same round icon. Keep groups short (2 to 5 rows).
 *
 * ```
 * SettingsGroup("Colour") {
 *     switchRow(Icons.Rounded.Palette, "Colours from covers", "Albums, playlists, artists", on) { ... }
 *     linkRow(Icons.Rounded.Tune, "Theme") { nav.open(...) }
 * }
 * ```
 */
@Composable
fun SettingsGroup(title: String?, modifier: Modifier = Modifier, content: SettingsGroupScope.() -> Unit) {
    val scope = SettingsGroupScope().apply(content)
    Column(modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
        if (title != null) Text(
            title,
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.primary,
            modifier = Modifier.padding(start = 12.dp, top = 20.dp, bottom = 8.dp),
        )
        val count = scope.rows.size
        scope.rows.forEachIndexed { i, row -> row(ListItemDefaults.segmentedShapes(i, count)) }
    }
}

/** The round icon every settings row has (rule 6). */
@Composable
fun SettingsIcon(icon: ImageVector, modifier: Modifier = Modifier) {
    Box(
        modifier.size(40.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSecondaryContainer)
    }
}

@Composable
private fun groupColors() = ListItemDefaults.segmentedColors(containerColor = MaterialTheme.colorScheme.surfaceContainer)
