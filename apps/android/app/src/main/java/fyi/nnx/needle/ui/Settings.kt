package fyi.nnx.needle.ui

import androidx.compose.foundation.gestures.detectTapGestures

import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.DataSaverOn
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Widgets
import androidx.compose.material.icons.rounded.Alarm
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import android.content.Context
import androidx.compose.animation.togetherWith
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.saveable.rememberSaveable
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Face
import androidx.compose.material.icons.rounded.TextFields
import androidx.compose.material.icons.rounded.Forward10
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.toShape
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.DataSaverOn
import androidx.compose.material.icons.rounded.BlurOn
import androidx.compose.material.icons.automirrored.rounded.HelpOutline
import androidx.compose.material.icons.rounded.WavingHand
import androidx.compose.material.icons.rounded.Wallpaper
import androidx.compose.material.icons.rounded.HighQuality
import androidx.compose.material.icons.rounded.VolumeUp
import androidx.compose.material.icons.rounded.VolumeDown
import androidx.compose.material.icons.rounded.ViewHeadline
import androidx.compose.material.icons.rounded.Vibration
import androidx.compose.material.icons.rounded.Verified
import androidx.compose.material.icons.rounded.Update
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Title
import androidx.compose.material.icons.rounded.Timer
import androidx.compose.material.icons.rounded.Swipe
import androidx.compose.material.icons.rounded.SwipeUp
import androidx.compose.material.icons.rounded.SwapHoriz
import androidx.compose.material.icons.rounded.Subtitles
import androidx.compose.material.icons.rounded.SmartDisplay
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Replay10
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.OpenInFull
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.MotionPhotosOff
import androidx.compose.material.icons.rounded.LooksTwo
import androidx.compose.material.icons.rounded.LooksOne
import androidx.compose.material.icons.rounded.Looks3
import androidx.compose.material.icons.rounded.LinearScale
import androidx.compose.material.icons.rounded.LightMode
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Hearing
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.Grain
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.FormatSize
import androidx.compose.material.icons.rounded.FileOpen
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.ColorLens
import androidx.compose.material.icons.rounded.Build
import androidx.compose.material.icons.rounded.BugReport
import androidx.compose.material.icons.rounded.BlurOn
import androidx.compose.material.icons.rounded.BlurLinear
import androidx.compose.material.icons.rounded.Backup
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Animation
import androidx.compose.material.icons.rounded.AllInclusive
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.Forum
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.NewReleases
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.foundation.focusable
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.setProgress
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.sp
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.Discord
import fyi.nnx.needle.core.Accounts
import fyi.nnx.needle.core.DiscordSettings
import fyi.nnx.needle.core.PlaybackSettings
import fyi.nnx.needle.core.SoundSettings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

enum class SettingsSection(val title: String, val summary: String, val icon: ImageVector, val tint: Color) {
    Library("Library", "Music folders and online lookups", Icons.Rounded.LibraryMusic, Color(0xFFE2B46C)),
    Servers("Music servers", "Navidrome and Subsonic", Icons.Rounded.Dns, Color(0xFF8FC6E8)),
    Playback("Playback", "Crossfade and even loudness", Icons.Rounded.PlayCircle, Color(0xFF7FB8E8)),
    Sound("Sound", "Equalizer, balance, and headphones", Icons.Rounded.Equalizer, Color(0xFFB39DDB)),
    Appearance("Appearance", "Colors, motion, and lyrics", Icons.Rounded.Palette, Color(0xFFE8A07F)),
    Scrobbling("Online services", "Last.fm and ListenBrainz", Icons.Rounded.GraphicEq, Color(0xFFD1706B)),
    Discord("Discord", "Show what you play on your profile", Icons.Rounded.Forum, Color(0xFF8C9EFF)),
    Plugins("Plugins", "NetEase lyrics, effects, and commands", Icons.Rounded.Extension, Color(0xFF7FC8B8)),
    Computer("Your computer", "Control Needle there, play its music here", Icons.Rounded.Computer, Color(0xFF9FB4E8)),
    Sync("Sync", "Move history, ratings, and playlists", Icons.Rounded.Sync, Color(0xFFE8C77F)),
    WhatsNew("What's new", "In this version of Needle", Icons.Rounded.NewReleases, Color(0xFFE89FC4)),
    // The Play build has no update part.
    About("About", if (fyi.nnx.needle.BuildConfig.PLAY) "Version and privacy" else "Version, updates, and privacy", Icons.Rounded.Info, Color(0xFF9CC99A)),
}

/** Sections that are pages of their own elsewhere in the app. */
private fun SettingsSection.route(): Route = when (this) {
    SettingsSection.Plugins -> Route.Plugins
    SettingsSection.Computer -> Route.Connect
    SettingsSection.Sync -> Route.Sync
    SettingsSection.WhatsNew -> Route.WhatsNew
    else -> Route.SettingsPage(this)
}

@Composable
fun SettingsScreen(open: (Route) -> Unit) {
    if (isTwoPane()) {
        TwoPaneSettings(open)
        return
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp + LocalBottomInset.current)) {
        item { LargeTitle("Settings") }
        item { SectionList(null) { open(it.route()) } }
    }
}

/**
 * Settings on a tablet, as Android's own Settings there: the sections in a list at the left, and
 * the one chosen open beside it.
 */
@Composable
private fun TwoPaneSettings(open: (Route) -> Unit) {
    var chosen by rememberSaveable { mutableStateOf(SettingsSection.Library) }
    Row(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.width(380.dp).fillMaxHeight(), contentPadding = PaddingValues(bottom = 24.dp + LocalBottomInset.current)) {
            item { LargeTitle("Settings") }
            item { SectionList(chosen) { chosen = it } }
        }
        // The section is not a page of its own here, so it has no way back of its own.
        Box(Modifier.weight(1f).fillMaxHeight()) {
            CompositionLocalProvider(LocalCanGoBack provides false) {
                AnimatedContent(chosen, transitionSpec = { fadeIn(tween(200)) togetherWith fadeOut(tween(120)) }, label = "section") { section ->
                    when (section) {
                        SettingsSection.Plugins -> PluginsScreen(open)
                        SettingsSection.Computer -> ConnectScreen()
                        SettingsSection.Sync -> SyncScreen()
                        SettingsSection.WhatsNew -> WhatsNewScreen()
                        else -> SettingsSectionScreen(section, open)
                    }
                }
            }
        }
    }
}

/** The sections, each with its icon and what is in it; `chosen` is lit in two panes. */
@Composable
private fun SectionList(chosen: SettingsSection?, onChoose: (SettingsSection) -> Unit) {
    // Discord only in builds that have Discord's library.
    val sections = SettingsSection.entries.filter { it != SettingsSection.Discord || Discord.available }
    // The tints are made for the dark pages; on a light page they are deepened to read.
    val light = MaterialTheme.colorScheme.background.luminance() > 0.5f
    Group {
        sections.forEachIndexed { i, section ->
            val tint = if (light) androidx.compose.ui.graphics.lerp(section.tint, Color.Black, 0.45f) else section.tint
            Row(
                Modifier
                    .fillMaxWidth()
                    .background(if (section == chosen) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent)
                    // Beside its page on a tablet, TalkBack says which section is open.
                    .then(
                        if (chosen != null) Modifier.selectable(section == chosen, role = Role.Tab) { onChoose(section) }
                        else Modifier.clickable { onChoose(section) },
                    )
                    .padding(horizontal = 16.dp, vertical = LocalRows.current.pad + 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Box(
                    Modifier.size(42.dp).clip(iconShape()).background(tint.copy(alpha = 0.18f)),
                    contentAlignment = Alignment.Center,
                ) { Icon(section.icon, contentDescription = null, tint = tint) }
                Column(Modifier.weight(1f)) {
                    Text(section.title, style = MaterialTheme.typography.titleMedium)
                    Text(section.summary, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (chosen == null) Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (i < sections.size - 1) Divider()
        }
    }
}

@Composable
fun SettingsSectionScreen(section: SettingsSection, open: (Route) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp + LocalBottomInset.current)) {
        item { LargeTitle(section.title) }
        item {
            when (section) {
                SettingsSection.Library -> LibrarySettings(open)
                SettingsSection.Servers -> MusicServers()
                SettingsSection.Playback -> PlaybackSettingsPage()
                SettingsSection.Sound -> SoundSettingsPage()
                SettingsSection.Appearance -> AppearanceSettings(open)
                SettingsSection.Scrobbling -> ScrobblingSettings()
                SettingsSection.Discord -> DiscordSettingsPage()
                SettingsSection.About -> AboutPage(open)
                else -> {}
            }
        }
    }
}

// ---------- Building blocks

/**
 * Rows under one short heading, on the page itself (the Needle look has no filled groups): a
 * soft line between two rows ([Divider]). The heading is plain: colour is kept for what is chosen.
 */
@Composable
internal fun Group(title: String? = null, footer: String? = null, content: @Composable () -> Unit) {
    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
        if (title != null) {
            Text(
                title,
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurface,
                modifier = Modifier.padding(start = 8.dp, bottom = 8.dp, top = 10.dp).semantics { heading() },
            )
        }
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RowShape),
            // No animateContentSize here: a part that shows or hides is a Reveal, the one
            // height animation; a second one round it lagged behind and cut rows in half.
        ) { content() }
        if (footer != null) {
            Text(
                footer,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 8.dp, end = 8.dp, top = 8.dp),
            )
        }
    }
}

/** Between two rows of a [Group]: a soft line from where the rows' words start. */
@Composable
internal fun Divider() = androidx.compose.material3.HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant, modifier = Modifier.padding(start = 68.dp))

/** A setting that is on or off: the whole row is the one switch, one stop for a remote, and TalkBack says on or off. */
@Composable
internal fun SwitchRow(title: String, summary: String?, checked: Boolean, enabled: Boolean = true, icon: ImageVector? = null, onChange: (Boolean) -> Unit) {
    val haptics = rememberHaptics()
    SettingRow(
        icon, title, summary,
        Modifier.toggleable(checked, enabled = enabled, role = Role.Switch) { haptics(false); onChange(it) },
        enabled = enabled,
    ) { Switch(checked = checked, enabled = enabled, onCheckedChange = null) }
}

/** A setting on a scale: its row (with the value at the right), and the slider under it. */
@Composable
internal fun SliderRow(
    title: String,
    shown: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    steps: Int = 0,
    summary: String? = null,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    onChange: (Float) -> Unit,
    onDone: () -> Unit,
) {
    Column {
        SettingRow(icon, title, summary, Modifier, enabled) {
            Text(shown, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Slider(
            value = value, onValueChange = onChange, onValueChangeFinished = onDone, valueRange = range, steps = steps, enabled = enabled,
            modifier = Modifier.padding(start = if (icon != null) 68.dp else 16.dp, end = 16.dp, bottom = 8.dp).named(title, shown),
        )
    }
}

/** A few values side by side, one chosen: inside a row that opens. */
@Composable
internal fun <T> Segments(options: List<Pair<T, String>>, current: T, onChange: (T) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        options.forEachIndexed { i, (value, label) ->
            SegmentedButton(
                selected = value == current,
                onClick = { onChange(value) },
                shape = SegmentedButtonDefaults.itemShape(i, options.size),
                icon = {},
            ) {
                // Smaller rather than cut, where large text leaves a segment too narrow.
                Text(
                    label,
                    maxLines = 1,
                    softWrap = false,
                    autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = 9.sp, maxFontSize = MaterialTheme.typography.labelLarge.fontSize),
                )
            }
        }
    }
}

