package fyi.nnx.needle.m3e

import androidx.compose.runtime.compositionLocalOf
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import com.materialkolor.hct.Hct
import com.materialkolor.scheme.SchemeContent
import com.materialkolor.scheme.SchemeTonalSpot
import fyi.nnx.needle.ui.coverSeed
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * A full Material tonal scheme from one cover colour (M3E.md rule 4), light or dark. Surfaces keep
 * a little of the cover's hue; light surfaces are warm tints, never pure white. [tonal]: Material's
 * tonal-spot scheme with quieter surfaces, for the app's own colour from an accent (Theme.kt).
 */
fun coverScheme(seed: Int, dark: Boolean, black: Boolean = false, tonal: Boolean = false): ColorScheme {
    val s = if (tonal) SchemeTonalSpot(Hct.fromInt(seed), dark, 0.0) else SchemeContent(Hct.fromInt(seed), dark, 0.0)
    fun c(argb: Int) = Color(argb)
    val hct = Hct.fromInt(seed)
    val chroma = minOf(hct.chroma, if (tonal) 8.0 else 16.0)
    fun tone(t: Double) = Color(Hct.from(hct.hue, chroma, t).toInt())
    val base = if (dark) darkColorScheme() else lightColorScheme()
    val scheme = base.copy(
        primary = c(s.primary), onPrimary = c(s.onPrimary),
        primaryContainer = c(s.primaryContainer), onPrimaryContainer = c(s.onPrimaryContainer),
        inversePrimary = c(s.inversePrimary),
        secondary = c(s.secondary), onSecondary = c(s.onSecondary),
        secondaryContainer = c(s.secondaryContainer), onSecondaryContainer = c(s.onSecondaryContainer),
        tertiary = c(s.tertiary), onTertiary = c(s.onTertiary),
        tertiaryContainer = c(s.tertiaryContainer), onTertiaryContainer = c(s.onTertiaryContainer),
        onBackground = c(s.onBackground), onSurface = c(s.onSurface),
        surfaceVariant = c(s.surfaceVariant), onSurfaceVariant = c(s.onSurfaceVariant),
        surfaceTint = c(s.surfaceTint),
        inverseSurface = c(s.inverseSurface), inverseOnSurface = c(s.inverseOnSurface),
        outline = c(s.outline), outlineVariant = c(s.outlineVariant),
        error = c(s.error), onError = c(s.onError),
        errorContainer = c(s.errorContainer), onErrorContainer = c(s.onErrorContainer),
        background = tone(if (dark) 8.0 else 97.0),
        surface = tone(if (dark) 8.0 else 97.0),
        surfaceDim = tone(if (dark) 6.0 else 88.0),
        surfaceBright = tone(if (dark) 22.0 else 97.0),
        surfaceContainerLowest = tone(if (dark) 5.0 else 98.5),
        surfaceContainerLow = tone(if (dark) 11.0 else 95.0),
        surfaceContainer = tone(if (dark) 14.0 else 93.0),
        surfaceContainerHigh = tone(if (dark) 18.0 else 90.0),
        surfaceContainerHighest = tone(if (dark) 23.0 else 87.0),
    )
    return if (black && dark) scheme.copy(background = Color.Black, surface = Color.Black, surfaceContainerLowest = Color.Black, surfaceDim = Color.Black) else scheme
}

/**
 * The colour scheme of a cover (a file path or a link), in the app's light or dark mode; `null`
 * while it is found or when there is none. The last cover's scheme stays while the next is found.
 */
@Composable
fun rememberCoverScheme(path: String?): ColorScheme? {
    val context = LocalContext.current
    val dark = LocalDark.current
    val black = LocalBlack.current
    var scheme by remember(path, dark, black) { mutableStateOf<ColorScheme?>(null) }
    LaunchedEffect(path, dark, black) {
        if (path == null) {
            scheme = null
            return@LaunchedEffect
        }
        val seed = coverSeed(context, path) ?: run { scheme = null; return@LaunchedEffect }
        scheme = withContext(Dispatchers.Default) { coverScheme(seed, dark, black) }
    }
    return scheme
}

/**
 * Everything inside takes the cover's colours: an album, artist or playlist page its own cover's,
 * the player and the bar the playing song's (`NowPlaying.cover`). Colours blend over 400 ms and
 * never bounce. Without a cover (or while it is read) the colours around stay.
 */
/** A custom theme owns all its colours. Otherwise a chosen accent survives changes of art. */
internal data class ArtworkPolicy(
    val custom: Boolean,
    val pinnedAccent: Boolean,
    val covers: Boolean,
    val mini: Boolean,
    val ambient: Boolean,
) {
    val music get() = ambient && !custom
    fun useCover(isMini: Boolean, musicActive: Boolean) =
        !custom && !musicActive && (if (isMini) mini else covers)
}

