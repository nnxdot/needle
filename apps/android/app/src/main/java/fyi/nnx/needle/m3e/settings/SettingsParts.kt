package fyi.nnx.needle.m3e.settings

import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.clickable
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.ui.platform.LocalDensity
import fyi.nnx.needle.m3e.kit.M3FilterChip
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.SubdirectoryArrowRight
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.animation.core.animateFloatAsState
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.M3Slider
import fyi.nnx.needle.m3e.kit.SettingsGroupScope
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.showMessage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * The settings pages' own building blocks, on top of the kit's SettingsGroup (rule 6: short
 * groups of segmented rows, each with the same round icon). Every row here draws in the group's
 * segment shape, so a group stays one column of joined rows.
 */

/** The colours of a settings row (the kit's group colour). */
@Composable
internal fun rowColors() = ListItemDefaults.segmentedColors(containerColor = MaterialTheme.colorScheme.surfaceContainer)

/**
 * A setting with a few values side by side (SETTINGS-STYLE "a few values"): its icon, name and
 * line, then a connected button group that always fits its width.
 */
internal fun SettingsGroupScope.choiceRow(
    icon: ImageVector,
    title: String,
    subtitle: String?,
    options: List<String>,
    selected: Int,
    enabled: Boolean = true,
    onSelect: (Int) -> Unit,
) {
    row { shapes ->
        SegmentedListItem(
            shapes = shapes,
            enabled = enabled,
            leadingContent = { SettingsIcon(icon) },
            supportingContent = {
                Column {
                    if (subtitle != null) Text(subtitle)
                    Spacer(Modifier.height(10.dp))
                    BoxWithConstraints(Modifier.fillMaxWidth()) {
                        val longest = options.maxOfOrNull { it.length } ?: 0
                        val room = maxWidth.value / options.size.coerceAtLeast(1) / LocalDensity.current.fontScale
                        if (room < longest * 6 + 14) {
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                options.forEachIndexed { i, label ->
                                    M3FilterChip(label, selected == i, { if (enabled && i != selected) onSelect(i) })
                                }
                            }
                        } else ConnectedGroup(options, selected, { if (enabled) onSelect(it) })
                    }
                }
            },
            colors = rowColors(),
        ) { Text(title) }
    }
}

/** A setting on a scale: its name with the value at the right, its line, and the slider under it. */
internal fun SettingsGroupScope.sliderRow(
    icon: ImageVector,
    title: String,
    shown: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    steps: Int = 0,
    subtitle: String? = null,
    enabled: Boolean = true,
    onChange: (Float) -> Unit,
    onDone: () -> Unit,
) {
    row { shapes ->
        SegmentedListItem(
            shapes = shapes,
            enabled = enabled,
            leadingContent = { SettingsIcon(icon) },
            trailingContent = { Text(shown, style = MaterialTheme.typography.labelLarge.tabular, color = MaterialTheme.colorScheme.primary) },
            supportingContent = {
                Column {
                    if (subtitle != null) Text(subtitle)
                    M3Slider(value, onChange, Modifier.fillMaxWidth(), valueRange = range, steps = steps, enabled = enabled, onValueChangeFinished = onDone)
                }
            },
            colors = rowColors(),
        ) { Text(title) }
    }
}

/**
 * A row that opens under itself (SETTINGS-STYLE "Rows that open"): closed, the current choice at
 * the right and an arrow; open, [content] under its words. Kept open across a page's rotation.
 */