/** A row that goes somewhere: its icon, name and line, what it is set to, and an arrow. */
@Composable
internal fun LinkRow(title: String, summary: String?, icon: ImageVector? = null, value: String? = null, onClick: () -> Unit) {
    SettingRow(icon, title, summary, Modifier.clickable(role = Role.Button, onClick = onClick)) {
        if (value != null) Text(value, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
        Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** A longer explanation, inside a row that opens. */
@Composable
internal fun MoreText(text: String) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface)
}

/**
 * Runs a call to the core off the main thread, one at a time in order (settings saved the wrong
 * way round would undo the newer), then `then` on the main thread; a failure says so.
 */
private fun background(then: () -> Unit = {}, work: () -> Unit) {
    NeedleApp.instance.scope.launch(NeedleApp.instance.saves) {
        runCatching { work() }
            .onSuccess { withContext(Dispatchers.Main) { then() } }
            .onFailure { showMessage(it.message ?: "That did not work") }
    }
}

// ---------- Library

/** The phone's Downloads folder, by path: Needle reads it as any other (its own row, as Music's). */
internal val downloadsPath: String
    get() = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS).path

/**
 * A folder chosen in Android's picker, as a path Needle can read ("primary:Music" is the
 * phone's own Music folder; other volumes, like an SD card, have their own id).
 *
 * The picker's Downloads shortcut is another provider (the downloads provider), whose folders
 * have no path in their id but "raw:" ones; its folders are in the Downloads folder, so any other
 * of its folders is taken as the Downloads folder itself. (Android 11 and newer refuse the
 * Downloads root in the picker: the Use the Downloads folder row adds it.)
 */
