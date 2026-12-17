package fyi.nnx.needle.m3e.settings

import fyi.nnx.needle.m3e.player.LocalPlayerUi
import fyi.nnx.needle.m3e.player.Look
import androidx.compose.material.icons.rounded.BlurLinear
import androidx.compose.material.icons.rounded.Grain
import androidx.compose.material.icons.rounded.Animation
import fyi.nnx.needle.m3e.kit.SettingsGroupScope
import fyi.nnx.needle.m3e.MaterialFonts
import fyi.nnx.needle.ui.TitleFonts
import fyi.nnx.needle.ui.TextFonts
import fyi.nnx.needle.ui.keepFont
import fyi.nnx.needle.ui.FontChoice
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.material.icons.rounded.Title
import androidx.compose.material.icons.rounded.TextFields
import androidx.compose.material3.TextButton
import fyi.nnx.needle.m3e.player.PlayerStyle
import fyi.nnx.needle.m3e.player.PlayStyle
import fyi.nnx.needle.m3e.player.CoverStyle
import fyi.nnx.needle.ui.SeekStyle
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.PlayArrow
import fyi.nnx.needle.ui.PlayerButtonsEditor
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.BlurOn
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ColorLens
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.FileOpen
import androidx.compose.material.icons.rounded.FormatSize
import androidx.compose.material.icons.rounded.HighQuality
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.LightMode
import androidx.compose.material.icons.rounded.MotionPhotosOff
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SmartDisplay
import androidx.compose.material.icons.rounded.Subtitles
import androidx.compose.material.icons.rounded.Swipe
import androidx.compose.material.icons.rounded.SwipeUp
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Vibration
import androidx.compose.material.icons.rounded.ViewHeadline
import androidx.compose.material.icons.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Wallpaper
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.FadingChipRow
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.M3FilterChip
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.ui.MainRowPlayerButtons
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.SwipeUpQueue
import fyi.nnx.needle.ui.VideoUi
import fyi.nnx.needle.ui.chosenButtons
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.folderPicturesHidden
import fyi.nnx.needle.ui.isTv
import fyi.nnx.needle.ui.pickedFile
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.tryOpen

/**
 * Settings › Appearance (drawing pages-real "Settings › Appearance"): the theme as one connected
 * group, the accent, colour, the player, song lists, text and motion, lyrics.
 *
 * Material has its own visual preferences. Playback and library settings remain shared.
 */