internal fun SettingsGroupScope.expandRow(
    icon: ImageVector,
    title: String,
    subtitle: String?,
    value: String? = null,
    enabled: Boolean = true,
    startOpen: Boolean = false,
    content: @Composable ColumnScope.(close: () -> Unit) -> Unit,
) {
    row { shapes ->
        var open by rememberSaveable(title) { mutableStateOf(startOpen) }
        val turn by animateFloatAsState(if (open) 180f else 0f, label = "open")
        // Keep the header out of the growing supporting slot so its baseline never moves.
        Column(Modifier.fillMaxWidth().clip(shapes.shape).background(MaterialTheme.colorScheme.surfaceContainer)) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 64.dp)
                    .semantics { stateDescription = if (open) "Open" else "Closed" }
                    .clickable(enabled = enabled) { open = !open }
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                SettingsIcon(icon)
                Column(Modifier.weight(1f)) {
                    Text(title, style = MaterialTheme.typography.bodyLarge)
                    if (subtitle != null) Text(subtitle, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (value != null) Text(value, Modifier.widthIn(max = 104.dp), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Icon(Icons.Rounded.ExpandMore, null, Modifier.rotate(turn))
            }
            AnimatedVisibility(visible = open) {
                Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp)) { content { open = false } }
            }
        }
    }
}

/**
 * A setting that belongs to the row above (SETTINGS-STYLE "dependent row"): shown only while that
 * one is on, with a small turn-down arrow in place of its own icon.
 */
internal fun SettingsGroupScope.dependentSwitchRow(title: String, subtitle: String?, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) =
    switchRow(Icons.Rounded.SubdirectoryArrowRight, title, subtitle, checked, enabled, onChange)

/** Free words or controls in the group's shape (a note, buttons, a progress line). */
internal fun SettingsGroupScope.blockRow(content: @Composable ColumnScope.() -> Unit) {
    row { shapes ->
        Column(
            Modifier.fillMaxWidth().clip(shapes.shape).background(MaterialTheme.colorScheme.surfaceContainer).padding(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
            content = content,
        )
    }
}

/** A plain line under a group: a footer that says something the rows do not. */
@Composable
internal fun GroupNote(text: String, modifier: Modifier = Modifier, error: Boolean = false) {
    Text(
        text,
        style = MaterialTheme.typography.bodySmall,
        color = if (error) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier.padding(start = 28.dp, end = 28.dp, top = 6.dp),
    )
}

/** A notice that asks for something (music access): a tonal card with its words and one button. */
@Composable
internal fun NoticeCard(title: String, text: String, error: Boolean = false, action: @Composable () -> Unit) {
    val container = if (error) MaterialTheme.colorScheme.errorContainer else MaterialTheme.colorScheme.secondaryContainer
    val content = if (error) MaterialTheme.colorScheme.onErrorContainer else MaterialTheme.colorScheme.onSecondaryContainer
    Column(
        Modifier.padding(horizontal = 16.dp, vertical = 6.dp).fillMaxWidth().clip(M3Corners.Card).background(container).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, color = content)
        Text(text, style = MaterialTheme.typography.bodyMedium, color = content)
        action()
    }
}

/** A settings page's list: the page's padding, room between the groups. */
@Composable
internal fun SettingsList(padding: PaddingValues, content: LazyListScope.() -> Unit) {
    LazyColumn(contentPadding = padding, content = content)
}

/**
 * A question before something that cannot be undone (Material's dialog in the M3E theme): the
 * confirm in the error colour when it takes something away.
 */
@Composable
internal fun Confirm(title: String, text: String, confirm: String, danger: Boolean = false, dismiss: String = "Cancel", onDismiss: () -> Unit, onConfirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(text) },
        confirmButton = {
            TextButton(onClick = { onDismiss(); onConfirm() }) {
                Text(confirm, color = if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary)
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(dismiss) } },
    )
}

/**
 * Runs a call to the core off the main thread, one at a time in order (settings saved the wrong
 * way round would undo the newer), then [then] on the main thread; a failure says so.
 */
internal fun saveInBackground(then: () -> Unit = {}, work: () -> Unit) {
    NeedleApp.instance.scope.launch(NeedleApp.instance.saves) {
        runCatching { work() }
            .onSuccess { withContext(Dispatchers.Main) { then() } }
            .onFailure { showMessage(it.message ?: "That did not work") }
    }
}

/** A small trailing button size for rows. */
internal val RowIcon = Modifier.size(22.dp)