internal fun treePath(uri: Uri): String? {
    val id = runCatching { DocumentsContract.getTreeDocumentId(uri) }.getOrNull() ?: return null
    if (uri.authority == "com.android.providers.downloads.documents") {
        val raw = id.removePrefix("raw:").takeIf { id.startsWith("raw:") && File(it).isDirectory }
        return raw ?: downloadsPath
    }
    val volume = id.substringBefore(':')
    val rest = id.substringAfter(':', "")
    val root = if (volume == "primary") Environment.getExternalStorageDirectory().path else "/storage/$volume"
    val path = if (rest.isEmpty()) root else "$root/$rest"
    // Other places in the picker (Downloads, cloud drives) are not folders Needle can read.
    if (!File(path).isDirectory) {
        showMessage("Needle can read folders on the phone or an SD card. Choose one there.")
        return null
    }
    return path
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun LibrarySettings(open: (Route) -> Unit) {
    val foldersLoad = rememberLoaded { folders() }
    val folders by foldersLoad
    val scan by NeedleApp.instance.scan.collectAsState()
    val countLoad = rememberLoaded(scan.running) { songCount() }
    val count by countLoad
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    var removing by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { playback = withContext(Dispatchers.IO) { runCatching { core.playbackSettings() }.getOrNull() } }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        val path = uri?.let(::treePath) ?: return@rememberLauncherForActivityResult
        // The lists are read again once the folder is in (a scan may hold it back a moment).
        background(then = { NeedleApp.instance.libraryChanged() }) { core.addFolder(path) }
    }
    val music = File(Environment.getExternalStorageDirectory(), Environment.DIRECTORY_MUSIC).path

    MusicAccessNotice(Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
    FolderCoversAccess(Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
    Group("Music folders", footer = "Needle reads them again each time it starts.") {
        folders.orEmpty().forEach { folder ->
            val name = folder.substringAfterLast('/').ifBlank { folder }
            SettingRow(Icons.Rounded.Folder, name, folder) {
                IconButton(onClick = { removing = folder }) {
                    Icon(Icons.Rounded.Delete, contentDescription = "Stop reading $name", tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Divider()
        }
        val downloads = downloadsPath
        val downloadsIn = folders?.contains(downloads) != false
        LinkRow("Add a folder", if (downloadsIn) "On the phone or an SD card" else "On the phone or an SD card; Downloads has its own row", Icons.Rounded.CreateNewFolder) { tryOpen("file picker") { pick.launch(null) } }
        if (folders?.contains(music) == false) {
            Divider()
            LinkRow("Use the Music folder", "The usual place for music files", Icons.Rounded.LibraryMusic) {
                background(then = { NeedleApp.instance.libraryChanged() }) { core.addFolder(music) }
            }
        }
        // Android's picker cannot choose the Downloads folder itself (since Android 11): its own row.
        if (!downloadsIn) {
            Divider()
            LinkRow("Use the Downloads folder", "Music you downloaded", Icons.Rounded.Download) {
                background(then = { NeedleApp.instance.libraryChanged() }) { core.addFolder(downloads) }
            }
        }
    }
    Group("Reading") {
        Column(Modifier.animateContentSize()) {
            SettingRow(
                Icons.Rounded.Sync,
                if (scan.running) "Reading your music" else "${count(count?.toInt() ?: 0, "song")} in your library",
                if (scan.running) "${scan.scanned} files, ${scan.imported} new" else scan.error,
            ) {
                if (!scan.running && folders?.isNotEmpty() == true) TextButton(onClick = { core.rescan() }) { Text("Read again") }
            }
            if (scan.running) LinearWavyProgressIndicator(modifier = Modifier.fillMaxWidth().padding(start = 68.dp, end = 16.dp, bottom = 14.dp))
        }
        Divider()
        // The core's folder scan does it (Android finds songs only through it).
        val choices by NeedleApp.instance.more.collectAsState()
        SwitchRow("Forget songs that are gone", "Reading forgets songs whose file is gone or broken", choices.forgetMissing, icon = Icons.Rounded.DeleteSweep) { on ->
            NeedleApp.instance.updateMore { it.copy(forgetMissing = on) }
        }
    }
    // Which songs make one album (needle_core::grouping): the files never change.
    val more by NeedleApp.instance.more.collectAsState()
    Group("Albums", footer = "Which songs make one album. Your files never change.") {
        val ways = listOf("tags" to "Album artist and album", "folder" to "Folder")
        ExpandRow(
            Icons.Rounded.Album,
            "What makes an album",
            if (more.albumGrouping == "folder") "Songs in one folder with one album name, when they have no album artist." else "Songs with the same album artist and album name.",
            // Short beside the row; the full names are on the choices under it.
            if (more.albumGrouping == "folder") "Folder" else "Tags",
        ) {
            Segments(ways, more.albumGrouping) { way -> NeedleApp.instance.updateMore { it.copy(albumGrouping = way) } }
        }
        Divider()
        SwitchRow(
            "Compilations as one album",
            "Songs tagged as a compilation, with no album artist, are one album by Various Artists.",
            more.compilationsVarious,
            icon = Icons.Rounded.Groups,
        ) { on -> NeedleApp.instance.updateMore { it.copy(compilationsVarious = on) } }
    }
    val context = LocalContext.current
    val backup = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching {
                val file = File(context.cacheDir, "needle-backup.db")
                core.backupLibrary(file.absolutePath)
                context.contentResolver.openOutputStream(uri)!!.use { out -> file.inputStream().use { it.copyTo(out) } }
                file.delete()
            }.onSuccess { showMessage("Saved a backup of your library") }.onFailure { showMessage(it.message ?: "Could not save the backup") }
        }
    }
    Group("Tools") {
        LinkRow("Fix my library", if (!fyi.nnx.needle.BuildConfig.PLAY) "Duplicates, covers, tags, tidy files" else if (filesChangeable) "Duplicates, covers, tags" else "Duplicates and covers", Icons.Rounded.Build) { open(Route.FixLibrary) }
        Divider()
        LinkRow("Import", "Plays, stars, and playlists from elsewhere", Icons.Rounded.Download) { open(Route.Import) }
        Divider()
        LinkRow("Back up the library", "Plays, stars, playlists, settings, in one file", Icons.Rounded.Backup) {
            tryOpen("file picker") { backup.launch("needle-library-${java.time.LocalDate.now()}.db") }
        }
    }
    playback?.let { p ->
        Group("Online") {
            SwitchRow("Look up lyrics and artists", "LRCLIB for lyrics, fanart.tv for artists", p.onlineMedia, icon = Icons.Rounded.Language) {
                val next = p.copy(onlineMedia = it)
                playback = next
                background { core.setPlaybackSettings(next); NeedleApp.instance.artistPicturesAllowed() }
            }
            Divider()
            ExpandRow(Icons.Rounded.Info, "What is sent", "Only what a lookup needs") {
                MoreText("When a song has no lyrics of its own, Needle asks LRCLIB for them with the song's title, artist, album, and length. For an artist's page, Needle asks MusicBrainz for the artist's ID by name, and sends fanart.tv only that ID. Nothing else is sent.")
            }
            Reveal(p.onlineMedia) {
                Divider()
                ArtistPicturesRow()
                Divider()
                FanartKeyRow()
            }
        }
    }
    removing?.let { folder ->
        GlassAlertDialog(
            onDismissRequest = { removing = null },
            title = { Text("Stop reading this folder?") },
            text = { Text("Its songs leave your library. The files stay on your phone.") },
            confirmButton = {
                TextButton(onClick = {
                    background { core.removeFolder(folder); NeedleApp.instance.libraryChanged() }
                    removing = null
                }) { Text("Stop reading") }
            },
            dismissButton = { TextButton(onClick = { removing = null }) { Text("Cancel") } },
        )
    }
}

// ---------- Playback

@Composable
private fun PlaybackSettingsPage() {
    var settings by remember { mutableStateOf<PlaybackSettings?>(null) }
    LaunchedEffect(Unit) { settings = withContext(Dispatchers.IO) { runCatching { core.playbackSettings() }.getOrNull() } }
    val app by NeedleApp.instance.app.collectAsState()
    val s = settings ?: return
    fun save(next: PlaybackSettings) {
        settings = next
        background { core.setPlaybackSettings(next) }
    }
    // Shown as off, and kept: they apply again when Needle's USB driver lets go.
    val off = soundToolsOff()
    // DESIGN part 19, "Low data mode" (QUALITY-APPS.md, changed again 2026-11-23): Settings
    // only, the FIRST row of the page, above the first group: a plain row with no heading (a row
    // is not a new group); the next group's own space stands under it. Only where this device
    // shows a video's picture (a TV plays it as its sound).
    if (fyi.nnx.needle.video.VideoClock.offered()) Group {
        var lowData by remember { mutableStateOf(runCatching { core.videoQuality().lowData }.getOrDefault(false)) }
        SwitchRow("Low data mode", "Smaller video pictures, to use less data.", lowData, icon = Icons.Rounded.DataSaverOn) { on ->
            runCatching { core.setLowDataMode(on) }
            lowData = runCatching { core.videoQuality().lowData }.getOrDefault(on)
        }
    }
    Group("Between songs") {
        var fade by remember { mutableStateOf(s.crossfade) }
        SliderRow(
            "Crossfade",
            if (off || fade < 0.5f) "Off" else "${fade.toInt()} s",
            if (off) 0f else fade,
            0f..12f,
            steps = 11,
            summary = if (off) OffWithUsb else "Songs overlap; albums stay gapless",
            enabled = !off,
            icon = Icons.Rounded.SwapHoriz,
            onChange = { fade = it },
            onDone = { save(s.copy(crossfade = fade)) },
        )
        // The playing song cannot have it (an Apple Music song): the setting stays as it is.
        RestNote(Tool.Crossfade)
        // Smart mixes: only while there is a crossfade to time (SETTINGS-STYLE.md, a dependent row).
        val mixes by NeedleApp.instance.more.collectAsState()
        DependentRow(fade >= 0.5f) {
            SwitchRow("Smart mixes", if (off) OffWithUsb else "Fades where the music ends, in whole bars", mixes.smartMix && !off, enabled = !off, icon = Icons.Rounded.AutoAwesome) { on ->
                NeedleApp.instance.updateMore { it.copy(smartMix = on) }
            }
        }
        Divider()
        val loudness = when {
            !s.replayGain -> 0
            s.albumGain -> 2
            else -> 1
        }
        ExpandRow(
            Icons.Rounded.GraphicEq,
            "Even out loudness",
            if (off) OffWithUsb else "From the songs' ReplayGain tags",
            if (off) "Off" else listOf("Off", "Song", "Album")[loudness],
            enabled = !off,
        ) {
            Segments(listOf(0 to "Off", 1 to "Song", 2 to "Album"), loudness) { i -> save(s.copy(replayGain = i > 0, albumGain = i == 2)) }
            MoreText("Album keeps an album's quiet and loud songs as the artist made them.")
        }
    }
    // Android's own: the alarm, and the Quick Settings tile. Not on a TV: it has no Quick
    // Settings, most have no place to allow exact alarms, and one asleep does not wake to play.
    if (!isTv()) Group("Alarm and tile") {
        val context = androidx.compose.ui.platform.LocalContext.current
        val alarm = remember { fyi.nnx.needle.WakeAlarm.read(context) }
        LinkRow("Wake up to music", "A playlist or a smart mix as your alarm", Icons.Rounded.Alarm, if (alarm.on) fyi.nnx.needle.WakeAlarm.timeText(context, alarm) else "Off") {
            Ui.openRoute.tryEmit(Route.Alarm)
        }
        var tile by remember { mutableStateOf(fyi.nnx.needle.TileAction.read(context)) }
        val tiles = listOf("mix" to "Smart mix", "shuffle" to "Shuffle all", "sleep" to "Sleep 30 min")
        ExpandRow(Icons.Rounded.Widgets, "Quick Settings tile", "What it plays with nothing to go on with", tiles.first { it.first == tile }.second) {
            Segments(tiles, tile) { tile = it; fyi.nnx.needle.TileAction.set(context, it) }
        }
    }
    Group("When you choose a song") {
        SwitchRow("Open the player on play", "Shown as soon as a song starts", app.openPlayerOnPlay, icon = Icons.Rounded.OpenInFull) { on ->
            NeedleApp.instance.updateApp { it.copy(openPlayerOnPlay = on) }
        }
        Divider()
        // As in Spotify, the same setting as on the computer and the Mac (the core's).
        val more by NeedleApp.instance.more.collectAsState()
        SwitchRow("Shuffle stays on", "Shuffle turns on and off; the song goes on", more.shuffleStays, icon = Icons.Rounded.Shuffle) { on ->
            NeedleApp.instance.updateMore { it.copy(shuffleStays = on) }
            // Turned off while shuffle is on: back to the list's own order.
            if (!on) NeedleApp.instance.scope.launch(Dispatchers.IO) {
                if (runCatching { core.playback().shuffle }.getOrDefault(false)) runCatching { core.setShuffle(false) }
            }
        }
    }
    Group("When Up next ends") {
        var query by remember(s.autoplayQuery) { mutableStateOf(s.autoplayQuery) }
        // Checked off the main thread as it is typed.
        val problem by androidx.compose.runtime.produceState<String?>(null, query) {
            value = if (query.isBlank()) null else withContext(Dispatchers.IO) {
                runCatching { if (core.isRule(query)) core.checkRule(query) else null }.getOrNull()
            }
        }
        val keep = { if (query != s.autoplayQuery && problem == null) { save(s.copy(autoplayQuery = query.trim())); showMessage("Saved") } }
        ExpandRow(Icons.Rounded.AllInclusive, "When the queue runs out", "Songs that match a search", s.autoplayQuery.ifBlank { "Off" }) {
            OutlinedTextField(
                query, { query = it },
                label = { Text("Search") },
                placeholder = { Text("rating >= 4") },
                singleLine = true,
                isError = problem != null,
                supportingText = { Text(problem ?: "Leave it empty to stop when Up next ends.") },
                trailingIcon = {
                    if (query != s.autoplayQuery && problem == null) TextButton(onClick = keep) { Text("Save") }
                },
                // The keyboard's Done saves too: on a TV the Save beside the words is out of the remote's reach.
                keyboardOptions = KeyboardOptions(imeAction = androidx.compose.ui.text.input.ImeAction.Done),
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { keep() }),
                modifier = Modifier.remoteEscape().fillMaxWidth(),
            )
        }
    }
    Group("Radio") {
        val measuredLoad = rememberLoaded(s.soundAnalysis) { measured() }
        val measured by measuredLoad
        SwitchRow(
            "Measure songs for radio",
            measured?.let { m -> if (m.size == 2 && m[1] > 0u) "${m[0]} of ${m[1]} measured" else null } ?: "How each song sounds, read on this phone",
            s.soundAnalysis,
            icon = Icons.Rounded.Radio,
        ) { save(s.copy(soundAnalysis = it)) }
    }
}

// ---------- Sound

@Composable
private fun SoundSettingsPage() {
    var sound by remember { mutableStateOf<SoundSettings?>(null) }
    val presets = remember { core.eqPresets() }
    val bands = remember { core.eqBands() }
    LaunchedEffect(Unit) { sound = withContext(Dispatchers.IO) { runCatching { core.soundSettings() }.getOrNull() } }
    val s = sound ?: return
    fun save(next: SoundSettings) {
        sound = next
        background { core.setSoundSettings(next) }
    }
    val context = LocalContext.current
    var mine by remember { mutableStateOf(core.myPresets()) }
    var naming by remember { mutableStateOf(false) }
    fun reload() {
        NeedleApp.instance.scope.launch {
            sound = withContext(Dispatchers.IO) { runCatching { core.soundSettings() }.getOrNull() }
            mine = withContext(Dispatchers.IO) { core.myPresets() }
        }
    }
    val saveEq = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching {
                val text = core.eqFileText()
                context.contentResolver.openOutputStream(uri)?.use { it.write(text.toByteArray()) } ?: error("Could not save it")
            }.onSuccess { showMessage("Saved in the Equalizer APO format.") }.onFailure { showMessage(it.message ?: "Could not save it") }
        }
    }
    val correction = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        pickedFile(context, uri, { core.loadEqFile(it) }) {
            showMessage("Loaded a correction with ${count(it.toInt(), "band")}")
            reload()
        }
    }
    // Shown as off, and kept: they apply again when Needle's USB driver lets go.
    val off = soundToolsOff()
    Group("Equalizer", footer = if (s.eq && !off && s.mode == "parametric") "Loads AutoEq (ParametricEQ.txt) or Equalizer APO files." else null) {
        SwitchRow("Equalizer", if (off) OffWithUsb else "Shape the sound", s.eq && !off, enabled = !off, icon = Icons.Rounded.Equalizer) { save(s.copy(eq = it)) }
        RestNote(Tool.Eq)
        // A Reveal, not a bare AnimatedVisibility: in a Group (no Column scope) that grew from a
        // corner, cutting the panel from the left as well as the foot.
        Reveal(s.eq && !off) {
            Column {
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                    listOf("graphic" to "Ten bands", "parametric" to "Parametric").forEachIndexed { i, (mode, label) ->
                        SegmentedButton(
                            selected = s.mode == mode,
                            onClick = { save(s.copy(mode = mode)) },
                            shape = SegmentedButtonDefaults.itemShape(i, 2),
                        ) { Text(label) }
                    }
                }
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(mine) { name ->
                        FilterChip(
                            selected = s.preset == name,
                            onClick = { background(then = { reload() }) { core.usePreset(name) } },
                            label = { Text(name) },
                            leadingIcon = { Icon(Icons.Rounded.Star, contentDescription = "Yours", modifier = Modifier.size(16.dp)) },
                        )
                    }
                    if (s.mode == "graphic") items(presets) { preset ->
                        FilterChip(
                            selected = s.preset == preset.name,
                            onClick = { save(s.copy(preset = preset.name, preamp = preset.preamp, bands = preset.bands)) },
                            label = { Text(preset.name) },
                        )
                    }
                }
                if (s.mode == "graphic") {
                    EqualizerBands(s.bands, bands) { changed -> save(s.copy(bands = changed, preset = "Custom")) }
                } else {
                    ParametricBands(s.parametric) { changed -> save(s.copy(parametric = changed, preset = "Custom")) }
                }
                var preamp by remember(s.preamp) { mutableStateOf(s.preamp) }
                SliderRow(
                    "Preamp",
                    "%+.1f dB".format(preamp),
                    preamp,
                    -12f..6f,
                    summary = "Lower it if boosts make songs clip",
                    icon = Icons.Rounded.VolumeDown,
                    onChange = { preamp = it },
                    onDone = { save(s.copy(preamp = preamp)) },
                )
                Row(Modifier.padding(horizontal = 8.dp, vertical = 4.dp)) {
                    TextButton(onClick = { naming = true }) { Text("Save as a preset") }
                    if (s.preset in mine) TextButton(onClick = { background { core.deletePreset(s.preset) }; mine = mine - s.preset }) { Text("Delete ${s.preset}") }
                }
                // Onto a second line with large text, rather than squeezed.
                androidx.compose.foundation.layout.FlowRow(Modifier.padding(start = 8.dp, bottom = 8.dp)) {
                    TextButton(onClick = { tryOpen("file picker") { correction.launch(arrayOf("text/plain", "*/*")) } }) {
                        Text("Load a headphone correction…")
                    }
                    // As the Mac: the equalizer as a ParametricEQ.txt, which AutoEq and other players read.
                    TextButton(onClick = { tryOpen("file picker") { saveEq.launch("ParametricEQ.txt") } }) { Text("Save EQ file…") }
                }
            }
        }
    }
    if (naming) {
        var name by remember { mutableStateOf("") }
        GlassAlertDialog(
            onDismissRequest = { naming = false },
            title = { Text("Save as a preset") },
            text = { OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true, modifier = Modifier.remoteEscape()) },
            confirmButton = {
                TextButton(enabled = name.isNotBlank(), onClick = {
                    naming = false
                    NeedleApp.instance.scope.launch {
                        withContext(Dispatchers.IO) { runCatching { core.savePreset(name) } }
                            .onSuccess { showMessage("Saved $name") }
                            .onFailure { showMessage(it.message ?: "Could not save it") }
                        reload()
                    }
                }) { Text("Save") }
            },
            dismissButton = { TextButton(onClick = { naming = false }) { Text("Cancel") } },
        )
    }
    Group("Headphones and speakers") {
        SwitchRow("Crossfeed", if (off) OffWithUsb else "Sides blend a little, as with speakers", s.crossfeed && !off, enabled = !off, icon = Icons.Rounded.Headphones) {
            save(s.copy(crossfeed = it))
        }
        Divider()
        SwitchRow("Mono", if (off) OffWithUsb else "Both sides the same, for one earbud", s.mono && !off, enabled = !off, icon = Icons.Rounded.Hearing) { save(s.copy(mono = it)) }
        Divider()
        UsbBitPerfect()
        var balance by remember(s.balance) { mutableStateOf(s.balance) }
        SliderRow(
            "Balance",
            when {
                off -> "Off"
                balance < -0.02f -> "Left ${(-balance * 100).toInt()}%"
                balance > 0.02f -> "Right ${(balance * 100).toInt()}%"
                else -> "Center"
            },
            if (off) 0f else balance,
            -1f..1f,
            summary = if (off) OffWithUsb else null,
            enabled = !off,
            icon = Icons.Rounded.Tune,
            onChange = { balance = if (kotlin.math.abs(it) < 0.04f) 0f else it },
            onDone = { save(s.copy(balance = balance)) },
        )
    }
    PluginEffects()
}

