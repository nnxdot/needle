package fyi.nnx.needle.m3e.settings

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.Discord
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.extras.ConnectScreen
import fyi.nnx.needle.m3e.extras.PluginsScreen
import fyi.nnx.needle.m3e.extras.SyncScreen
import fyi.nnx.needle.m3e.extras.WhatsNewScreen
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.SettingsSection

/*
 * Settings (drawing pages-real "Settings › Appearance"): opened from the avatar on Home. All 12
 * of today's sections keep their pages, listed in short groups. On a wide screen the list and
 * the chosen section sit side by side, as Android's own Settings does on a tablet.
 */

/** The sections in their groups on the Settings page. Discord only where its library is in the build. */
private val SectionGroups: List<Pair<String, List<SettingsSection>>>
    get() = listOf(
        "Your music" to listOf(SettingsSection.Library, SettingsSection.Servers, SettingsSection.Plugins),
        "Listening" to listOf(SettingsSection.Playback, SettingsSection.Sound),
        "Look" to listOf(SettingsSection.Appearance),
        "Connected" to listOfNotNull(SettingsSection.Scrobbling, SettingsSection.Discord.takeIf { Discord.available }, SettingsSection.Computer, SettingsSection.Sync),
        "Needle" to listOf(SettingsSection.WhatsNew, SettingsSection.About),
    )

/** M3E's words for a section where they are not today's (Plugins is the drawn "Sources and plugins"). */
private fun SettingsSection.m3Title() = if (this == SettingsSection.Plugins) "Sources and plugins" else title
private fun SettingsSection.m3Summary() = if (this == SettingsSection.Plugins) "Your music and plugins" else summary

/** The sections that are pages of their own elsewhere in the app. */
private fun SettingsSection.route(): Route = when (this) {
    SettingsSection.Plugins -> Route.Plugins
    SettingsSection.Computer -> Route.Connect
    SettingsSection.Sync -> Route.Sync
    SettingsSection.WhatsNew -> Route.WhatsNew
    else -> Route.SettingsPage(this)
}

/** Route.Settings. */
@Composable
fun SettingsScreen() {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        if (maxWidth >= 840.dp) TwoPane() else {
            val nav = LocalNav.current
            M3Page("Settings") { padding ->
                LazyColumn(contentPadding = padding) {
                    item { SectionList(null) { nav.open(it.route()) } }
                }
            }
        }
    }
}

/** The list of sections; [chosen] is lit beside its page on a wide screen. */
@Composable
private fun SectionList(chosen: SettingsSection?, onChoose: (SettingsSection) -> Unit) {
    SectionGroups.forEach { (title, sections) ->
        SettingsGroup(title) {
            sections.forEach { section ->
                if (chosen == null) {
                    linkRow(section.icon, section.m3Title(), section.m3Summary()) { onChoose(section) }
                } else row { shapes ->
                    // Beside its page: the open section is lit, and TalkBack says it is chosen.
                    SegmentedListItem(
                        selected = section == chosen,
                        onClick = { onChoose(section) },
                        shapes = shapes,
                        leadingContent = { SettingsIcon(section.icon) },
                        supportingContent = { Text(section.m3Summary()) },
                        colors = ListItemDefaults.segmentedColors(
                            containerColor = MaterialTheme.colorScheme.surfaceContainer,
                            selectedContainerColor = MaterialTheme.colorScheme.secondaryContainer,
                        ),
                    ) { Text(section.m3Title()) }
                }
            }
        }
    }
}

@Composable
private fun TwoPane() {
    var chosen by rememberSaveable { mutableStateOf(SettingsSection.Library) }
    Row(Modifier.fillMaxSize()) {
        M3Page("Settings", Modifier.width(380.dp).fillMaxHeight()) { padding ->
            LazyColumn(contentPadding = padding) { item { SectionList(chosen) { chosen = it } } }
        }
        // The section is not a page of its own here: no Back in its bar.
        AnimatedContent(chosen, Modifier.weight(1f).fillMaxHeight(), transitionSpec = { fadeIn(tween(200)) togetherWith fadeOut(tween(120)) }, label = "section") { section ->
            when (section) {
                SettingsSection.Plugins -> PluginsScreen(onBack = null)
                SettingsSection.Computer -> ConnectScreen(onBack = null)
                SettingsSection.Sync -> SyncScreen(onBack = null)
                SettingsSection.WhatsNew -> WhatsNewScreen(onBack = null)
                else -> SectionPage(section, onBack = null)
            }
        }
    }
}

/** Route.SettingsPage: one section of Settings. */
@Composable
fun SettingsSectionScreen(route: Route.SettingsPage) = SectionPage(route.section, LocalNav.current.backOrNull())

@Composable
private fun SectionPage(section: SettingsSection, onBack: (() -> Unit)?) {
    M3Page(section.m3Title(), onBack = onBack) { padding ->
        when (section) {
            SettingsSection.Library -> LibrarySettings(padding)
            SettingsSection.Servers -> fyi.nnx.needle.m3e.extras.MusicServersPage(padding)
            SettingsSection.Playback -> PlaybackPage(padding)
            SettingsSection.Sound -> SoundPage(padding)
            SettingsSection.Appearance -> AppearancePage(padding)
            SettingsSection.Scrobbling -> OnlineServicesPage(padding)
            SettingsSection.Discord -> DiscordPage(padding)
            SettingsSection.About -> AboutPage(padding)
            // Pages of their own (route()); not reached here.
            else -> SettingsList(padding) {}
        }
    }
}
