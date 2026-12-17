package fyi.nnx.needle.m3e.extras

import fyi.nnx.needle.ui.storyOrigin
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Replay
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.pressSquash
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.YearStoryUi
import fyi.nnx.needle.ui.hoursWord
import fyi.nnx.needle.ui.loadStory
import fyi.nnx.needle.ui.number
import fyi.nnx.needle.ui.playYearTop
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.rememberSaveStory
import fyi.nnx.needle.ui.saveYearPlaylist
import fyi.nnx.needle.ui.storyCard

/**
 * The way into the year story (today's rules, YEAR-STORY.md): in December the big card (Home,
 * History) in its own green (the tertiary container): "YOUR 2026", the hours, Play the story.
 * January to November: no card on Home, and on History a small replay card for last year. A
 * tap opens the story; a long press has Play top 50, Make a playlist, Save picture, Other years.
 * Nothing while there is no listening.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun YearCard(from: String, home: Boolean = false, modifier: Modifier = Modifier) {
    val card by rememberLoaded(home) { storyCard(home) }
    val c = card ?: return
    val y = c.year
    val story by rememberLoaded(y) { loadStory(y) }
    val years by rememberLoaded { runCatching { listeningYears() }.getOrDefault(emptyList()) }
    val save = rememberSaveStory()
    val haptic = LocalHapticFeedback.current
    var menu by remember { mutableStateOf(false) }
    var others by remember { mutableStateOf(false) }
    val hours = story?.hours ?: 0
    val scheme = MaterialTheme.colorScheme
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Box(modifier.fillMaxWidth().padding(horizontal = Margin, vertical = 4.dp)) {
        Row(
            Modifier
                .fillMaxWidth()
                .storyOrigin(from)
                .pressSquash(interaction, 0.02f)
                .clip(M3Corners.Card)
                .background(scheme.tertiaryContainer)
                .combinedClickable(
                    interactionSource = interaction,
                    indication = androidx.compose.material3.ripple(),
                    onClickLabel = if (c.big) "Play the story" else "Replay your year",
                    onLongClickLabel = "More for your year",
                    onLongClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress); menu = true },
                ) { YearStoryUi.open(y, from) }
                .semantics(mergeDescendants = true) { contentDescription = "Your $y in music, ${hoursWord(hours)}" }
                .padding(start = 20.dp, end = 12.dp, top = if (c.big) 16.dp else 10.dp, bottom = if (c.big) 16.dp else 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("YOUR $y", style = MaterialTheme.typography.labelMedium, color = scheme.onTertiaryContainer.copy(alpha = 0.8f))
                Text(
                    if (hours > 0) "${hoursWord(hours)} of music" else "Your year in music",
                    style = (if (c.big) MaterialTheme.typography.titleLarge else MaterialTheme.typography.titleMedium).tabular,
                    color = scheme.onTertiaryContainer,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (c.big) {
                Button(
                    onClick = { YearStoryUi.open(y, from) },
                    colors = ButtonDefaults.buttonColors(containerColor = scheme.tertiary, contentColor = scheme.onTertiary),
                    modifier = Modifier.heightIn(min = 48.dp),
                ) { Text("Play the story", maxLines = 1) }
            } else {
                IconButton(onClick = { YearStoryUi.open(y, from) }) { Icon(Icons.Rounded.Replay, "Replay your year", tint = scheme.onTertiaryContainer) }
            }
        }
        DropdownMenu(menu, { menu = false }) {
            DropdownMenuItem(text = { Text("Play top 50") }, leadingIcon = { Icon(Icons.Rounded.PlayArrow, null) }, onClick = { menu = false; story?.let(::playYearTop) })
            DropdownMenuItem(text = { Text("Make a playlist") }, onClick = { menu = false; story?.let(::saveYearPlaylist) })
            DropdownMenuItem(text = { Text("Save picture") }, onClick = { menu = false; save(y) })
            if (years.orEmpty().any { it != y }) DropdownMenuItem(text = { Text("Other years") }, onClick = { menu = false; others = true })
        }
        DropdownMenu(others, { others = false }) {
            years.orEmpty().filter { it != y }.forEach { other ->
                DropdownMenuItem(text = { Text("$other") }, onClick = { others = false; YearStoryUi.open(other, from) })
            }
        }
    }
}