/**
 * Ten upright bars, dragged up and down, with a line through their tops. With a remote or keys,
 * each bar takes the focus; OK takes hold of it, up and down then move it half a decibel, and
 * OK or Back lets go. Not held, up and down move on through the page as anywhere else.
 */
@Composable
private fun EqualizerBands(gains: List<Float>, frequencies: List<Float>, onChange: (List<Float>) -> Unit) {
    var live by remember(gains) { mutableStateOf(gains) }
    val haptics = rememberHaptics()
    // A drag outlives the composition it began in: it saves through the latest settings.
    val save by androidx.compose.runtime.rememberUpdatedState(onChange)
    Row(
        Modifier.fillMaxWidth().height(220.dp).padding(horizontal = 12.dp, vertical = 16.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        live.forEachIndexed { i, gain ->
            Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                // Half steps show as such (+1.5); whole ones without a point (+2).
                var held by remember { mutableStateOf(false) }
                // Back lets go of a held band, before it would leave the page.
                androidx.activity.compose.BackHandler(enabled = held) { held = false }
                Text(
                    if (gain % 1f == 0f) "%+.0f".format(gain) else "%+.1f".format(gain),
                    style = MaterialTheme.typography.labelSmall,
                    color = if (held) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    softWrap = false,
                )
                val focus = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
                // The knob glides only to a place tapped on the track; dragged, it stays under the
                // finger, and moved by keys it is there at once.
                var glide by remember { mutableStateOf(false) }
                val nudge: (Float) -> Unit = { by ->
                    glide = false
                    live = live.toMutableList().also { it[i] = (it[i] + by).coerceIn(-12f, 12f) }
                    save(live)
                }
                BoxWithConstraints(
                    Modifier
                        .weight(1f)
                        // The band's whole share of the row to take hold of, not a thin strip.
                        .fillMaxWidth()
                        .padding(vertical = 6.dp)
                        .focusRing(focus, 14.dp)
                        .onFocusChanged { if (!it.isFocused) held = false }
                        .onKeyEvent {
                            val down = it.type == androidx.compose.ui.input.key.KeyEventType.KeyDown
                            when (it.key) {
                                androidx.compose.ui.input.key.Key.DirectionCenter, androidx.compose.ui.input.key.Key.Enter, androidx.compose.ui.input.key.Key.NumPadEnter -> {
                                    if (down) held = !held
                                    true
                                }
                                androidx.compose.ui.input.key.Key.Back, androidx.compose.ui.input.key.Key.Escape -> {
                                    if (!held) return@onKeyEvent false
                                    if (down) held = false
                                    true
                                }
                                androidx.compose.ui.input.key.Key.DirectionUp, androidx.compose.ui.input.key.Key.DirectionDown -> {
                                    if (!held) return@onKeyEvent false
                                    if (down) nudge(if (it.key == androidx.compose.ui.input.key.Key.DirectionUp) 0.5f else -0.5f)
                                    true
                                }
                                else -> false
                            }
                        }
                        .semantics {
                            contentDescription = frequencies.getOrNull(i)?.let { f -> if (f >= 1000f) "${(f / 1000f).let { k -> if (k % 1f == 0f) k.toInt().toString() else k.toString() }} kHz" else "${f.toInt()} Hz" } ?: "Band ${i + 1}"
                            progressBarRangeInfo = androidx.compose.ui.semantics.ProgressBarRangeInfo(live[i], -12f..12f, 48)
                            setProgress { v -> nudge(((Math.round(v * 2) / 2f) - live[i])); true }
                        }
                        .focusable(interactionSource = focus)
                        .pointerInput(i, gains) {
                            detectVerticalDragGestures(
                                onDragStart = { glide = false },
                                onDragEnd = { haptics(false); save(live) },
                            ) { change, _ ->
                                val y = change.position.y.coerceIn(0f, size.height.toFloat())
                                val value = 12f - 24f * y / size.height
                                val snapped = (Math.round(value * 2) / 2f).coerceIn(-12f, 12f)
                                live = live.toMutableList().also { it[i] = snapped }
                            }
                        }
                        // A tap on the track sets the band there.
                        .pointerInput(i, gains) {
                            detectTapGestures(onTap = { at ->
                                val y = at.y.coerceIn(0f, size.height.toFloat())
                                val value = (Math.round((12f - 24f * y / size.height) * 2) / 2f).coerceIn(-12f, 12f)
                                glide = true
                                haptics(false)
                                live = live.toMutableList().also { it[i] = value }
                                save(live)
                            })
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    val fraction by animateFloatAsState(
                        (gain + 12f) / 24f,
                        if (glide && !reduceMotion()) androidx.compose.animation.core.spring(dampingRatio = 1f, stiffness = 600f) else androidx.compose.animation.core.snap(),
                        label = "band",
                    )
                    // The track, the level from the middle, and the knob.
                    Box(Modifier.width(6.dp).fillMaxHeight().clip(CircleShape).background(MaterialTheme.colorScheme.surfaceContainerHighest))
                    val knobY = maxHeight * (1f - fraction) - maxHeight / 2
                    Box(
                        Modifier
                            .align(Alignment.Center)
                            .offset(y = knobY)
                            .size(20.dp)
                            .clip(CircleShape)
                            .background(MaterialTheme.colorScheme.primary),
                    )
                }
                Text(frequencyLabel(frequencies.getOrElse(i) { 0f }), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

private fun frequencyLabel(hz: Float) = if (hz >= 1000) "${(hz / 1000).toInt()}k" else hz.toInt().toString()

// ---------- Appearance

/**
 * Appearance, calm: pictures only where the choice is how Needle looks (the themes), small grey
 * sketches for the choices of layout (only the part that changes in the accent), and plain rows
 * with a switch for the rest.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AppearanceSettings(open: (Route) -> Unit) {
    val app by NeedleApp.instance.app.collectAsState()
    val update = NeedleApp.instance::updateApp
    val context = LocalContext.current
    var themes by remember { mutableStateOf(core.themes()) }
    val importTheme = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        pickedFile(context, uri, { core.importTheme(it) }) { name ->
            themes = core.themes()
            NeedleApp.instance.themeVersion.value++
            showMessage("Added $name")
        }
    }
    Group("Look") {
        LookCards(BuiltInLooks + themes.map(::lookCard), app.theme) { id -> update { it.copy(theme = id) } }
        Divider()
        // Glass or Material, with any theme (material/MaterialChrome.kt).
        StyleRow(app.uiStyle) { id -> update { it.copy(uiStyle = id) } }
        Divider()
        LinkRow("New theme", "Your own colors", Icons.Rounded.Add) { open(Route.ThemeEditor(null)) }
        Divider()
        LinkRow("Add a theme file", "From the desktop or needle.nnx.fyi/themes", Icons.Rounded.FileOpen) { tryOpen("file picker") { importTheme.launch(arrayOf("*/*")) } }
        Reveal(themes.any { it.id == app.theme }) {
            Divider()
            LinkRow("Edit this theme", themes.firstOrNull { it.id == app.theme }?.name, Icons.Rounded.Edit) { open(Route.ThemeEditor(app.theme)) }
        }
    }
    // A theme of your own sets its accent itself: the row stays, greyed, and says so.
    val ownTheme = app.theme !in listOf("night", "midnight", "day", "light")
    Group("Accent") {
        // The wallpaper's colours are one of the accents (Android 12 and newer), first in the row:
        // a chosen accent always won over the old "Colors from your wallpaper" switch, so the two
        // can no longer fight. The saved switch is kept: the Wallpaper swatch sets it, any other
        // colour clears it, so a choice made before still shows as chosen.
        val wallpaperOffered = Build.VERSION.SDK_INT >= 31
        val wallpaperChosen = wallpaperOffered && app.wallpaperColors && app.accentColor.isBlank()
        SettingRow(
            Icons.Rounded.Palette,
            "Accent",
            when {
                ownTheme -> "Set by your theme. Choose Night, Midnight, or Day to pick one"
                app.ambientColors -> "While a song plays, the song's colors are used"
                else -> "Where no cover gives the color"
            },
            enabled = !ownTheme,
        )
        val swatches = listOf(
            "" to Color(0xFFE2B46C), "#E5484D" to Color(0xFFE5484D), "#E93D82" to Color(0xFFE93D82),
            "#8E4EC6" to Color(0xFF8E4EC6), "#3E63DD" to Color(0xFF3E63DD), "#0090FF" to Color(0xFF0090FF),
            "#12A594" to Color(0xFF12A594), "#46A758" to Color(0xFF46A758), "#F76B15" to Color(0xFFF76B15),
        )
        // What TalkBack calls each one.
        val names = listOf("Gold, Needle's own", "Red", "Pink", "Purple", "Blue", "Sky blue", "Teal", "Green", "Orange")
        val light = MaterialTheme.colorScheme.background.luminance() > 0.5f
        val wallpaper = if (wallpaperOffered) {
            remember(light) {
                if (Build.VERSION.SDK_INT >= 31) {
                    (if (light) androidx.compose.material3.dynamicLightColorScheme(context) else androidx.compose.material3.dynamicDarkColorScheme(context)).primary
                } else Color.Gray
            }
        } else null
        @Composable
        fun Swatch(color: Color, chosen: Boolean, name: String, mark: ImageVector?, onChoose: () -> Unit) {
            Box(
                Modifier
                    .size(46.dp)
                    .clip(CircleShape)
                    .selectable(chosen, enabled = !ownTheme, role = Role.RadioButton, onClick = onChoose)
                    .semantics { contentDescription = name },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier.size(30.dp).clip(CircleShape).background(color)
                        .border(if (chosen) 2.dp else 0.dp, MaterialTheme.colorScheme.onSurface, CircleShape),
                    contentAlignment = Alignment.Center,
                ) {
                    when {
                        chosen -> Icon(Icons.Rounded.Check, contentDescription = null, tint = Color.White, modifier = Modifier.size(16.dp))
                        mark != null -> Icon(mark, contentDescription = null, tint = Color.White, modifier = Modifier.size(16.dp))
                    }
                }
            }
        }
        // Each a full finger's width to tap, onto a second line where the screen is narrow.
        // Greyed with a theme of your own, which sets the accent.
        androidx.compose.foundation.layout.FlowRow(
            Modifier.fillMaxWidth().padding(start = 60.dp, end = 12.dp, bottom = 10.dp).alpha(if (ownTheme) 0.38f else 1f),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            if (wallpaper != null) {
                Swatch(wallpaper, wallpaperChosen, "Wallpaper", Icons.Rounded.Wallpaper) {
                    update { it.copy(accentColor = "", wallpaperColors = true) }
                }
            }
            swatches.forEachIndexed { n, (id, color) ->
                val chosen = app.accentColor.equals(id, ignoreCase = true) && !(id.isEmpty() && wallpaperChosen)
                Swatch(color, chosen, names[n], null) { update { it.copy(accentColor = id, wallpaperColors = false) } }
            }
        }
    }
    Group("Color") {
        SwitchRow("Colors from covers", "Albums, playlists, and artists", app.coverColors, icon = Icons.Rounded.ColorLens) { on -> update { it.copy(coverColors = on) } }
        Divider()
        SwitchRow("Colors from the music", "The whole app takes the song's colors", app.ambientColors, icon = Icons.Rounded.AutoAwesome) { on -> update { it.copy(ambientColors = on) } }
        Divider()
        // Not greyed while Colors from the music is on: it still gives the dock's glass the
        // song's colour from the left (playingGlassCover), which the music's colours do not.
        SwitchRow("Mini player in the song's color", "Otherwise it matches the page", app.miniPlayerColored, icon = Icons.Rounded.SmartDisplay) { on -> update { it.copy(miniPlayerColored = on) } }
    }
    Group("Player") {
        val more by NeedleApp.instance.more.collectAsState()
        val chosen = chosenButtons(more.playerButtons)
        ExpandRow(Icons.Rounded.Tune, "Player buttons", "Which buttons the player shows", value = count(chosen.count { it in MainRowPlayerButtons }, "button")) {
            PlayerButtonsEditor(
                chosen,
                { list -> NeedleApp.instance.updateMore { it.copy(playerButtons = list) } },
                more.playerTools,
                { list -> NeedleApp.instance.updateMore { it.copy(playerTools = list) } },
                more.playerHeart,
                { on -> NeedleApp.instance.updateMore { it.copy(playerHeart = on) } },
            )
        }
        Divider()
        SketchRow(Icons.Rounded.Album, "Cover", "Its shape in the player", listOf(
            Sketch("square", "Square") { accent, grey -> PlayerSketch(grey) { Box(Modifier.size(22.dp).clip(RoundedCornerShape(4.dp)).background(accent)) } },
            Sketch("round", "Record") { accent, grey -> PlayerSketch(grey) { Box(Modifier.size(22.dp).clip(CircleShape).background(accent)) } },
            // The Needle look has no scalloped shapes: an older "shape" choice shows as Square.
        ), if (app.coverShape == "shape") "square" else app.coverShape) { id -> update { it.copy(coverShape = id) } }
        Divider()
        // Six styles of Play (the other buttons stay plain icons): a grey skip at each side, Play
        // in the accent. An older Round, Minimal, or Expressive shows (and plays) as Accent.
        SketchRow(Icons.Rounded.PlayCircle, "Buttons", "Play, pause, and skip", listOf(
            Sketch("accent", "Accent") { accent, grey -> ButtonsSketch(grey) { Box(Modifier.size(18.dp).clip(CircleShape).background(accent)) } },
            Sketch("glass", "Glass") { accent, grey ->
                ButtonsSketch(grey) {
                    Box(Modifier.size(18.dp).clip(CircleShape).background(accent.copy(alpha = 0.22f)).border(1.dp, accent.copy(alpha = 0.7f), CircleShape))
                }
            },
            Sketch("wide", "Wide") { accent, grey -> ButtonsSketch(grey, gap = 2) { Box(Modifier.size(width = 28.dp, height = 16.dp).clip(CircleShape).background(accent)) } },
            Sketch("ring", "Ring") { accent, grey -> ButtonsSketch(grey) { Box(Modifier.size(18.dp).border(2.dp, accent, CircleShape)) } },
            Sketch("square", "Soft square") { accent, grey -> ButtonsSketch(grey) { Box(Modifier.size(18.dp).clip(RoundedCornerShape(6.dp)).background(accent)) } },
            Sketch("trio", "Trio") { accent, grey ->
                Row(
                    Modifier.border(1.dp, grey, CircleShape).padding(horizontal = 5.dp, vertical = 3.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    SketchBar(8, 8, grey, 4); Box(Modifier.size(width = 18.dp, height = 13.dp).clip(CircleShape).background(accent)); SketchBar(8, 8, grey, 4)
                }
            },
        ), buttonStyle(app.controlStyle)) { id -> update { it.copy(controlStyle = id) } }
        Divider()
        SketchRow(Icons.Rounded.SkipNext, "Beside play", "Skip a song, or jump 10 seconds", listOf(
            Sketch("skip", "Skip songs") { accent, grey ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.SkipPrevious, null, Modifier.size(16.dp), tint = accent)
                    Icon(Icons.Rounded.PlayArrow, null, Modifier.size(20.dp), tint = grey)
                    Icon(Icons.Rounded.SkipNext, null, Modifier.size(16.dp), tint = accent)
                }
            },
            Sketch("jump", "10 seconds") { accent, grey ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.Replay10, null, Modifier.size(16.dp), tint = accent)
                    Icon(Icons.Rounded.PlayArrow, null, Modifier.size(20.dp), tint = grey)
                    Icon(Icons.Rounded.Forward10, null, Modifier.size(16.dp), tint = accent)
                }
            },
        ), app.sideButtons) { id -> update { it.copy(sideButtons = id) } }
        Divider()
        SketchRow(Icons.Rounded.LinearScale, "Seek bar", "The line of the song's time", SeekStyle.entries.map { style ->
            Sketch(style.id, style.label) { accent, grey ->
                // The shape's sketch: a made-up song's loud and quiet parts.
                Box(Modifier.width(56.dp)) { ProgressLine(0.6f, true, accent, grey, style = style, heights = SketchShape) }
            }
        }, app.seekStyle) { id -> update { it.copy(seekStyle = id) } }
        Divider()
        SwitchRow("Immersive cover", "Fills the top of the player, edge to edge", app.immersiveCover, icon = Icons.Rounded.Fullscreen) { on -> update { it.copy(immersiveCover = on) } }
        Divider()
        // Where the files beside the songs are not seen (folderPicturesHidden), a music server's
        // moving covers are the only ones.
        SwitchRow("Moving covers", if (folderPicturesHidden) "From your music server, where it has them" else "cover.mp4, .webp, or .gif beside the songs", app.animatedCovers, icon = Icons.Rounded.Movie) { on -> update { it.copy(animatedCovers = on) } }
        // Depends on Moving covers: shown only while it is on, under it. Not on a TV (no mobile data).
        if (!isTv()) {
            DependentRow(app.animatedCovers) {
                SwitchRow("On mobile data", "Downloads moving covers without Wi-Fi.", app.movingCoversOnMobileData) { on -> update { it.copy(movingCoversOnMobileData = on) } }
            }
        }
        // Settings › Appearance › Player › Video glow (P4, the Windows words), on at the start;
        // only where this device shows videos. Kept in the app's own choices.
        if (fyi.nnx.needle.video.VideoClock.offered()) {
            Divider()
            val glow by VideoUi.glow.collectAsState()
            SwitchRow("Video glow", "The playing video, blurred, behind the player.", glow, icon = Icons.Rounded.BlurOn) { on -> VideoUi.setGlow(on) }
        }
        Divider()
        SwitchRow("Volume slider", "A slider under the buttons", app.volumeSlider, icon = Icons.Rounded.VolumeUp) { on ->
            update { it.copy(volumeSlider = on) }
        }
        Divider()
        SwitchRow("Song format", "Such as FLAC 24/48, under the seek bar", app.formatChip, icon = Icons.Rounded.HighQuality) { on ->
            update { it.copy(formatChip = on) }
        }
        Divider()
        SwitchRow("Swipe the cover to skip", "Left for next, right for back", app.swipeCover, icon = Icons.Rounded.Swipe) { on ->
            update { it.copy(swipeCover = on) }
        }
        Divider()
        // Kept on the phone (SwipeUpQueue), not in the core's settings: only the phones swipe.
        val swipeUp by SwipeUpQueue.on.collectAsState()
        SwitchRow("Swipe up for Up next", "Swipe down still closes the player", swipeUp, icon = Icons.Rounded.SwipeUp) { on -> SwipeUpQueue.set(on) }
        Divider()
        // One setting for both saved values (SETTINGS-STYLE.md, a dependent row): on is either;
        // "While the player shows" is keepScreenOnPlayer, "Only with lyrics" keepScreenOnLyrics
        // alone, as the two separate rows saved them, so no one's choice changes.
        val screenOn = app.keepScreenOnPlayer || app.keepScreenOnLyrics
        SwitchRow("Keep the screen on", if (!screenOn || app.keepScreenOnPlayer) "While the player shows" else "While the lyrics show", screenOn, icon = Icons.Rounded.LightMode) { on ->
            update { it.copy(keepScreenOnPlayer = on, keepScreenOnLyrics = false) }
        }
        DependentRow(screenOn) {
            Box(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp)) {
                Segments(listOf(true to "While the player shows", false to "Only with lyrics"), app.keepScreenOnPlayer || !screenOn) { whole ->
                    update { it.copy(keepScreenOnPlayer = whole, keepScreenOnLyrics = !whole) }
                }
            }
        }
    }
    Group("Backdrop") {
        SwitchRow(
            "Cover behind the player",
            if (Build.VERSION.SDK_INT < 31) "Its color (Android 12 blurs it)" else if (app.immersiveCover) "Blurred, behind lyrics and the queue" else "Blurred, behind the player",
            app.coverBackdrop,
            icon = Icons.Rounded.BlurOn,
        ) { on -> update { it.copy(coverBackdrop = on) } }
        Divider()
        SwitchRow("Moving cover", "The blurred cover turns slowly", app.movingBackdrop, icon = Icons.Rounded.Animation) { on -> update { it.copy(movingBackdrop = on) } }
        Divider()
        var blur by remember(app.backdropBlur) { mutableFloatStateOf(app.backdropBlur) }
        SliderRow("Softness", "${blur.toInt()}", blur, 20f..120f, summary = "How blurred the cover is", icon = Icons.Rounded.BlurLinear, onChange = { blur = it }, onDone = { update { it.copy(backdropBlur = blur) } })
        Divider()
        var grain by remember(app.grain) { mutableFloatStateOf(app.grain) }
        SliderRow(
            "Grain",
            if (grain < 0.05f) "None" else "${(grain * 100).toInt()}%",
            grain, 0f..1f,
            summary = "A fine film grain over the app",
            icon = Icons.Rounded.Grain,
            onChange = { grain = it },
            onDone = { update { it.copy(grain = if (grain < 0.05f) 0f else grain) } },
        )
        // The owner's comparison of the glass (GLASS-TRIAL.md): test builds only, no row in a
        // release build (there the true glass is always on, from Android 13).
        if (fyi.nnx.needle.BuildConfig.TEST_LOG) {
            Divider()
            val trueOn by TrueGlass.on.collectAsState()
            SwitchRow(
                "Glass trial",
                if (TrueGlass.full) "On: the new glass. Off: the glass of before" else "Needs Android 13: the glass of before here",
                trueOn,
                icon = Icons.Rounded.BlurOn,
            ) { on -> TrueGlass.set(on) }
        }
    }
    Group("Song lists") {
        SketchRow(Icons.Rounded.ViewHeadline, "Rows", "How close songs sit", listOf("compact" to "Compact", "comfortable" to "Comfortable", "spacious" to "Spacious").map { (id, label) ->
            Sketch(id, label) { accent, grey ->
                val gap = when (id) { "compact" -> 2.dp; "spacious" -> 7.dp; else -> 4.dp }
                Column(verticalArrangement = Arrangement.spacedBy(gap)) {
                    repeat(3) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            SketchBar(7, 7, accent); SketchBar(36, 4, grey)
                        }
                    }
                }
            }
        }, app.density) { id -> update { it.copy(density = id) } }
        Divider()
        SwitchRow("Mark where songs are from", "A small mark beside a song from a music server, Apple Music, or a plugin.", app.serverMark, icon = Icons.Rounded.Dns) { on -> update { it.copy(serverMark = on) } }
    }
    Group("Text and motion") {
        val fonts by NeedleApp.instance.more.collectAsState()
        FontRow(Icons.Rounded.Title, "Titles", "The font of page titles", TitleFonts, titleFontId(fonts.displayFont), { titleFamilyFor(it) }, bold = true) { id -> NeedleApp.instance.updateMore { it.copy(displayFont = id) } }
        Divider()
        FontRow(Icons.Rounded.TextFields, "Text", "The font of everything else", TextFonts, fonts.textFont, { textFamilyFor(it) }) { id -> NeedleApp.instance.updateMore { it.copy(textFont = id) } }
        Divider()
        var scale by remember(app.textScale) { mutableFloatStateOf(app.textScale) }
        SliderRow(
            "Text size",
            when {
                scale < 0.95f -> "Smaller"
                scale > 1.15f -> "Largest"
                scale > 1.05f -> "Larger"
                else -> "Usual"
            },
            scale, 0.85f..1.3f, steps = 8,
            summary = "Beside Android's own size",
            icon = Icons.Rounded.FormatSize,
            onChange = { scale = it },
            onDone = { update { it.copy(textScale = scale) } },
        )
        Divider()
        SwitchRow("Reduce motion", "No slides or movement. Short fades stay.", app.reduceMotion, icon = Icons.Rounded.MotionPhotosOff) { on -> update { it.copy(reduceMotion = on) } }
        Divider()
        SwitchRow("Vibration", "A light tap on play, pause, and long presses", app.haptics, icon = Icons.Rounded.Vibration) { on -> update { it.copy(haptics = on) } }
    }
    Group("Lyrics") {
        SwitchRow("Live lyrics", "The line playing is lit and in view", app.liveLyrics, icon = LyricsIcon) { on -> update { it.copy(liveLyrics = on) } }
        Divider()
        SwitchRow("Lyrics in the mini player", "Mid-bar on a tablet, under it on a phone", app.miniPlayerLyrics, icon = Icons.Rounded.Subtitles) { on -> update { it.copy(miniPlayerLyrics = on) } }
    }
}

