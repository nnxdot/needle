package fyi.nnx.needle.m3e.extras

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.imePadding
import android.content.Intent
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Snooze
import androidx.compose.material.icons.rounded.VolumeUp
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import fyi.nnx.needle.m3e.adaptive.AdaptiveBottomSheet
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimeInput
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.WakeAlarm
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.kit.CheckSwitch
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.m3e.settings.NoticeCard
import fyi.nnx.needle.m3e.settings.rowColors
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.delay

/*
 * Wake up to music (drawing more "Alarm"): On in the top bar; "Wake me at" in Material's two big
 * time boxes; how long until it rings; the days as buttons that go square when on; What wakes
 * you; Fade in and Snooze; Cancel | Set. The page is a draft: Set saves it (and turns it on).
 */

private fun until(at: Long): String {
    val minutes = ((at - System.currentTimeMillis()) / 60_000L).coerceAtLeast(0)
    val h = minutes / 60
    val m = minutes % 60
    return "In " + listOfNotNull(if (h > 0) count(h.toInt(), "hour") else null, if (m > 0 || h == 0L) count(m.toInt(), "minute") else null).joinToString(" ")
}

private fun WakeAlarm.Setting.whatTitle() = when (what) {
    "playlist" -> playlistName.ifBlank { "A playlist" }
    "shuffle" -> "Everything, shuffled"
    else -> "A smart mix"
}

private fun WakeAlarm.Setting.whatLine() = when (what) {
    "playlist" -> "Playlist · shuffled"
    "shuffle" -> "Your whole library"
    else -> "From the song you played last"
}

/** Route.Alarm. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun AlarmScreen() {
    val context = LocalContext.current
    val nav = LocalNav.current
    var saved by remember { mutableStateOf(WakeAlarm.read(context)) }
    var draft by remember { mutableStateOf(saved) }
    var allowed by remember { mutableStateOf(WakeAlarm.allowed(context)) }
    var picking by remember { mutableStateOf(false) }
    val clock = rememberTimePickerState(saved.hour, saved.minute, android.text.format.DateFormat.is24HourFormat(context))
    // The countdown and the permission, looked at again now and then.
    var tick by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(20_000)
            tick++
            allowed = WakeAlarm.allowed(context)
        }
    }
    fun save(next: WakeAlarm.Setting) {
        saved = next
        WakeAlarm.save(context, next)
    }
    // Material's time boxes take the focus (and open the keyboard) as they appear: the page opens
    // calm, and the keyboard comes only when a box is tapped.
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) {
        // The keyboard answers late: asked a few times while the page settles.
        repeat(4) {
            delay(150)
            focus.clearFocus()
            keyboard?.hide()
        }
    }
    val shown = draft.copy(hour = clock.hour, minute = clock.minute)
    M3Page(
        "Wake up to music",
        modifier = Modifier.imePadding(),
        hideHeading = WindowInsets.isImeVisible,
        actions = {
            // On and off take effect at once; the rest waits for Set.
            CheckSwitch(saved.on, { on -> save(saved.copy(on = on)); draft = draft.copy(on = on) }, Modifier.padding(end = 12.dp).semantics { contentDescription = "Alarm on" })
        },
    ) { padding ->
        LazyColumn(contentPadding = padding) {
            if (!allowed) item(key = "allow") {
                NoticeCard("Alarm permission needed", "Let Needle ring at the time you set.") {
                    FilledTonalButton(onClick = {
                        tryOpen("alarm settings") {
                            context.startActivity(
                                Intent(android.provider.Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, android.net.Uri.parse("package:${context.packageName}"))
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                            )
                        }
                    }) { Text("Open settings") }
                }
            }
            item(key = "time") {
                Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("Wake me at", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary, modifier = Modifier.align(Alignment.Start).padding(start = 12.dp, bottom = 12.dp))
                    TimeInput(clock)
                    val next = remember(shown, tick) { WakeAlarm.next(shown.copy(on = true)) }
                    Text(
                        if (next != null) until(next) else "Pick at least one day",
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            item(key = "days") {
                val names = java.text.DateFormatSymbols.getInstance().weekdays
                // Monday first: Calendar's 2..7, then 1 (Sunday). The setting counts Monday as 0.
                val order = listOf(2, 3, 4, 5, 6, 7, 1)
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                ) {
                    order.forEachIndexed { i, calendarDay ->
                        DayButton(names[calendarDay], i in draft.days, Modifier.weight(1f, fill = false)) { on ->
                            draft = draft.copy(days = if (on) draft.days + i else draft.days - i)
                        }
                    }
                }
            }
            item(key = "what") {
                SettingsGroup(null) {
                    linkRow(
                        when (draft.what) { "playlist" -> Icons.AutoMirrored.Rounded.QueueMusic; "shuffle" -> Icons.Rounded.Shuffle; else -> Icons.Rounded.AutoAwesome },
                        "What wakes you",
                        "${draft.whatTitle()} · ${draft.whatLine()}",
                        trailing = { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null) },
                    ) { picking = true }
                    switchRow(Icons.Rounded.VolumeUp, "Fade in", "From quiet to your volume in 2 minutes", draft.fadeIn) { draft = draft.copy(fadeIn = it) }
                    switchRow(Icons.Rounded.Snooze, "Snooze", "10 minutes", draft.snooze) { draft = draft.copy(snooze = it) }
                }
            }
            item(key = "buttons") {
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    FilledTonalButton(onClick = { nav.back() }, modifier = Modifier.weight(1f).height(56.dp)) { Text("Cancel") }
                    Button(onClick = {
                        save(shown.copy(on = true))
                        draft = shown.copy(on = true)
                        nav.back()
                    }, modifier = Modifier.weight(1f).height(56.dp)) { Text("Set") }
                }
            }
        }
    }
    if (picking) WhatWakesYou(draft, { draft = it }) { picking = false }
}

/** A day: round when off, a rounded square in the accent when on (rule 3). */
@Composable
private fun DayButton(name: String, on: Boolean, modifier: Modifier, change: (Boolean) -> Unit) {
    val haptic = rememberHaptic()
    val corner by animateDpAsState(if (on) 14.dp else 22.dp, label = "day")
    val fill by animateColorAsState(if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceContainerHighest, label = "day fill")
    Box(
        modifier
            .size(44.dp)
            .clip(RoundedCornerShape(corner))
            .background(fill)
            .toggleable(on, role = Role.Checkbox) { Haptics.toggle(haptic, it); change(it) }
            .semantics { contentDescription = name },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            name.take(1).uppercase(),
            style = MaterialTheme.typography.titleMedium,
            color = if (on) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface,
        )
    }
}

