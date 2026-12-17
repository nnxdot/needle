package fyi.nnx.needle.m3e

import androidx.compose.material3.LocalContentColor
import fyi.nnx.needle.ui.SafeLinks
import fyi.nnx.needle.ui.with
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import fyi.nnx.needle.ui.LocalRows
import fyi.nnx.needle.ui.Rows
import android.provider.Settings
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import fyi.nnx.needle.NeedleApp

/**
 * Needle M3E's look (M3E.md): Material 3 Expressive with Needle's amber as the app's own colour,
 * Google Sans Flex, Material's corner scale, and the expressive motion scheme. Every M3E screen
 * sits inside it; pages with a cover add [CoverTheme] on top.
 */
@Composable
fun M3Theme(content: @Composable () -> Unit) {
    val app by NeedleApp.instance.app.collectAsState()
    val themeVersion by NeedleApp.instance.themeVersion.collectAsState()
    val context = LocalContext.current
    // Today's theme choices (M3E.md "Decisions"): Day, Night, Midnight, or a theme of your own,
    // which brings its base and its accent. There is no "follow the phone".
    val custom = remember(app.theme, themeVersion) {
        if (app.theme in listOf("night", "midnight", "day")) null
        else runCatching { NeedleApp.instance.core.themes() }.getOrNull()?.firstOrNull { it.id == app.theme }
    }
    val base = custom?.base ?: app.theme
    val dark = base != "day" && base != "light"
    val black = base == "midnight"
    // The seed of the app's tonal scheme: the own theme's accent, else the Accent row's choice;
    // Gold (no accent) is the drawings' amber, exactly.
    val seed = seedOf(if (custom != null) custom.colors["accent"] else app.accentColor)
    val wallpaper = app.wallpaperColors && seed == null && custom == null && android.os.Build.VERSION.SDK_INT >= 31
    val colors = remember(dark, black, seed, wallpaper, custom) {
        when {
            custom != null -> (seed?.let { coverScheme(it, dark, black, tonal = true) } ?: baseScheme(dark, black)).with(custom)
            wallpaper -> fromWallpaper(context, dark, black)
            seed != null -> coverScheme(seed, dark, black, tonal = true)
            else -> baseScheme(dark, black)
        }
    }
    val policy = ArtworkPolicy(custom != null, seed != null || wallpaper, app.coverColors, app.miniPlayerColored, app.ambientColors)
    val reduce = reduceMotionSetting()
    val view = LocalView.current
    // The clock and the icons at the top and foot follow the page (MainActivity reads lightBars).
    if (!view.isInEditMode) SideEffect {
        val light = colors.background.luminance() > 0.5f
        fyi.nnx.needle.ui.lightBars.value = light
        val window = (view.context as? android.app.Activity)?.window ?: return@SideEffect
        androidx.core.view.WindowCompat.getInsetsController(window, view).apply {
            isAppearanceLightStatusBars = light
            isAppearanceLightNavigationBars = light
        }
    }
    // Settings › Appearance › Text size, on top of Android's own font size.
    val density = androidx.compose.ui.platform.LocalDensity.current
    val scale = app.textScale.takeIf { it in 0.5f..2f } ?: 1f
    val scaled = remember(density, scale) { androidx.compose.ui.unit.Density(density.density, density.fontScale * scale) }
    CompositionLocalProvider(
        LocalHapticFeedback provides if (app.haptics) LocalHapticFeedback.current else SilentHaptics,
        androidx.compose.ui.platform.LocalUriHandler provides remember(context) { SafeLinks(context) },
        LocalReduceMotion provides reduce,
        fyi.nnx.needle.ui.LocalReduceMotion provides reduce,
        LocalArtwork provides policy,
        LocalDark provides dark,
        LocalBlack provides black,
        LocalRows provides remember(app.density) { Rows.of(app.density) },
        androidx.compose.ui.platform.LocalDensity provides scaled,
    ) {
        val ambient = if (policy.music) rememberCoverScheme(NowPlaying.rememberCover()) else null
        val target = remember(colors, ambient, policy.pinnedAccent) { colors.withArtwork(ambient, policy.pinnedAccent) }
        MaterialExpressiveTheme(
            colorScheme = blendedScheme(target),
            motionScheme = if (reduce) MotionScheme.standard() else MotionScheme.expressive(),
            shapes = M3Shapes,
            typography = remember(MaterialFonts.title, MaterialFonts.text) { MaterialFonts.typography() },
        ) {
            CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface, LocalMusicActive provides (ambient != null), content = content)
        }
    }
}

/** Motion is quiet (crossfades only) when Needle's switch or Android's "Remove animations" is on. */
val LocalReduceMotion = compositionLocalOf { false }

private object SilentHaptics : HapticFeedback {
    override fun performHapticFeedback(hapticFeedbackType: HapticFeedbackType) = Unit
}

/** The app is in its dark scheme (cover schemes follow it). */
val LocalDark = compositionLocalOf { true }

/** The Midnight theme: a black page in dark mode. */
val LocalBlack = compositionLocalOf { false }

@Composable
private fun reduceMotionSetting(): Boolean {
    val app by NeedleApp.instance.app.collectAsState()
    val context = LocalContext.current
    // Read again each time Needle comes back on screen: the switch may have changed meanwhile.
    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateAsState()
    val system = remember(lifecycle.isAtLeast(Lifecycle.State.RESUMED)) {
        Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    }
    return app.reduceMotion || system
}