/**
 * Artist pictures (a dependent row of the online lookups): every artist's photo, logo, and wide
 * picture found slowly in the background, on Wi-Fi only; its line says how far it is, and
 * Check all now looks for every artist at once.
 */
@Composable
private fun ArtistPicturesRow() {
    val more by NeedleApp.instance.more.collectAsState()
    var progress by remember { mutableStateOf<fyi.nnx.needle.core.PictureSweepProgress?>(null) }
    LaunchedEffect(more.artistPictures) {
        while (true) {
            progress = withContext(Dispatchers.IO) { runCatching { core.pictureSweepProgress() }.getOrNull() }
            kotlinx.coroutines.delay(2000)
        }
    }
    val p = progress
    val line = when {
        !more.artistPictures -> "Finds every artist's picture, slowly, on Wi-Fi"
        p == null || p.total == 0u -> "Finds every artist's picture, slowly, on Wi-Fi"
        p.done >= p.total -> "All ${p.total} artists looked for"
        !p.allowed && more.fewerLookupsOnMetered -> "${p.done} of ${p.total} artists · waiting for Wi-Fi"
        !p.allowed -> "${p.done} of ${p.total} artists · waiting"
        else -> "${p.done} of ${p.total} artists"
    }
    DependentRow {
        Column {
            SwitchRow("Artist pictures", line, more.artistPictures, icon = Icons.Rounded.Face) { on ->
                NeedleApp.instance.updateMore { it.copy(artistPictures = on) }
                NeedleApp.instance.artistPicturesAllowed()
            }
            Reveal(more.artistPictures && (p == null || p.done < p.total)) {
                TextButton(
                    onClick = {
                        background { core.checkAllArtistPictures() }
                        showMessage("Looking for every artist's pictures")
                    },
                    modifier = Modifier.padding(start = 60.dp, bottom = 6.dp),
                ) { Text("Check all now") }
            }
            Reveal(more.artistPictures) {
                SwitchRow("Fewer lookups on mobile data", "The search for pictures waits for Wi-Fi on mobile data or a hotspot", more.fewerLookupsOnMetered, icon = Icons.Rounded.DataSaverOn) { on ->
                    NeedleApp.instance.updateMore { it.copy(fewerLookupsOnMetered = on) }
                    NeedleApp.instance.artistPicturesAllowed()
                }
            }
        }
    }
}