internal val LocalArtwork = compositionLocalOf { ArtworkPolicy(false, false, true, true, false) }
internal val LocalMusicActive = compositionLocalOf { false }

internal fun ColorScheme.withArtwork(art: ColorScheme?, pinAccent: Boolean): ColorScheme {
    if (art == null) return this
    if (!pinAccent) return art
    return art.copy(
        primary = primary, onPrimary = onPrimary, surfaceTint = surfaceTint, inversePrimary = inversePrimary,
        primaryContainer = primaryContainer, onPrimaryContainer = onPrimaryContainer,
        secondary = secondary, onSecondary = onSecondary,
        secondaryContainer = secondaryContainer, onSecondaryContainer = onSecondaryContainer,
        tertiary = tertiary, onTertiary = onTertiary,
        tertiaryContainer = tertiaryContainer, onTertiaryContainer = onTertiaryContainer,
    )
}

@Composable
fun CoverTheme(path: String?, mini: Boolean = false, content: @Composable () -> Unit) {
    val policy = LocalArtwork.current
    val base = MaterialTheme.colorScheme
    val art = if (policy.useCover(mini, LocalMusicActive.current)) rememberCoverScheme(path) else null
    val target = remember(base, art, policy.pinnedAccent) { base.withArtwork(art, policy.pinnedAccent) }
    // Inherit the already animated parent directly when there is no local artwork.
    val colors = if (art == null) base else blendedScheme(target)
    MaterialTheme(colorScheme = colors, typography = MaterialTheme.typography, shapes = MaterialTheme.shapes) {
        CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface, content = content)
    }
}

/** A colour scheme that fades into the next one (a tween: colours never bounce). */
@Composable
fun blendedScheme(target: ColorScheme): ColorScheme {
    val reduce = LocalReduceMotion.current
    var from by remember { mutableStateOf(target) }
    var to by remember { mutableStateOf(target) }
    val t = remember { Animatable(1f) }
    LaunchedEffect(target) {
        if (target == to) return@LaunchedEffect
        // Never interpolate light text through a light surface when switching Day/Night.
        if (target.isDark != to.isDark) {
            from = target
            to = target
            t.snapTo(1f)
            return@LaunchedEffect
        }
        from = lerpScheme(from, to, t.value)
        to = target
        t.snapTo(0f)
        t.animateTo(1f, tween(if (reduce) 150 else 400))
    }
    // In ten steps: every colour on screen is drawn again at each, so not at every frame.
    val step = kotlin.math.round(t.value * 10f) / 10f
    return remember(from, to, step) { if (step >= 1f) to else lerpScheme(from, to, step) }
}

private fun lerpScheme(a: ColorScheme, b: ColorScheme, t: Float): ColorScheme = if (t >= 1f) b else b.copy(
    primary = lerp(a.primary, b.primary, t),
    onPrimary = lerp(a.onPrimary, b.onPrimary, t),
    primaryContainer = lerp(a.primaryContainer, b.primaryContainer, t),
    onPrimaryContainer = lerp(a.onPrimaryContainer, b.onPrimaryContainer, t),
    secondary = lerp(a.secondary, b.secondary, t),
    onSecondary = lerp(a.onSecondary, b.onSecondary, t),
    secondaryContainer = lerp(a.secondaryContainer, b.secondaryContainer, t),
    onSecondaryContainer = lerp(a.onSecondaryContainer, b.onSecondaryContainer, t),
    tertiary = lerp(a.tertiary, b.tertiary, t),
    onTertiary = lerp(a.onTertiary, b.onTertiary, t),
    tertiaryContainer = lerp(a.tertiaryContainer, b.tertiaryContainer, t),
    onTertiaryContainer = lerp(a.onTertiaryContainer, b.onTertiaryContainer, t),
    background = lerp(a.background, b.background, t),
    onBackground = lerp(a.onBackground, b.onBackground, t),
    surface = lerp(a.surface, b.surface, t),
    onSurface = lerp(a.onSurface, b.onSurface, t),
    surfaceVariant = lerp(a.surfaceVariant, b.surfaceVariant, t),
    onSurfaceVariant = lerp(a.onSurfaceVariant, b.onSurfaceVariant, t),
    outline = lerp(a.outline, b.outline, t),
    outlineVariant = lerp(a.outlineVariant, b.outlineVariant, t),
    surfaceContainerLowest = lerp(a.surfaceContainerLowest, b.surfaceContainerLowest, t),
    surfaceContainerLow = lerp(a.surfaceContainerLow, b.surfaceContainerLow, t),
    surfaceContainer = lerp(a.surfaceContainer, b.surfaceContainer, t),
    surfaceContainerHigh = lerp(a.surfaceContainerHigh, b.surfaceContainerHigh, t),
    surfaceContainerHighest = lerp(a.surfaceContainerHighest, b.surfaceContainerHighest, t),
)