/**
 * Material's corner scale, as the drawings use it: 12 dp list thumbnails, 18 dp covers in grids,
 * 28 dp cards, sheets, and big covers. Artists and round buttons are circles.
 */
object M3Corners {
    internal val ThumbRadius = 12.dp
    val Thumb = RoundedCornerShape(ThumbRadius)
    val Cover = RoundedCornerShape(18.dp)
    val Card = RoundedCornerShape(28.dp)
    val BigCover = RoundedCornerShape(28.dp)
}

val M3Shapes = Shapes(
    extraSmall = RoundedCornerShape(4.dp),
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(16.dp),
    large = RoundedCornerShape(18.dp),
    extraLarge = RoundedCornerShape(28.dp),
)

private fun c(hex: Long) = Color(hex)

/**
 * Needle's amber scheme, the exact roles of the approved drawings (`.amber` and `.lamber` in
 * design/m3e): warm dark surfaces, and in light warm off-white ones, never pure white.
 */
fun baseScheme(dark: Boolean, black: Boolean = false): ColorScheme = if (dark) {
    val s = darkColorScheme(
        primary = c(0xFFEFBD6E), onPrimary = c(0xFF432C00),
        primaryContainer = c(0xFF5F4100), onPrimaryContainer = c(0xFFFFDDB0),
        inversePrimary = c(0xFF7D5800),
        secondary = c(0xFFDDC2A1), onSecondary = c(0xFF3E2D16),
        secondaryContainer = c(0xFF55452F), onSecondaryContainer = c(0xFFF8DFC4),
        tertiary = c(0xFFB5CF9C), onTertiary = c(0xFF223512),
        tertiaryContainer = c(0xFF3A4B2C), onTertiaryContainer = c(0xFFD4ECBD),
        background = c(0xFF17130E), onBackground = c(0xFFECE1D6),
        surface = c(0xFF17130E), onSurface = c(0xFFECE1D6),
        surfaceVariant = c(0xFF4B4337), onSurfaceVariant = c(0xFFCFC4B4),
        surfaceTint = c(0xFFEFBD6E),
        inverseSurface = c(0xFFECE1D6), inverseOnSurface = c(0xFF35302A),
        outline = c(0xFF988F80), outlineVariant = c(0xFF4B4337),
        surfaceBright = c(0xFF3E3832), surfaceDim = c(0xFF17130E),
        surfaceContainerLowest = c(0xFF120E09), surfaceContainerLow = c(0xFF1F1B16),
        surfaceContainer = c(0xFF252019), surfaceContainerHigh = c(0xFF2F2A23),
        surfaceContainerHighest = c(0xFF3A342D),
    )
    if (black) s.copy(background = Color.Black, surface = Color.Black, surfaceContainerLowest = Color.Black, surfaceDim = Color.Black) else s
} else lightColorScheme(
    primary = c(0xFF7D5800), onPrimary = c(0xFFFFFFFF),
    primaryContainer = c(0xFFFFDEAA), onPrimaryContainer = c(0xFF281900),
    inversePrimary = c(0xFFEFBD6E),
    secondary = c(0xFF6F5B40), onSecondary = c(0xFFFFFFFF),
    secondaryContainer = c(0xFFF4DFC5), onSecondaryContainer = c(0xFF271904),
    tertiary = c(0xFF4E6538), onTertiary = c(0xFFFFFFFF),
    tertiaryContainer = c(0xFFCFE9B6), onTertiaryContainer = c(0xFF0D2000),
    background = c(0xFFFFF8F2), onBackground = c(0xFF1F1B16),
    surface = c(0xFFFFF8F2), onSurface = c(0xFF1F1B16),
    surfaceVariant = c(0xFFEFE0CF), onSurfaceVariant = c(0xFF4F4539),
    surfaceTint = c(0xFF7D5800),
    inverseSurface = c(0xFF35302A), inverseOnSurface = c(0xFFF9EFE7),
    outline = c(0xFF817567), outlineVariant = c(0xFFD3C4B4),
    surfaceBright = c(0xFFFFF8F2), surfaceDim = c(0xFFE3D8CE),
    surfaceContainerLowest = c(0xFFFFFBF7), surfaceContainerLow = c(0xFFFBF1E7),
    surfaceContainer = c(0xFFF6ECE2), surfaceContainerHigh = c(0xFFEFE5DA),
    surfaceContainerHighest = c(0xFFE8DDD2),
)

/** "#3e63dd" as a seed colour; nothing for anything but six hex digits (an empty accent is Gold). */
private fun seedOf(text: String?): Int? = text?.trim()?.removePrefix("#")?.takeIf { Regex("[0-9a-fA-F]{6}").matches(it) }?.let { ("FF$it").toLong(16).toInt() }

/** Android's wallpaper colours (Settings › Appearance › Wallpaper colours), never a pure white surface. */
@android.annotation.SuppressLint("NewApi")
private fun fromWallpaper(context: android.content.Context, dark: Boolean, black: Boolean): ColorScheme {
    val s = if (dark) androidx.compose.material3.dynamicDarkColorScheme(context) else androidx.compose.material3.dynamicLightColorScheme(context)
    return when {
        black -> s.copy(background = Color.Black, surface = Color.Black, surfaceContainerLowest = Color.Black, surfaceDim = Color.Black)
        !dark -> s.copy(surfaceContainerLowest = s.surfaceContainerLow)
        else -> s
    }
}

/** The scheme in use is a dark one. */
val ColorScheme.isDark: Boolean get() = background.luminance() < 0.5f