/**
 * A font to choose (Titles, Text): closed, the font in use; open, every font Needle carries,
 * each name in its own font, and a font file on this phone (.ttf or .otf).
 */
@Composable
private fun FontRow(
    icon: ImageVector,
    title: String,
    summary: String,
    fonts: List<Pair<String, String>>,
    current: String,
    family: (String) -> androidx.compose.ui.text.font.FontFamily,
    bold: Boolean = false,
    onChange: (String) -> Unit,
) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val own = current.takeIf { it.startsWith("own:") }
    val ownName = own?.substringAfterLast('/')?.substringBeforeLast('.')
    val name = fonts.firstOrNull { it.first == current }?.second ?: ownName ?: fonts.first().second
    val pick = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
        pickedFile(context, uri, { temp -> keepFont(context, uri, temp) }) { kept -> onChange("own:$kept") }
    }
    ExpandRow(icon, title, summary, value = name) { close ->
        val weight = if (bold) FontWeight.Bold else FontWeight.Normal
        fonts.forEach { (id, label) ->
            FontChoice(label, family(id), weight, id == current) { onChange(id); close() }
        }
        if (own != null) FontChoice(ownName.orEmpty(), family(own), weight, true) {}
        TextButton(onClick = { pick.launchTypes("font/ttf", "font/otf", "font/sfnt", "application/x-font-ttf", "application/x-font-otf", "application/octet-stream") }) {
            Text("A font on this phone…")
        }
    }
}

private fun androidx.activity.compose.ManagedActivityResultLauncher<Array<String>, android.net.Uri?>.launchTypes(vararg types: String) = launch(arrayOf(*types))

/** One font in a [FontRow]: its name in itself, and a check when it is the one in use. */
@Composable
internal fun FontChoice(label: String, family: androidx.compose.ui.text.font.FontFamily, weight: FontWeight, chosen: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(RowShape).selectable(chosen, role = Role.RadioButton, onClick = onClick).padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = MaterialTheme.typography.titleMedium.copy(fontFamily = family, fontWeight = weight), modifier = Modifier.weight(1f))
        if (chosen) Icon(Icons.Rounded.Check, contentDescription = "Chosen", tint = MaterialTheme.colorScheme.primary)
    }
}

/**
 * Keeps a chosen font file in Needle's own files, under its own name, after checking Android
 * can read it as a font. Returns where it is kept.
 */
internal fun keepFont(context: android.content.Context, uri: android.net.Uri?, temp: String): String {
    val shown = uri?.let { u ->
        context.contentResolver.query(u, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        }
    } ?: "font.ttf"
    val safe = shown.replace(Regex("[^A-Za-z0-9 ._-]"), "_").let { if (it.lowercase().endsWith(".otf") || it.lowercase().endsWith(".ttf")) it else "$it.ttf" }
    runCatching { android.graphics.Typeface.createFromFile(temp) }.getOrNull()?.takeIf { it != android.graphics.Typeface.DEFAULT }
        ?: error("That file is not a font Android can read")
    val dir = java.io.File(context.filesDir, "fonts").apply { mkdirs() }
    val kept = java.io.File(dir, safe)
    java.io.File(temp).copyTo(kept, overwrite = true)
    return kept.absolutePath
}

/** A made-up song's shape, for the Shape seek bar's sketch. */
private val SketchShape = listOf(0.3f, 0.5f, 0.4f, 0.7f, 0.9f, 0.6f, 0.8f, 1f, 0.7f, 0.5f, 0.8f, 0.6f, 0.4f, 0.3f)

/** A sketch of the main buttons: a grey skip at each side of [play] (the part that changes). */
@Composable
private fun ButtonsSketch(grey: Color, gap: Int = 4, play: @Composable () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(gap.dp)) {
        SketchBar(10, 10, grey, 5)
        play()
        SketchBar(10, 10, grey, 5)
    }
}

/** A tiny player for a sketch: grey lines of words, and [cover] (the part that changes). */
@Composable
private fun PlayerSketch(grey: Color, cover: @Composable () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        cover()
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            SketchBar(26, 4, grey)
            SketchBar(18, 4, grey)
            SketchBar(30, 3, grey)
        }
    }
}

// ---------- Scrobbling

