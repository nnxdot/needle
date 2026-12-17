package fyi.nnx.needle.m3e.kit

import androidx.compose.ui.unit.sp
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.RestartAlt
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import fyi.nnx.needle.m3e.adaptive.AdaptiveBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.tabular

/**
 * The one sheet every player tool opens (M3E.md rule 8: speed, EQ, sleep, crossfade, A-B loop,
 * ...): the title with its on/off switch, one big value with Reset beside it at the top, then
 * the tool's own control in [control]. Put it inside [ToolSheetHost].
 *
 * `on`/`onToggle` null: no switch (speed has none). `onReset` null: no Reset.
 */
@Composable
fun ToolSheet(
    title: String,
    value: String,
    modifier: Modifier = Modifier,
    on: Boolean? = null,
    onToggle: ((Boolean) -> Unit)? = null,
    onReset: (() -> Unit)? = null,
    control: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier.fillMaxWidth().padding(horizontal = 24.dp).navigationBarsPadding().padding(bottom = 16.dp)) {
        Row(Modifier.fillMaxWidth().height(48.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
            if (on != null && onToggle != null) CheckSwitch(on, onToggle)
        }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                value,
                style = MaterialTheme.typography.displayMedium.tabular,
                autoSize = TextAutoSize.StepBased(minFontSize = 20.sp, maxFontSize = 45.sp),
                color = MaterialTheme.colorScheme.primary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (onReset != null) {
                FilledTonalButton(onClick = onReset) {
                    Icon(Icons.Rounded.RestartAlt, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Reset")
                }
            }
        }
        Spacer(Modifier.height(16.dp))
        Column(verticalArrangement = Arrangement.spacedBy(12.dp), content = control)
    }
}

/** A tool sheet's place: Material's bottom sheet in the surrounding colours (the song's, in the player). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ToolSheetHost(onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    AdaptiveBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberBottomSheetState(SheetValue.Hidden, enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded)),
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
        content = content,
    )
}

/** Material's switch with a check on its handle when on (rule 6). */
@Composable
fun CheckSwitch(checked: Boolean, onCheckedChange: ((Boolean) -> Unit)?, modifier: Modifier = Modifier, enabled: Boolean = true) {
    val haptic = rememberHaptic()
    Switch(
        checked = checked,
        onCheckedChange = onCheckedChange?.let { change -> { on: Boolean -> Haptics.toggle(haptic, on); change(on) } },
        modifier = modifier,
        enabled = enabled,
        thumbContent = if (checked) ({ Icon(Icons.Rounded.Check, null, Modifier.size(SwitchDefaults.IconSize)) }) else null,
    )
}