@Composable
internal fun AppearancePage(padding: PaddingValues) {
    val app by NeedleApp.instance.app.collectAsState()
    val more by NeedleApp.instance.more.collectAsState()
    val update = NeedleApp.instance::updateApp
    val nav = LocalNav.current
    val player = LocalPlayerUi.current
    val context = LocalContext.current
    val themeVersion by NeedleApp.instance.themeVersion.collectAsState()
    var themes by remember(themeVersion) { mutableStateOf(runCatching { core.themes() }.getOrDefault(emptyList())) }
    val importTheme = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        pickedFile(context, uri, { core.importTheme(it) }) { name ->
            themes = core.themes()
            NeedleApp.instance.themeVersion.value++
            showMessage("Added $name")
        }
    }
    val tv = isTv()
    val glow by VideoUi.glow.collectAsState()
    val swipeUp by SwipeUpQueue.on.collectAsState()
    val ownTheme = app.theme !in listOf("night", "midnight", "day", "light")
    SettingsList(padding) {
        item {
            SettingsGroup("Style") {
                row {
                    ConnectedGroup(listOf("Glass", "Material"), 1, { index ->
                        if (index == 0) update { it.copy(uiStyle = "glass") }
                    })
                }
            }
        }
        item {
            // Today's three looks, then your own themes (no "Auto": M3E.md "Decisions").
            val builtIn = listOf("day" to "Day", "night" to "Night", "midnight" to "Midnight")
            val current = when (app.theme) {
                "day", "light" -> 0
                "night" -> 1
                "midnight" -> 2
                else -> -1
            }
            SettingsGroup("Theme") {
                row {
                    Column(Modifier.padding(bottom = 6.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        ConnectedGroup(builtIn.map { it.second }, current, { i -> update { it.copy(theme = builtIn[i].first) } })
                        if (themes.isNotEmpty()) FadingChipRow(contentPadding = PaddingValues(0.dp)) {
                            themes.forEach { t -> M3FilterChip(t.name, t.id == app.theme, { update { it.copy(theme = t.id) } }) }
                        }
                    }
                }
            }
            SettingsGroup(null) {
                linkRow(Icons.Rounded.Add, "New theme", "Your own colours") { nav.open(Route.ThemeEditor(null)) }
                linkRow(Icons.Rounded.FileOpen, "Add a theme file", "From the desktop or needle.nnx.fyi/themes") { tryOpen("file picker") { importTheme.launch(arrayOf("*/*")) } }
                themes.firstOrNull { it.id == app.theme }?.let { t ->
                    linkRow(Icons.Rounded.Edit, "Edit this theme", t.name) { nav.open(Route.ThemeEditor(app.theme)) }
                }
            }
        }
        item {
            SettingsGroup("Accent") {
                row { shapes ->
                    SegmentedListItem(
                        shapes = shapes,
                        enabled = !ownTheme,
                        leadingContent = { SettingsIcon(Icons.Rounded.Palette) },
                        supportingContent = {
                            Column {
                                Text(
                                    when {
                                        ownTheme -> "Set by your theme. Choose Day, Night, or Midnight to pick one"
                                        app.accentColor.isNotBlank() || app.wallpaperColors -> "Used for controls throughout the app, even over artwork"
                                        else -> "Automatic follows artwork and uses gold when there is no cover"
                                    },
                                )
                                Spacer(Modifier.height(8.dp))
                                Swatches(app.accentColor, app.wallpaperColors, enabled = !ownTheme) { accent, wallpaper ->
                                    update { it.copy(accentColor = accent, wallpaperColors = wallpaper) }
                                }
                            }
                        },
                        colors = rowColors(),
                    ) { Text("Accent") }
                }
            }
        }
        item {
            SettingsGroup(if (ownTheme) "Colour · set by your theme" else "Colour") {
                switchRow(Icons.Rounded.ColorLens, "Colours from covers", "Pages, player and tools", app.coverColors, enabled = !ownTheme) { on -> update { it.copy(coverColors = on) } }
                switchRow(Icons.Rounded.AutoAwesome, "Colours from the music", "Use the playing song’s colours across all pages", app.ambientColors, enabled = !ownTheme) { on -> update { it.copy(ambientColors = on) } }
                switchRow(Icons.Rounded.SmartDisplay, "Mini player in the song's colour", "Otherwise it matches the page", app.miniPlayerColored, enabled = !ownTheme) { on -> update { it.copy(miniPlayerColored = on) } }
            }
        }
        item {
            SettingsGroup("Player") {
                val buttons = chosenButtons(more.playerButtons)
                expandRow(Icons.Rounded.Tune, "Player buttons", "The main row, the tools bar, and the heart", count(buttons.count { it in MainRowPlayerButtons }, "button")) {
                    PlayerButtonsEditor(
                        buttons = buttons,
                        save = { order -> NeedleApp.instance.updateMore { it.copy(playerButtons = order) } },
                        tools = more.playerTools,
                        saveTools = { order -> NeedleApp.instance.updateMore { it.copy(playerTools = order) } },
                        heart = more.playerHeart,
                        saveHeart = { on -> NeedleApp.instance.updateMore { it.copy(playerHeart = on) } },
                        material = true,
                    )
                }
                // The look the player starts in (M3E.md "Decisions"); an older "shape" is Square.
                val looks = listOf("cover" to "Cover", "record" to "Record", "lyrics" to "Lyrics", "visualizer" to "Visual")
                choiceRow(Icons.Rounded.Album, "Player view", "Also changes when you switch views in the player",
                    looks.map { it.second }, looks.indexOfFirst { it.first == more.bigLook }.coerceAtLeast(0)) { i ->
                    val look = Look.of(looks[i].first)
                    player.pick(look, NeedleApp.instance.playback.value?.current)
                }
                choiceRow(Icons.Rounded.Album, "Cover shape", "Player, mini player and playing track thumbnails",
                    CoverStyle.entries.map { it.label }, PlayerStyle.cover.ordinal) { PlayerStyle.choose(CoverStyle.entries[it]) }
                choiceRow(Icons.Rounded.PlayArrow, "Play button", "Main and mini player controls",
                    PlayStyle.entries.map { it.label }, PlayerStyle.play.ordinal) { PlayerStyle.choose(PlayStyle.entries[it]) }
                choiceRow(Icons.Rounded.GraphicEq, "Seek bar", "Waveform shows the shape of the music",
                    SeekStyle.entries.map { if (it == SeekStyle.Shape) "Waveform" else it.label }, PlayerStyle.seek.ordinal) { PlayerStyle.choose(SeekStyle.entries[it]) }
                choiceRow(Icons.Rounded.SkipNext, "Beside play", "Skip a song, or jump 10 seconds", listOf("Skip songs", "10 seconds"), if (app.sideButtons == "jump") 1 else 0) { i ->
                    update { it.copy(sideButtons = if (i == 1) "jump" else "skip") }
                }
                switchRow(Icons.Rounded.Movie, "Moving covers", if (folderPicturesHidden) "From your music server, where it has them" else "cover.mp4, .webp, or .gif beside the songs", app.animatedCovers) { on -> update { it.copy(animatedCovers = on) } }
                if (app.animatedCovers && !tv) dependentSwitchRow("On mobile data", "Downloads moving covers without Wi-Fi", app.movingCoversOnMobileData) { on -> update { it.copy(movingCoversOnMobileData = on) } }
                if (fyi.nnx.needle.video.VideoClock.offered()) switchRow(Icons.Rounded.BlurOn, "Video glow", "The playing video, blurred, behind the player", glow) { on -> VideoUi.setGlow(on) }
                switchRow(Icons.Rounded.VolumeUp, "Volume slider", "A slider under the buttons", app.volumeSlider) { on -> update { it.copy(volumeSlider = on) } }
                switchRow(Icons.Rounded.HighQuality, "Song format", "Such as FLAC 24/48, between the times", app.formatChip) { on -> update { it.copy(formatChip = on) } }
                switchRow(Icons.Rounded.Swipe, "Swipe the cover to skip", "Left for next, right for back", app.swipeCover) { on -> update { it.copy(swipeCover = on) } }
                switchRow(Icons.Rounded.SwipeUp, "Swipe up for Up next", "Swipe down still closes the player", swipeUp) { on -> SwipeUpQueue.set(on) }
                // One setting for both saved values: on is either; the choice under it says which.
                val screenOn = app.keepScreenOnPlayer || app.keepScreenOnLyrics
                switchRow(Icons.Rounded.LightMode, "Keep the screen on", if (!screenOn || app.keepScreenOnPlayer) "While the player shows" else "While the lyrics show", screenOn) { on ->
                    update { it.copy(keepScreenOnPlayer = on, keepScreenOnLyrics = false) }
                }
                if (screenOn) row { shapes ->
                    SegmentedListItem(
                        shapes = shapes,
                        leadingContent = { SettingsIcon(Icons.Rounded.KeyboardArrowDown) },
                        supportingContent = {
                            ConnectedGroup(listOf("While the player shows", "Only with lyrics"), if (app.keepScreenOnPlayer) 0 else 1, { i ->
                                update { it.copy(keepScreenOnPlayer = i == 0, keepScreenOnLyrics = i == 1) }
                            })
                        },
                        colors = rowColors(),
                    ) { Text("When") }
                }
            }
        }
        item {
            SettingsGroup("Song lists") {
                val densities = listOf("compact" to "Compact", "comfortable" to "Comfortable", "spacious" to "Spacious")
                choiceRow(Icons.Rounded.ViewHeadline, "Rows", "How close songs sit", densities.map { it.second }, densities.indexOfFirst { it.first == app.density }.takeIf { it >= 0 } ?: 1) { i ->
                    update { it.copy(density = densities[i].first) }
                }
                switchRow(Icons.Rounded.Dns, "Mark where songs are from", "A small mark beside a song from a server, Apple Music, or a plugin", app.serverMark) { on -> update { it.copy(serverMark = on) } }
            }
        }
        item {
            var blur by remember(app.backdropBlur) { mutableFloatStateOf(app.backdropBlur) }
            var grain by remember(app.grain) { mutableFloatStateOf(app.grain) }
            SettingsGroup("Player background") {
                val blurSupported = android.os.Build.VERSION.SDK_INT >= 31
                switchRow(Icons.Rounded.BlurOn, "Cover behind the player",
                    if (blurSupported) "A soft layer of artwork under the controls" else "Cover colours and grain. Blur needs Android 12.",
                    PlayerStyle.backdrop, onCheckedChange = PlayerStyle::enableBackdrop)
                if (PlayerStyle.backdrop) {
                    if (blurSupported) {
                        switchRow(Icons.Rounded.Animation, "Moving background", "The blurred cover turns slowly", app.movingBackdrop) { on ->
                            update { it.copy(movingBackdrop = on) }
                        }
                        sliderRow(Icons.Rounded.BlurLinear, "Softness", blur.toInt().toString(), blur, 20f..120f,
                            onChange = { blur = it }, onDone = { update { it.copy(backdropBlur = blur) } })
                    }
                    sliderRow(Icons.Rounded.Grain, "Grain", if (grain < 0.05f) "None" else (grain * 100).toInt().toString() + "%",
                        grain, 0f..1f, onChange = { grain = it }, onDone = { update { it.copy(grain = grain) } })
                }
            }
        }
        item {
            var scale by remember(app.textScale) { mutableFloatStateOf(app.textScale) }
            SettingsGroup("Text and motion") {
                typefaceRow(heading = true)
                typefaceRow(heading = false)
                sliderRow(
                    Icons.Rounded.FormatSize, "Text size",
                    when {
                        scale < 0.95f -> "Smaller"
                        scale > 1.15f -> "Largest"
                        scale > 1.05f -> "Larger"
                        else -> "Usual"
                    },
                    scale, 0.85f..1.3f, steps = 8,
                    subtitle = "Beside Android's own size",
                    onChange = { scale = it },
                    onDone = { update { it.copy(textScale = scale) } },
                )
                switchRow(Icons.Rounded.MotionPhotosOff, "Reduce motion", "No slides or movement. Short fades stay", app.reduceMotion) { on -> update { it.copy(reduceMotion = on) } }
                switchRow(Icons.Rounded.Vibration, "Vibration", "A light tap on play, pause, and long presses", app.haptics) { on -> update { it.copy(haptics = on) } }
            }
        }
        item {
            SettingsGroup("Lyrics") {
                switchRow(Icons.Rounded.Subtitles, "Live lyrics", "The line playing is lit and in view", app.liveLyrics) { on -> update { it.copy(liveLyrics = on) } }
                switchRow(Icons.AutoMirrored.Rounded.QueueMusic, "Lyrics in the mini player", "Show the current line below the song title", app.miniPlayerLyrics) { on -> update { it.copy(miniPlayerLyrics = on) } }
            }
        }
    }
}