@Composable
private fun ScrobblingSettings() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var accounts by remember { mutableStateOf<Accounts?>(null) }
    var message by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var waitingForBrowser by remember { mutableStateOf(false) }
    var connectingLastfm by remember { mutableStateOf(false) }
    var connectingLb by remember { mutableStateOf(false) }
    var refresh by remember { mutableIntStateOf(0) }
    LaunchedEffect(refresh) { accounts = withContext(Dispatchers.IO) { core.accounts() } }
    fun run(work: () -> String?) {
        busy = true
        scope.launch {
            message = withContext(Dispatchers.IO) { runCatching { work() }.fold({ it }, { it.message }) }
            busy = false
            refresh++
        }
    }
    val a = accounts ?: return
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    LaunchedEffect(Unit) { playback = withContext(Dispatchers.IO) { runCatching { core.playbackSettings() }.getOrNull() } }
    var key by remember { mutableStateOf("") }
    var secret by remember { mutableStateOf("") }
    // A TV has no browser to allow Needle in: Last.fm's page shows as a QR code, for a phone.
    val tv = isTv()
    var qrPage by remember { mutableStateOf<String?>(null) }
    // Last.fm's page, where Needle is allowed: opened at once with Needle's own key, else after
    // the key and secret of the person's own API account are in. On a TV, or with no browser,
    // it shows as a QR code to open on a phone.
    fun openLastfm() {
        run {
            val url = core.lastfmBegin(key, secret)
            val opened = !tv && runCatching {
                context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }.isSuccess
            qrPage = if (opened) null else url
            waitingForBrowser = true
            null
        }
    }
    // With the QR code up, Needle asks Last.fm every few seconds whether it was allowed, so the
    // remote has nothing more to press (for 10 minutes; then "I allowed it" still works).
    LaunchedEffect(qrPage) {
        val page = qrPage ?: return@LaunchedEffect
        repeat(200) {
            kotlinx.coroutines.delay(3000)
            if (qrPage != page) return@LaunchedEffect
            val user = withContext(Dispatchers.IO) { runCatching { core.lastfmComplete() }.getOrNull() } ?: return@repeat
            // A new code made while it asked: that one's own check goes on.
            if (qrPage != page) return@LaunchedEffect
            qrPage = null
            waitingForBrowser = false
            connectingLastfm = false
            message = if (user.isBlank()) "Signed in to Last.fm." else "Signed in as $user."
            refresh++
            return@LaunchedEffect
        }
    }

    Group("Services", footer = "Songs count once played past half, or four minutes.") {
        if (a.lastfmUser != null) {
            SwitchRow("Last.fm", if (a.lastfmUser!!.isBlank()) "Signed in" else "Signed in as ${a.lastfmUser}", a.lastfmOn, icon = Icons.Rounded.MusicNote) { on ->
                run { core.setScrobbling(on, null); null }
            }
            TextButton(onClick = { run { core.signOut("lastfm"); "Signed out of Last.fm." } }, modifier = Modifier.padding(start = 56.dp, bottom = 4.dp)) { Text("Sign out of Last.fm") }
            ScrobbleProblems("lastfm", refresh)
        } else {
            SettingRow(Icons.Rounded.MusicNote, "Last.fm", if (waitingForBrowser) "Waiting for Last.fm" else "Not connected") {
                if (connectingLastfm || waitingForBrowser) {
                    TextButton(onClick = {
                        connectingLastfm = false; waitingForBrowser = false; qrPage = null
                        // A check still under way then saves nothing.
                        runCatching { core.lastfmStopWaiting() }
                    }) { Text("Cancel") }
                } else {
                    FilledTonalButton(enabled = !busy, onClick = {
                        // With Needle's own key there is nothing to fill in: straight to Last.fm.
                        if (a.lastfmKeyBuiltIn) openLastfm() else connectingLastfm = true
                    }) { Text("Connect") }
                }
            }
            Reveal(waitingForBrowser || connectingLastfm) {
                Column(Modifier.fillMaxWidth().padding(start = 68.dp, end = 16.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    if (waitingForBrowser) {
                        val page = qrPage
                        if (page != null) {
                            Text("Scan this with your phone's camera, sign in, and allow Needle. Needle signs in here by itself.", style = MaterialTheme.typography.bodyMedium)
                            QrCode(page, Modifier.size(220.dp))
                        } else {
                            Text("Allow Needle on the Last.fm page, then come back here.", style = MaterialTheme.typography.bodyMedium)
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(enabled = !busy, onClick = {
                                run {
                                    val user = core.lastfmComplete()
                                    waitingForBrowser = false
                                    connectingLastfm = false
                                    qrPage = null
                                    if (user.isBlank()) "Signed in to Last.fm." else "Signed in as $user."
                                }
                            }) { Text("I allowed it") }
                            // The page was closed, or the key was wrong: ask for a new page.
                            TextButton(enabled = !busy, onClick = { waitingForBrowser = false; qrPage = null; if (a.lastfmKeyBuiltIn) openLastfm() }) { Text(if (qrPage != null) "New code" else "Open the page again") }
                        }
                    } else {
                        Text("This build needs your own Last.fm API account, from last.fm/api.", style = MaterialTheme.typography.bodyMedium)
                        OutlinedTextField(key, { key = it }, label = { Text("API key") }, singleLine = true, modifier = Modifier.remoteEscape().fillMaxWidth())
                        OutlinedTextField(secret, { secret = it }, label = { Text("Shared secret") }, singleLine = true, visualTransformation = PasswordVisualTransformation(), modifier = Modifier.remoteEscape().fillMaxWidth())
                        Button(enabled = !busy && key.isNotBlank() && secret.isNotBlank(), onClick = { openLastfm() }) { Text("Sign in with Last.fm") }
                    }
                }
            }
        }
        Divider()
        if (a.listenbrainzUser != null) {
            SwitchRow("ListenBrainz", if (a.listenbrainzUser!!.isBlank()) "Signed in" else "Signed in as ${a.listenbrainzUser}", a.listenbrainzOn, icon = Icons.Rounded.Headphones) { on ->
                run { core.setScrobbling(null, on); null }
            }
            TextButton(onClick = { run { core.signOut("listenbrainz"); "Signed out of ListenBrainz." } }, modifier = Modifier.padding(start = 56.dp, bottom = 4.dp)) { Text("Sign out of ListenBrainz") }
            ScrobbleProblems("listenbrainz", refresh)
        } else {
            SettingRow(Icons.Rounded.Headphones, "ListenBrainz", "Not connected") {
                if (connectingLb) TextButton(onClick = { connectingLb = false }) { Text("Cancel") }
                else FilledTonalButton(enabled = !busy, onClick = { connectingLb = true }) { Text("Connect") }
            }
            Reveal(connectingLb) {
                var token by remember { mutableStateOf("") }
                Column(Modifier.fillMaxWidth().padding(start = 68.dp, end = 16.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    OutlinedTextField(
                        token, { token = it }, label = { Text("User token") }, singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        supportingText = { Text("On listenbrainz.org, under Settings.") },
                        modifier = Modifier.remoteEscape().fillMaxWidth(),
                    )
                    Button(enabled = !busy && token.isNotBlank(), onClick = {
                        run {
                            val user = core.listenbrainzSignIn(token.trim())
                            connectingLb = false
                            if (user.isBlank()) "Signed in to ListenBrainz." else "Signed in as $user."
                        }
                    }) { Text("Sign in") }
                }
            }
        }
    }
    playback?.let { p ->
        Group("Names") {
            SwitchRow("Fix artist names", "Apple Music's spelling, such as KiiiKiii", p.scrobbleCorrections, icon = Icons.Rounded.Edit) { on ->
                val next = p.copy(scrobbleCorrections = on)
                playback = next
                background { core.setPlaybackSettings(next) }
            }
        }
    }
    if (a.waiting > 0u) {
        Text(
            "${count(a.waiting.toInt(), "listen")} waiting to be sent.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 4.dp),
        )
    }
    (message ?: a.problem)?.let {
        Text(it, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
    }
}

// ---------- Discord

@Composable
private fun DiscordSettingsPage() {
    val context = LocalContext.current
    var settings by remember { mutableStateOf<DiscordSettings?>(null) }
    LaunchedEffect(Unit) { settings = withContext(Dispatchers.IO) { runCatching { core.discordSettings() }.getOrNull() } }
    val s = settings ?: return
    val installed = remember { Discord.installed(context) }
    fun save(next: DiscordSettings) {
        settings = next
        background {
            core.setDiscordSettings(next)
            // Discord may have come onto the phone since Needle started.
            if (next.on && Discord.installed(context)) core.startDiscord()
        }
    }
    Group {
        SwitchRow(
            "Show on Discord",
            if (installed) "What you play, on your profile" else "Discord is not on this phone",
            s.on,
            icon = Icons.Rounded.Forum,
        ) { save(s.copy(on = it)) }
        Divider()
        ExpandRow(Icons.Rounded.Info, "How it works", "Nothing to sign in to") {
            MoreText("Your profile shows what plays and a time bar, through the Discord app on this phone. Needle talks only to the Discord app.")
            MoreText("Discord can only show pictures from the web, so Needle finds the cover in Apple's iTunes catalog by artist and song name. Your files never leave this phone. Without a picture, Discord hides the third line.")
        }
    }
    if (!s.on) return
    fun <T> label(options: List<Pair<T, String>>, current: T) = options.firstOrNull { it.first == current }?.second
    Group("The card") {
        val titles = listOf("song" to "Song", "artist" to "Artist", "needle" to "Needle")
        ExpandRow(Icons.Rounded.Title, "Listening to …", "The card's heading", label(titles, s.title)) { Segments(titles, s.title) { save(s.copy(title = it)) } }
        Divider()
        val tops = listOf("artist" to "Artist", "song" to "Song", "album" to "Album")
        ExpandRow(Icons.Rounded.LooksOne, "First line", null, label(tops, s.top)) { Segments(tops, s.top) { save(s.copy(top = it)) } }
        Divider()
        val middles = listOf("song" to "Song", "artist" to "Artist", "album" to "Album", "none" to "None")
        ExpandRow(Icons.Rounded.LooksTwo, "Second line", null, label(middles, s.middle)) { Segments(middles, s.middle) { save(s.copy(middle = it)) } }
        Divider()
        val bottoms = listOf("album" to "Album", "song" to "Song", "artist" to "Artist", "none" to "None")
        ExpandRow(Icons.Rounded.Looks3, "Third line", null, label(bottoms, s.bottom)) { Segments(bottoms, s.bottom) { save(s.copy(bottom = it)) } }
    }
    Group("Picture") {
        SwitchRow("Look up covers", "From Apple's iTunes catalog, by name", s.covers, icon = Icons.Rounded.Image) { save(s.copy(covers = it)) }
        Divider()
        SwitchRow("Show the Needle logo", "A badge on the cover", s.logo, icon = Icons.Rounded.Verified) { save(s.copy(logo = it)) }
    }
    Group("When nothing plays") {
        SwitchRow("Show while paused", "The song stays, marked Paused", s.paused, icon = Icons.Rounded.Pause) { save(s.copy(paused = it)) }
        Divider()
        val idle = listOf(5u to "5 min", 10u to "10 min", 30u to "30 min", 60u to "1 h", 0u to "Never")
        ExpandRow(Icons.Rounded.Timer, "Clear after", "Then the status goes, until you play", label(idle, s.idleMinutes)) {
            Segments(idle, s.idleMinutes) { save(s.copy(idleMinutes = it)) }
        }
    }
}

// ---------- About

/**
 * The log file being written, to Android's share sheet (an email, a chat, Files): copied where
 * the share sheet may read it first, as lyric cards are.
 */
private fun shareLog(context: Context) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        val file = withContext(Dispatchers.IO) {
            runCatching {
                val log = File(core.logFile())
                File(context.cacheDir, "logs").apply { mkdirs() }.resolve(log.name.ifBlank { "needle.log" }).also { log.copyTo(it, overwrite = true) }
            }.getOrNull()
        } ?: return@launch showMessage("There is no log yet")
        val uri = androidx.core.content.FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        val send = Intent(Intent.ACTION_SEND)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_STREAM, uri)
            .putExtra(Intent.EXTRA_SUBJECT, "Needle log")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        tryOpen("app to share with") {
            context.startActivity(Intent.createChooser(send, "Share the log file").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}

@Composable
private fun AboutPage(open: (Route) -> Unit) {
    val context = LocalContext.current
    fun visit(url: String) = tryOpen("web browser") { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() ?: "" }
    Group {
        SettingRow(Icons.Rounded.Info, "Needle for Android", "Version $version · no account, no ads, no tracking")
    }
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    LaunchedEffect(Unit) { playback = withContext(Dispatchers.IO) { runCatching { core.playbackSettings() }.getOrNull() } }
    // The Play build has no update part: Google Play updates Needle. Nor has Needle M3E (TV).
    if (!fyi.nnx.needle.BuildConfig.PLAY && !fyi.nnx.needle.BuildConfig.M3E) Group("Updates") {
        UpdatesRow()
        playback?.let { p ->
            Divider()
            SwitchRow("Check once a day", "Asks needle.nnx.fyi for a newer version", p.checkUpdates, icon = Icons.Rounded.Update) { on ->
                val next = p.copy(checkUpdates = on)
                playback = next
                background { core.setPlaybackSettings(next) }
            }
        }
    }
    Group("Privacy and help") {
        var crashes by remember { mutableStateOf(core.crashReports()) }
        SwitchRow("Send crash reports", "Without file paths or names", crashes, icon = Icons.Rounded.BugReport) { on ->
            crashes = on
            background { core.setCrashReports(on) }
        }
        Divider()
        // As the Mac's Settings › Your data: the log to share, and a report to paste in an email.
        SettingRow(
            Icons.Rounded.Description, "Log file", "What Needle does and any errors, kept on this phone",
            Modifier.clickable(role = androidx.compose.ui.semantics.Role.Button) { shareLog(context) },
        ) { Icon(Icons.Rounded.Share, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant) }
        Divider()
        SettingRow(
            Icons.Rounded.ContentCopy, "Copy error report", "Without file paths or your name",
            Modifier.clickable(role = androidx.compose.ui.semantics.Role.Button) {
                NeedleApp.instance.scope.launch(Dispatchers.Main) {
                    val report = withContext(Dispatchers.IO) { runCatching { core.errorReport() }.getOrNull() }
                    if (report == null) return@launch showMessage("Could not make an error report")
                    context.getSystemService(android.content.ClipboardManager::class.java)
                        ?.setPrimaryClip(android.content.ClipData.newPlainText("Needle error report", report))
                    showMessage("Copied an error report, without file paths or your name. Paste it in an email to dot@nnx.fyi.")
                }
            },
        )
    }
    Group {
        LinkRow("Website", "needle.nnx.fyi", Icons.Rounded.Language) { visit("https://needle.nnx.fyi") }
        Divider()
        LinkRow("Privacy", "What Needle sends, and when", Icons.Rounded.Shield) { open(Route.Document(Doc.Privacy)) }
        Divider()
        LinkRow("Help", "Questions and answers", Icons.AutoMirrored.Rounded.HelpOutline) { open(Route.Document(Doc.Help)) }
        Divider()
        LinkRow("Welcome guide", "See it again", Icons.Rounded.WavingHand) { Ui.welcome.value = true }
    }
}

private val BandKinds = listOf("peak" to "Peak", "lowshelf" to "Low shelf", "highshelf" to "High shelf", "lowpass" to "Low pass", "highpass" to "High pass", "notch" to "Notch")

/** The parametric equalizer: bands of any kind, each with its frequency, gain, and width. */
@Composable
private fun ParametricBands(bands: List<fyi.nnx.needle.core.EqBand>, onChange: (List<fyi.nnx.needle.core.EqBand>) -> Unit) {
    var live by remember(bands) { mutableStateOf(bands) }
    fun set(i: Int, band: fyi.nnx.needle.core.EqBand, done: Boolean) {
        live = live.toMutableList().also { it[i] = band }
        if (done) onChange(live)
    }
    Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        live.forEachIndexed { i, band ->
            Column(
                // Plain rows, a soft line between them (DESIGN.md: nothing is filled).
                Modifier.fillMaxWidth().then(if (i < live.lastIndex) Modifier.softLine() else Modifier).padding(vertical = 8.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    var open by remember { mutableStateOf(false) }
                    Box {
                        TextButton(onClick = { open = true }) { Text(BandKinds.firstOrNull { it.first == band.kind }?.second ?: band.kind) }
                        GlassMenu(open, { open = false }) {
                            BandKinds.forEach { (kind, label) ->
                                DropdownMenuItem(text = { Text(label) }, onClick = { open = false; set(i, band.copy(kind = kind), true) })
                            }
                        }
                    }
                    Text(
                        "${if (band.frequency >= 1000) "%.1f kHz".format(band.frequency / 1000) else "${band.frequency.toInt()} Hz"} · %+.1f dB · Q %.2f".format(band.gain, band.q),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.weight(1f),
                    )
                    Switch(band.on, { set(i, band.copy(on = it), true) }, Modifier.named("Band ${i + 1}"))
                    IconButton(onClick = { onChange(live.filterIndexed { j, _ -> j != i }) }) {
                        Icon(Icons.Rounded.Delete, contentDescription = "Remove band ${i + 1}", tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                // Frequency on a log scale, as ears hear it.
                Text("Frequency", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Slider(
                    kotlin.math.log10(band.frequency.coerceIn(20f, 20000f)),
                    { set(i, band.copy(frequency = Math.pow(10.0, it.toDouble()).toFloat()), false) },
                    valueRange = kotlin.math.log10(20f)..kotlin.math.log10(20000f),
                    onValueChangeFinished = { onChange(live) },
                    modifier = Modifier.named("Band ${i + 1} frequency", "${band.frequency.toInt()} Hz"),
                )
                if (band.kind in listOf("peak", "lowshelf", "highshelf")) {
                    Text("Gain", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Slider(band.gain, { set(i, band.copy(gain = it), false) }, valueRange = -12f..12f, onValueChangeFinished = { onChange(live) }, modifier = Modifier.named("Band ${i + 1} gain", "%+.1f dB".format(band.gain)))
                }
                Text("Width (Q)", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Slider(band.q, { set(i, band.copy(q = it), false) }, valueRange = 0.2f..6f, onValueChangeFinished = { onChange(live) }, modifier = Modifier.named("Band ${i + 1} width", "%.1f".format(band.q)))
            }
        }
        if (live.size < 20) TextButton(onClick = {
            onChange(live + fyi.nnx.needle.core.EqBand(kind = "peak", frequency = 1000f, gain = 0f, q = 1f, on = true))
        }) { Text("Add a band") }
    }
}

/**
 * fanart.tv's key, for artists' logos and wide pictures: Needle has one of its own, and a key of
 * the person's own (saved in Needle's private storage) is used instead when set. A row that
 * opens, showing whose key is used.
 */
@Composable
private fun FanartKeyRow() {
    var own by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(Unit) { own = withContext(Dispatchers.IO) { runCatching { core.hasOwnFanartKey() }.getOrDefault(false) } }
    var key by remember { mutableStateOf("") }
    ExpandRow(Icons.Rounded.Key, "Your own fanart.tv key", "Not needed: Needle has its own", if (own == true) "Yours" else "Needle's") {
        if (own == true) {
            MoreText("Saved. Needle uses it for artists' pictures and logos.")
            TextButton(onClick = {
                own = false
                background { core.setFanartKey("") }
            }) { Text("Remove your key") }
        } else if (own == false) {
            MoreText("A key of yours comes from fanart.tv, under your account.")
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    key, { key = it },
                    label = { Text("fanart.tv key") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.remoteEscape().weight(1f),
                )
                TextButton(enabled = key.isNotBlank(), onClick = {
                    val saved = key.trim()
                    key = ""
                    own = true
                    background { core.setFanartKey(saved) }
                }) { Text("Save") }
            }
        }
    }
}

/**
 * Why listens did not reach a service, when some did not: each reason with how many listens it
 * holds back (one reason for every listen, such as a refused sign-in, is not the same as a few the
 * network dropped), then the latest listens held back. Hidden when nothing went wrong.
 */
@Composable
private fun ScrobbleProblems(service: String, refresh: Int) {
    // A failure is told in the page's one message, not as a quiet nothing.
    val json by rememberLoaded(service, refresh, cache = false) { org.json.JSONObject(scrobbleProblemsJson(service)) }
    var open by remember { mutableStateOf(false) }
    val reasons = json?.optJSONArray("reasons") ?: return
    if (reasons.length() == 0) return
    val recent = json?.optJSONArray("recent")
    fun whenText(seconds: Long) = if (seconds <= 0) "some time ago" else
        android.text.format.DateUtils.getRelativeTimeSpanString(seconds * 1000, System.currentTimeMillis(), android.text.format.DateUtils.MINUTE_IN_MILLIS).toString()
    Column(Modifier.fillMaxWidth().padding(start = 56.dp, end = 16.dp, bottom = 8.dp)) {
        TextButton(onClick = { open = !open }) { Text(if (open) "Hide why listens were not sent" else "Why some listens were not sent") }
        Reveal(open) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (i in 0 until reasons.length()) {
                    val r = reasons.getJSONObject(i)
                    val n = r.optInt("listens")
                    Column {
                        Text(r.optString("error"), style = MaterialTheme.typography.bodyMedium)
                        Text(
                            "${count(n, "listen")} · ${if (r.optBoolean("failed")) "refused for good" else "will be tried again"} · last ${whenText(r.optLong("latest"))}",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                if (recent != null && recent.length() > 0) {
                    Text("Latest", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(top = 4.dp))
                    for (i in 0 until recent.length()) {
                        val item = recent.getJSONObject(i)
                        val title = item.optString("title")
                        Column {
                            Text(if (title.isEmpty()) "A song no longer in your library" else "$title — ${item.optString("artist")}", style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                            Text(
                                "${whenText(item.optLong("played"))} · ${if (item.optBoolean("failed")) "refused" else count(item.optInt("attempts"), "attempt") + " so far"} · ${item.optString("error")}",
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2,
                            )
                        }
                    }
                }
            }
        }
    }
}

/** A QR code of [text] (a sign-in page to open on a phone), dark on white with a quiet edge. */
@Composable
fun QrCode(text: String, modifier: Modifier = Modifier) {
    val code = remember(text) { runCatching { core.qrCode(text) }.getOrNull() } ?: return
    androidx.compose.foundation.Canvas(modifier.clip(RoundedCornerShape(12.dp)).background(Color.White)) {
        val n = code.width.toInt()
        // Four squares of white around it, as readers expect.
        val cell = size.minDimension / (n + 8)
        val start = (size.minDimension - cell * n) / 2
        for (y in 0 until n) for (x in 0 until n) {
            if (code.dark[y * n + x]) {
                drawRect(Color.Black, androidx.compose.ui.geometry.Offset(start + x * cell, start + y * cell), androidx.compose.ui.geometry.Size(cell + 0.5f, cell + 0.5f))
            }
        }
    }
}