/** What wakes you: a smart mix, everything shuffled, or one of your playlists. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun WhatWakesYou(s: WakeAlarm.Setting, change: (WakeAlarm.Setting) -> Unit, close: () -> Unit) {
    val playlists by rememberLoaded { playlists() }
    AdaptiveBottomSheet(onDismissRequest = close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 16.dp)) {
            Text("What wakes you", style = MaterialTheme.typography.headlineSmall, modifier = Modifier.padding(start = 28.dp, bottom = 8.dp))
            SettingsGroup(null) {
                pick(Icons.Rounded.AutoAwesome, "A smart mix", "From the song you played last", s.what == "mix") { change(s.copy(what = "mix")); close() }
                pick(Icons.Rounded.Shuffle, "Everything, shuffled", "Your whole library", s.what == "shuffle") { change(s.copy(what = "shuffle")); close() }
            }
            val lists = playlists.orEmpty()
            if (lists.isNotEmpty()) SettingsGroup("Your playlists") {
                lists.forEach { p ->
                    pick(Icons.AutoMirrored.Rounded.QueueMusic, p.name, "Shuffled", s.what == "playlist" && s.playlistId == p.id) {
                        change(s.copy(what = "playlist", playlistId = p.id, playlistName = p.name))
                        close()
                    }
                }
            }
        }
    }
}

private fun fyi.nnx.needle.m3e.kit.SettingsGroupScope.pick(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, subtitle: String, chosen: Boolean, onClick: () -> Unit) {
    row { shapes ->
        SegmentedListItem(
            selected = chosen,
            onClick = onClick,
            shapes = shapes,
            leadingContent = { SettingsIcon(icon) },
            trailingContent = { if (chosen) Icon(Icons.Rounded.Check, "Chosen", tint = MaterialTheme.colorScheme.primary) },
            supportingContent = { Text(subtitle) },
            colors = rowColors(),
        ) { Text(title) }
    }
}