/**
 * The accents as round swatches (a finger's width each, onto a second line where narrow): the
 * wallpaper's colours first (Android 12 and newer), then Gold (Needle's own) and the rest. The
 * chosen one goes to a rounded square with a check (rule 3: what is on goes square).
 */
@Composable
private fun Swatches(accent: String, wallpaperOn: Boolean, enabled: Boolean, onChoose: (accent: String, wallpaper: Boolean) -> Unit) {
    val context = LocalContext.current
    val light = MaterialTheme.colorScheme.background.luminance() > 0.5f
    val swatches = listOf(
        Triple("#E2B46C", Color(0xFFE2B46C), "Gold, Needle's own"), Triple("#E5484D", Color(0xFFE5484D), "Red"), Triple("#E93D82", Color(0xFFE93D82), "Pink"),
        Triple("#8E4EC6", Color(0xFF8E4EC6), "Purple"), Triple("#3E63DD", Color(0xFF3E63DD), "Blue"), Triple("#0090FF", Color(0xFF0090FF), "Sky blue"),
        Triple("#12A594", Color(0xFF12A594), "Teal"), Triple("#46A758", Color(0xFF46A758), "Green"), Triple("#F76B15", Color(0xFFF76B15), "Orange"),
    )
    val wallpaperOffered = Build.VERSION.SDK_INT >= 31
    val wallpaperChosen = wallpaperOffered && wallpaperOn && accent.isBlank()
    val wallpaper = remember(light) {
        if (Build.VERSION.SDK_INT >= 31) {
            (if (light) androidx.compose.material3.dynamicLightColorScheme(context) else androidx.compose.material3.dynamicDarkColorScheme(context)).primary
        } else null
    }
    FlowRow(Modifier.fillMaxWidth().alpha(if (enabled) 1f else 0.38f), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        Swatch(MaterialTheme.colorScheme.primary, accent.isBlank() && !wallpaperChosen, "Automatic", Icons.Rounded.ColorLens, enabled) { onChoose("", false) }
        if (wallpaper != null) Swatch(wallpaper, wallpaperChosen, "Wallpaper", Icons.Rounded.Wallpaper, enabled) { onChoose("", true) }
        swatches.forEach { (id, color, name) ->
            val chosen = accent.equals(id, ignoreCase = true)
            Swatch(color, chosen, name, null, enabled) { onChoose(id, false) }
        }
    }
}

