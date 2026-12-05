package fyi.nnx.needle.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SelectableChipColors
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** "0.85×", "1×", "1.5×". */
internal fun speedName(speed: Float): String = "%.2f×".format(speed).replace(".00×", "×").replace("0×", "×")

/**
 * The Speed and pitch sheet's speed buttons, and at their end a small "Edit". Editing, a tap
 * picks a button (1× stays), − and + move it a step of 0.05 past the others, Remove takes it
 * away (2 to 6 buttons), "+" adds one; "Done" ends it. The core keeps the buttons to its rules
 * (`set_speed_presets`), the same on every system.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SpeedPresetRow(
    presets: List<Float>,
    speed: Float,
    enabled: Boolean,
    colors: SelectableChipColors,
    onPick: (Float) -> Unit,
    onChange: (List<Float>) -> Unit,
) {
    var editing by remember { mutableStateOf(false) }
    var picked by remember { mutableStateOf<Float?>(null) }
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Column {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.Center) {
            presets.forEach { p ->
                val one = kotlin.math.abs(p - 1f) < 1e-4f
                FilterChip(
                    selected = if (editing) picked?.let { kotlin.math.abs(it - p) < 1e-4f } == true else kotlin.math.abs(speed - p) < 0.01f,
                    onClick = { if (editing) { if (!one) picked = p } else onPick(p) },
                    label = { Text(speedName(p)) },
                    // Editing, 1× cannot change: it stays, a little fainter.
                    enabled = enabled && !(editing && one),
                    shape = RoundedCornerShape(50),
                    colors = colors,
                    border = null,
                )
            }
            if (editing && presets.size < 6) {
                FilterChip(
                    selected = false,
                    onClick = {
                        runCatching { core.speedPresetAdded(presets) }.getOrNull()?.let { added ->
                            onChange((presets + added).sorted())
                            picked = added
                        }
                    },
                    label = { Icon(Icons.Rounded.Add, contentDescription = "Add a speed") },
                    enabled = enabled,
                    shape = RoundedCornerShape(50),
                    colors = colors,
                    border = null,
                )
            }
            TextButton(
                onClick = { editing = !editing; picked = null },
                enabled = enabled,
                modifier = Modifier.align(Alignment.CenterVertically),
            ) { Text(if (editing) "Done" else "Edit", color = if (editing) MaterialTheme.colorScheme.primary else muted) }
        }
        val value = picked
        AnimatedVisibility(
            visible = editing && value != null,
            enter = fadeIn() + expandVertically(),
            exit = fadeOut() + shrinkVertically(),
        ) {
            val shown = value ?: 1f
            fun nudge(up: Boolean) {
                val next = runCatching { core.speedPresetStep(presets, shown, up) }.getOrDefault(shown)
                if (next == shown) return
                onChange(presets.map { if (kotlin.math.abs(it - shown) < 1e-4f) next else it }.sorted())
                picked = next
            }
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 4.dp)) {
                IconButton(onClick = { nudge(false) }) { Icon(Icons.Rounded.Remove, contentDescription = "Slower") }
                Text(
                    speedName(shown),
                    style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.primary,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.widthIn(min = 56.dp),
                )
                IconButton(onClick = { nudge(true) }) { Icon(Icons.Rounded.Add, contentDescription = "Faster") }
                if (presets.size > 2) {
                    TextButton(onClick = {
                        onChange(presets.filter { kotlin.math.abs(it - shown) > 1e-4f })
                        picked = null
                    }) { Text("Remove", color = muted) }
                }
            }
        }
    }
}