@Composable
private fun Swatch(color: Color, chosen: Boolean, name: String, mark: androidx.compose.ui.graphics.vector.ImageVector?, enabled: Boolean, onChoose: () -> Unit) {
    val haptic = rememberHaptic()
    val corner by animateDpAsState(if (chosen) 10.dp else 16.dp, MaterialTheme.motionScheme.fastSpatialSpec(), label = "swatch")
    Box(
        Modifier
            .size(48.dp)
            .clip(RoundedCornerShape(24.dp))
            .selectable(chosen, enabled = enabled, role = Role.RadioButton) { Haptics.tick(haptic); onChoose() }
            .semantics { contentDescription = name },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(32.dp).clip(RoundedCornerShape(corner)).background(color)
                .then(if (chosen) Modifier.border(2.dp, MaterialTheme.colorScheme.onSurface, RoundedCornerShape(corner)) else Modifier),
            contentAlignment = Alignment.Center,
        ) {
            val ink = if (color.luminance() > 0.18f) Color.Black else Color.White
            when {
                chosen -> Icon(Icons.Rounded.Check, null, Modifier.size(18.dp), tint = ink)
                mark != null -> Icon(mark, null, Modifier.size(16.dp), tint = ink)
            }
        }
    }
}

private fun SettingsGroupScope.typefaceRow(heading: Boolean) {
    val choices = listOf(MaterialFonts.Default to "Google Sans Flex") + if (heading) TitleFonts else TextFonts
    val current = if (heading) MaterialFonts.title else MaterialFonts.text
    val ownName = current.takeIf { it.startsWith("own:") }?.substringAfterLast('/')?.substringBeforeLast('.')
    val label = choices.firstOrNull { it.first == current }?.second ?: ownName ?: choices.first().second
    expandRow(
        if (heading) Icons.Rounded.Title else Icons.Rounded.TextFields,
        if (heading) "Titles" else "Text",
        if (heading) "Page and player headings" else "Lists, controls and body text", label,
    ) { close ->
        val context = LocalContext.current
        val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) pickedFile(context, uri, { temp -> keepFont(context, uri, temp) }) { path ->
                MaterialFonts.select(heading, "own:$path")
                close()
            }
        }
        val weight = if (heading) FontWeight.Bold else FontWeight.Normal
        choices.forEach { (id, name) ->
            FontChoice(name, MaterialFonts.family(heading, id), weight, id == current) {
                MaterialFonts.select(heading, id)
                close()
            }
        }
        if (ownName != null) FontChoice(ownName, MaterialFonts.family(heading, current), weight, true, close)
        TextButton(onClick = {
            pick.launch(arrayOf("font/ttf", "font/otf", "font/sfnt", "application/x-font-ttf", "application/x-font-otf", "application/octet-stream"))
        }) { Text("A font on this phone…") }
    }
}
