package fyi.nnx.needle.ui

import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.animation.core.animateFloat
import androidx.compose.material3.MaterialTheme
import androidx.compose.foundation.layout.size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.composed
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.addOutline
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import dev.chrisbanes.haze.HazeInput
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.blur.HazeBlurStyle
import dev.chrisbanes.haze.blur.HazeColorEffect
import dev.chrisbanes.haze.blur.hazeBlur
import dev.chrisbanes.haze.glass.hazeGlass
import fyi.nnx.needle.NeedleApp

/*
 * Glass, the Needle look's one material for what floats (DESIGN.md › Glass): the dock, a tablet's
 * player, side pane, and side bar, the sheets, the menus, and the dialogs. All of it is drawn here,
 * so every part matches:
 * - a fill of the page's raised colour, see-through where what is under it is blurred;
 * - for what plays, the cover's colour coming in from the left;
 * - the edge light: a brighter line along the top that fades down the sides, and a faint outline;
 * - a soft shadow.
 * Android 12 and newer blur what is under it (Haze over the pages; the system's blur behind a
 * sheet's or a dialog's own window). Before Android 12, on a phone with little memory, and for the
 * big panes on a TV, the fill is solid.
 */

/**
 * What the floating glass blurs: the pages under it (`hazeSource` in Root.kt). Null where
 * nothing is captured; the glass is then a solid fill.
 */
val LocalHaze = compositionLocalOf<HazeState?> { null }

/** Real blur behind glass needs Android 12 (RenderEffect); before it, a solid fill. */
internal val canBlur = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

/**
 * Whether glass here may blur: Android 12 or newer, and not a phone with little memory. A big
 * pane (`large`: the side pane, the page's top edge, a sheet, a dialog) does not blur on a TV,
 * whose chips are often slow; the small floating player still does.
 */
@Composable
fun blurAllowed(large: Boolean = false): Boolean {
    val context = LocalContext.current
    val tv = isTv()
    val lowRam = remember {
        context.getSystemService(android.app.ActivityManager::class.java)?.isLowRamDevice == true
    }
    // The Material style blurs nothing (material/Style.kt).
    return canBlur && !lowRam && !(large && tv) && !materialStyle()
}

/** The page is dark (Night, Midnight, a dark cover's scheme). */
@Composable
internal fun darkPage(): Boolean = MaterialTheme.colorScheme.background.luminance() < 0.5f

/**
 * Glass's edge, as on the computer: a 1 dp line, brighter along the top and fading down the
 * sides, and a faint outline the rest of the way round. Drawn inside `shape`, over the content.
 * `dark`: the glass is dark (a dark page, or the side pane's dark glass in any theme). On light
 * glass a white line alone would not show, so there it is a soft dark line with the white light
 * just inside it.
 */
fun Modifier.edgeLight(shape: Shape, dark: Boolean): Modifier = composed {
    // The Material style has no edge light (material/Style.kt).
    if (materialStyle()) return@composed Modifier
    Modifier.drawWithCache {
        val draw = edgeLightOf(shape, dark, size, foot = true)
        onDrawWithContent {
            drawContent()
            draw()
        }
    }
}

/**
 * The edge light (see [edgeLight]) for a glass shape `glass` big whose top-left is this node's:
 * a 1 dp line just inside the edge. `foot`: also along the bottom; a sheet's bottom is the
 * screen's, and has none.
 */
private fun androidx.compose.ui.draw.CacheDrawScope.edgeLightOf(
    shape: Shape,
    dark: Boolean,
    glass: androidx.compose.ui.geometry.Size,
    foot: Boolean,
): androidx.compose.ui.graphics.drawscope.DrawScope.() -> Unit {
    val line = 1.dp.toPx()
    val outer = Path().apply { addOutline(shape.createOutline(glass, layoutDirection, this@edgeLightOf)) }
    // The light runs down about 28 dp, so short bars and tall panes look alike.
    val reach = if (glass.height > 0f) (28.dp.toPx() / glass.height).coerceIn(0.03f, 1f) else 1f
    // Twice as wide, half of it clipped away: the line sits just inside the edge.
    val stroke = Stroke(line * 2)
    // Without a foot, the lines stop short of the bottom, where the side lines would turn.
    val bottom = if (foot) glass.height else glass.height - line * 3
    if (dark) {
        val brush = Brush.verticalGradient(0f to Color.White.copy(alpha = 0.24f), reach to Color.White.copy(alpha = 0.07f), 1f to Color.White.copy(alpha = 0.07f), endY = glass.height)
        return { clipRect(right = glass.width, bottom = bottom) { clipPath(outer) { drawPath(outer, brush, style = stroke) } } }
    }
    // Light glass: a soft dark line round the edge, and the white light 1 dp inside it.
    val inset = androidx.compose.ui.geometry.Size((glass.width - line * 2).coerceAtLeast(0f), (glass.height - line * 2).coerceAtLeast(0f))
    val inner = Path().apply {
        addOutline(shape.createOutline(inset, layoutDirection, this@edgeLightOf))
        translate(androidx.compose.ui.geometry.Offset(line, line))
    }
    val dim = Color.Black.copy(alpha = 0.12f)
    val light = Brush.verticalGradient(0f to Color.White.copy(alpha = 0.95f), reach to Color.White.copy(alpha = 0.5f), 1f to Color.White.copy(alpha = 0.35f), endY = glass.height)
    return {
        clipRect(right = glass.width, bottom = bottom) {
            clipPath(outer) { drawPath(outer, dim, style = stroke) }
            clipPath(inner) { drawPath(inner, light, style = stroke) }
        }
    }
}

/**
 * A sheet's glass, drawn from its drag handle's row, the first thing in the sheet, which moves
 * with it as it slides: the cover's colour from the left behind what the sheet holds (`cover`,
 * faint), and the edge light along its top and down its sides. Both are drawn `reach` below
 * the row, past the sheet's foot, and the sheet's own outline cuts them where it ends, so the
 * sides run the sheet's whole height, however tall it is; no line is drawn along the bottom.
 */
private fun Modifier.sheetGlass(shape: Shape, dark: Boolean, cover: Color?, reach: Dp): Modifier = drawWithCache {
    val glass = androidx.compose.ui.geometry.Size(size.width, size.height + reach.toPx())
    val edge = edgeLightOf(shape, dark, glass, foot = false)
    val tint = cover?.takeIf { it.alpha > 0f }?.let { coverBrush(it, dark, strength = 0.6f) }
    onDrawWithContent {
        if (tint != null) drawRect(tint, size = glass)
        drawContent()
        edge()
    }
}

/**
 * The cover's colour for glass, from the left: stronger on a dark page, where it shows less.
 * `strength` makes it fainter (a sheet's).
 */
private fun coverBrush(cover: Color, dark: Boolean, strength: Float = 1f): Brush =
    Brush.horizontalGradient(0f to cover.copy(alpha = cover.alpha * strength * if (dark) 0.42f else 0.3f), 0.8f to cover.copy(alpha = 0f))

/**
 * The true glass (GLASS-TRIAL.md, "The owner's decision"): Haze's own glass (`haze-glass`) on every
 * glass part of the app that floats in the app's window (the dock and the small player, the
 * player's round buttons, pill and Video chip, the bar of chosen songs, messages, the side bar and
 * the panes). Its full look needs Android 13 (Haze draws it with RuntimeShader render effects:
 * `isRuntimeShaderRenderEffectSupported()` is `SDK_INT >= 33`). Below it, on a TV, and where
 * today's glass cannot blur (a phone with little memory, Android 11), the glass of before, with
 * exactly its values. Test builds keep a switch for the owner's comparison (Settings › Appearance ›
 * Backdrop › Glass trial; off: the glass of before); a release build has none, and it is on.
 */
object TrueGlass {
    private val prefs get() = NeedleApp.instance.getSharedPreferences("player", android.content.Context.MODE_PRIVATE)

    /** On by itself; only a test build can turn it off (kept on the phone). */
    val on = kotlinx.coroutines.flow.MutableStateFlow(
        !fyi.nnx.needle.BuildConfig.TEST_LOG || runCatching { prefs.getBoolean("glass_trial", true) }.getOrDefault(true),
    )

    fun set(value: Boolean) {
        if (!fyi.nnx.needle.BuildConfig.TEST_LOG) return
        on.value = value
        runCatching { prefs.edit().putBoolean("glass_trial", value).apply() }
    }

    /** Haze's full glass renderer is there (Android 13 and newer). */
    val full: Boolean = Build.VERSION.SDK_INT >= 33
}

/**
 * The few kinds of glass, all set here (the one place to change the whole app's glass):
 * - `Text`: a part with lists or much text (the dock with its small player, a message, the bar of
 *   chosen songs, the side bar, a pane): Haze's Regular, today's blur and today's tint, as solid as
 *   today, so its words read on any page;
 * - `Icons`: a small part with a few icons (the pull-to-refresh circle): Regular, its own blur;
 * - `OverPicture`: a control over a cover or a video (the player's round buttons, pill and Video
 *   chip), on the dark fade that is under it: Haze's Clear, with the player's faint tint.
 */
enum class GlassKind { Text, Icons, OverPicture }

/** The true glass shows here: on, the full renderer, a page to sample, blur allowed, not a TV. */
@Composable
fun trueGlassOn(large: Boolean = false): Boolean {
    val on by TrueGlass.on.collectAsState()
    return on && TrueGlass.full && LocalHaze.current != null && blurAllowed(large) && !isTv()
}

/** Haze's glass style for a kind: `tint` over the captured page, `back` behind it. */
private fun trueGlassStyle(kind: GlassKind, shape: RoundedCornerShape, tint: Color, back: Color): dev.chrisbanes.haze.glass.GlassStyle =
    (if (kind == GlassKind.OverPicture) dev.chrisbanes.haze.glass.GlassStyle.clear else dev.chrisbanes.haze.glass.GlassStyle.regular).then {
        shape(shape)
        tint(tint)
        // The page's colour behind what it captures, as the glass of before has.
        backgroundColor(back)
        // Parts with words: the blur of before (28 dp), so they read as before.
        if (kind == GlassKind.Text) optics { copy(blurRadius = dev.chrisbanes.haze.glass.OpticalSizeValue.Fixed(28.dp)) }
    }

/**
 * Frosted glass (the dock, a tablet's player and side bar): the page behind it blurred and tinted
 * with the page's raised colour, with `cover`'s colour from the left when given, the edge light,
 * and a soft shadow. Where it cannot blur (see [blurAllowed]), the raised colour (or `solid`),
 * solid. The player passes its own `fill` and `solid`: a faint white over its blurred cover.
 */
@Composable
fun Modifier.glass(shape: Shape, cover: Color? = null, large: Boolean = false, shadow: Dp = 18.dp, solid: Color? = null, fill: Color? = null, kind: GlassKind? = null): Modifier {
    if (materialStyle()) return materialSurface(shape, large, shadow, solid, fill)
    val scheme = MaterialTheme.colorScheme
    val dark = darkPage()
    val haze = LocalHaze.current
    // The true glass: Haze's glass in the same shape, the same colours and the same shadow; its own
    // rim and highlight in place of the edge light. A part over a picture passes its own `fill`.
    val glassKind = kind ?: if (fill != null) GlassKind.OverPicture else GlassKind.Text
    // Haze's glass only on controls over a cover or a video. A part with words or icons over a
    // page keeps the proven blur of before: Haze's glass can draw no blur at all and give no sign
    // of it (the PC's emulator, and a tester's Galaxy Z Fold7 on Android 17, where the page's
    // words showed sharp through the dock); the code cannot know, and words under glass must
    // never be readable. Even an 84 % fill let them through.
    if (glassKind == GlassKind.OverPicture && trueGlassOn(large) && haze != null && shape is RoundedCornerShape) {
        val tint = fill ?: scheme.surfaceContainer.copy(alpha = if (dark) 0.62f else 0.72f)
        val back = scheme.background
        val glassStyle = remember(glassKind, tint, shape, back) { trueGlassStyle(glassKind, shape, tint, back) }
        return this
            .then(if (shadow > 0.dp) Modifier.shadow(shadow, shape, ambientColor = Color.Black.copy(alpha = 0.35f), spotColor = Color.Black.copy(alpha = 0.35f)) else Modifier)
            .hazeGlass(input = HazeInput.Sources(haze), style = glassStyle)
            .clip(shape)
            .then(if (cover != null) Modifier.background(coverBrush(cover, dark)) else Modifier)
    }
    val blur = haze != null && blurAllowed(large)
    // `fill`: the tint over the blur, for glass on a picture rather than a page (the player's).
    val tint = fill ?: scheme.surfaceContainer.copy(alpha = if (dark) 0.62f else 0.72f)
    // A see-through `solid` (the player's, where it cannot blur) would show its own shadow
    // through it as a dark smudge: it has none.
    val depth = if (!blur && solid != null && solid.alpha < 1f) 0.dp else shadow
    val back = scheme.background
    val style = remember(tint, back, cover, dark) {
        HazeBlurStyle {
            blurRadius(28.dp)
            noiseFactor(0.06f)
            backgroundColor(back)
            colorEffects(listOfNotNull(HazeColorEffect.tint(tint), cover?.let { HazeColorEffect.tint(coverBrush(it, dark)) }))
        }
    }
    return this
        .then(if (depth > 0.dp) Modifier.shadow(depth, shape, ambientColor = Color.Black.copy(alpha = 0.35f), spotColor = Color.Black.copy(alpha = 0.35f)) else Modifier)
        .clip(shape)
        .then(
            if (blur) {
                Modifier.hazeBlur(HazeInput.Sources(haze), style)
            } else {
                Modifier
                    .background(solid ?: scheme.surfaceContainerHigh)
                    .then(if (cover != null) Modifier.background(coverBrush(cover, dark)) else Modifier)
            },
        )
        .edgeLight(shape, dark)
}

/**
 * Dark glass in a cover's colour, for a tablet's side pane (lyrics, Up next), whose white words
 * read on it in any theme: the page behind blurred, the cover's deep colour over it, darker
 * toward the foot. Only where it can blur ([blurAllowed] for a big pane, and a captured page);
 * elsewhere the pane keeps the player's solid backdrop.
 */
@Composable
fun Modifier.coverGlass(shape: Shape, cover: Color): Modifier {
    val haze = LocalHaze.current ?: return this
    val night = Color(0xFF0F0E0D)
    // A pane of lyrics and lists: the proven blur of before (see Modifier.glass: Haze's glass can
    // draw no blur, and words under glass must never be readable).
    val style = remember(cover) {
        HazeBlurStyle {
            blurRadius(28.dp)
            noiseFactor(0.05f)
            backgroundColor(night)
            colorEffects(listOf(HazeColorEffect.tint(Brush.verticalGradient(listOf(cover.copy(alpha = 0.8f), night.copy(alpha = 0.88f))))))
        }
    }
    return this
        .shadow(18.dp, shape, ambientColor = Color.Black.copy(alpha = 0.4f), spotColor = Color.Black.copy(alpha = 0.4f))
        .clip(shape)
        // A big pane under a deep tint: a smaller copy of the page is enough to blur.
        .hazeBlur(HazeInput.Sources(haze), style, performanceMode = dev.chrisbanes.haze.HazePerformanceMode.Performance)
        .edgeLight(shape, dark = true)
}

/**
 * The playing cover's colour for the glass under the dock and a tablet's player, or null: only
 * with Settings › Appearance › "Mini player in the song's colour", as the player on it takes it.
 * A middle tone, so it shows on Night and on Day alike; a change of song blends over.
 */
@Composable
fun playingGlassCover(): Color? {
    val app by NeedleApp.instance.app.collectAsState()
    val playback = NeedleApp.instance.playback.collectAsState()
    val art by remember { derivedStateOf { playback.value?.current?.shownCover } }
    if (!app.miniPlayerColored) return null
    return glassCover(art)
}

/** A cover's colour for glass (see [playingGlassCover]); clear while there is none. */
@Composable
fun glassCover(path: String?): Color {
    val context = LocalContext.current
    val dark = darkPage()
    var seed by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(path) { seed = path?.let { coverSeed(context, it) } }
    val target = seed?.let {
        val hct = com.materialkolor.hct.Hct.fromInt(it)
        Color(com.materialkolor.hct.Hct.from(hct.hue, hct.chroma, if (dark) 45.0 else 70.0).toInt())
    } ?: Color.Transparent
    return animateColorAsState(target, tween(400), label = "glass cover").value
}

/**
 * The soft edge at the top of a page: once the page has scrolled, what scrolls up blurs more and
 * more and fades into the page's colour before it goes under the status bar (or the top of a
 * tablet's sheet), rather than stopping at a hard line. Before it has scrolled, nothing is there
 * to hide: only the page's colour under the status bar, no fade over the page's top (its Back
 * button) and no blur to work out. `solid` is how far down the page's colour is solid (where the
 * pages stop: the status bar), `fade` how far below that it reaches. On a TV, or before Android
 * 12, the fade alone.
 */
@Composable
fun TopEdge(solid: Dp, fade: Dp, scrolled: Boolean, modifier: Modifier = Modifier) {
    if (materialStyle()) return MaterialTopEdge(solid, scrolled, modifier)
    val page = MaterialTheme.colorScheme.background
    val haze = LocalHaze.current
    val blur = scrolled && haze != null && blurAllowed(large = true)
    val height = solid + fade
    val from = if (height > 0.dp) solid / height else 0f
    // Read only where it is drawn, so its frames do not compose the edge again.
    val shown = animateFloatAsState(if (scrolled) 1f else 0f, tween(if (scrolled) 180 else 120), label = "top edge")
    val brush = Brush.verticalGradient(
        0f to page,
        from to page,
        (from + (1f - from) * 0.45f) to page.copy(alpha = 0.6f),
        1f to page.copy(alpha = 0f),
    )
    val style = remember(page, from) {
        HazeBlurStyle {
            blurRadius(16.dp)
            noiseFactor(0f)
            backgroundColor(page)
            // The blur itself fades out toward the foot, so it has no edge of its own.
            mask(Brush.verticalGradient(0f to Color.Black, from to Color.Black, (from + (1f - from) * 0.55f) to Color.Transparent))
            colorEffects(emptyList())
        }
    }
    Box(
        modifier
            .fillMaxWidth()
            .height(height)
            // A thin strip of a big page: a smaller copy of what is under it is enough to blur.
            .then(if (blur) Modifier.hazeBlur(HazeInput.Sources(haze), style, performanceMode = dev.chrisbanes.haze.HazePerformanceMode.Performance) else Modifier)
            .drawBehind {
                val top = solid.toPx()
                if (top > 0f) drawRect(page, size = androidx.compose.ui.geometry.Size(size.width, top))
                val a = shown.value
                if (a > 0f) drawRect(brush, alpha = a)
            },
    )
}

/**
 * The system's blur of what is behind this window (a sheet's or a dialog's), for glass in it:
 * Android 12 and newer, where the system has it turned on (not in battery saver, not on a TV or a
 * phone with little memory). Set once, at its full radius, as the window first composes, so it
 * is there from the first frame; it goes with the window. Returns whether it is on, so the glass
 * can be clearer.
 */
@Composable
fun windowBlur(): Boolean {
    val allowed = blurAllowed(large = true)
    val view = LocalView.current
    val window = remember(view) {
        generateSequence(view.parent) { it.parent }.filterIsInstance<DialogWindowProvider>().firstOrNull()?.window
    }
    if (!allowed || window == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return false
    return windowBlur31(window)
}

@RequiresApi(Build.VERSION_CODES.S)
@Composable
private fun windowBlur31(window: android.view.Window): Boolean {
    val manager = remember(window) { window.windowManager }
    var enabled by remember { mutableStateOf(manager.isCrossWindowBlurEnabled) }
    val radius = with(LocalDensity.current) { 22.dp.roundToPx() }
    // How the window dimmed the page before (a dialog does; a sheet draws its own shade).
    val plain = remember(window) { window.attributes.let { (it.flags and android.view.WindowManager.LayoutParams.FLAG_DIM_BEHIND != 0) to it.dimAmount } }
    // Once as the window opens, and again only if the system turns its blur on or off (battery
    // saver) meanwhile: never at each frame.
    DisposableEffect(window, enabled) {
        val flags = android.view.WindowManager.LayoutParams.FLAG_BLUR_BEHIND or android.view.WindowManager.LayoutParams.FLAG_DIM_BEHIND
        val (dimmed, dim) = plain
        window.attributes = window.attributes.apply {
            if (enabled) {
                // The system draws the blur with the window's dim, and not at all with no dim: a
                // faint one at least. The page shows through the blur: a lighter shade than a
                // dialog's plain dim.
                this.flags = this.flags or flags
                dimAmount = if (dimmed) minOf(dim, 0.3f) else 0.04f
                blurBehindRadius = radius
            } else {
                this.flags = if (dimmed) this.flags and android.view.WindowManager.LayoutParams.FLAG_BLUR_BEHIND.inv() else this.flags and flags.inv()
                dimAmount = dim
                blurBehindRadius = 0
            }
        }
        onDispose {}
    }
    DisposableEffect(manager) {
        val listener = java.util.function.Consumer<Boolean> { enabled = it }
        manager.addCrossWindowBlurEnabledListener(listener)
        onDispose { manager.removeCrossWindowBlurEnabledListener(listener) }
    }
    return enabled
}

/**
 * How see-through a sheet's or a dialog's glass is, over the blurred page; solid without it.
 * It clears as the window opens, and turns solid again as it goes (`shown` false), so a closing
 * sheet never shows the page sharp through it. The only thing here that animates.
 */
@Composable
private fun windowFill(base: Color, blurred: Boolean, shown: Boolean = true, instant: Boolean = false): Color {
    val clear = blurred && shown
    val alpha by animateFloatAsState(
        sheetFillAlpha(clear),
        // A sheet that opens where its stand-in stood ([GlassSheet]'s `atOnce`) is clear at once,
        // as the stand-in was.
        if (instant && clear) androidx.compose.animation.core.snap() else tween(if (clear) 220 else 120),
        label = "glass fill",
    )
    return base.copy(alpha = alpha)
}

/** How solid a sheet's fill is: see-through over the blurred page, or solid. */
@Composable
private fun sheetFillAlpha(clear: Boolean): Float = if (clear) (if (darkPage()) 0.84f else 0.88f) else 1f

/**
 * A [GlassSheet]'s look, drawn in the app's own window, for what stands in for a sheet before it
 * opens: the player's Up next card, which rises under the finger and becomes the Up next sheet
 * where it stops. What is under it (the player's backdrop, `LocalHaze`) blurred as the sheet's
 * window blurs it, the sheet's see-through fill over that, `art`'s colour faintly from the left,
 * and the edge light along its top and down its sides (none along the foot, the screen's).
 * Where it cannot blur, the sheet's solid fill. The Material style: Material's sheet colour.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Modifier.sheetStandIn(shape: Shape, art: String?): Modifier {
    val scheme = MaterialTheme.colorScheme
    if (materialStyle()) return this.clip(shape).background(BottomSheetDefaults.ContainerColor)
    val dark = darkPage()
    val haze = LocalHaze.current
    val blur = haze != null && blurAllowed(large = true)
    val cover = glassCover(art).takeIf { art != null }
    val back = scheme.background
    val style = remember(back) {
        HazeBlurStyle {
            // The sheet window's blur behind (windowBlur31).
            blurRadius(22.dp)
            noiseFactor(0f)
            backgroundColor(back)
            colorEffects(emptyList())
        }
    }
    return this
        .clip(shape)
        .then(if (blur) Modifier.hazeBlur(HazeInput.Sources(haze!!), style, performanceMode = dev.chrisbanes.haze.HazePerformanceMode.Performance) else Modifier)
        .background(scheme.surfaceContainerLow.copy(alpha = sheetFillAlpha(blur)))
        .sheetGlass(shape, dark, cover, 0.dp)
}

/**
 * A sheet from the bottom on glass: the page behind it blurred where the system allows (see
 * [windowBlur]), the sheet's fill clear enough to show it, and the edge light along its top and
 * down its sides. Elsewhere, the sheet's usual solid fill with the edge light. A song's, an
 * album's, or a playlist's sheet passes its cover (`art`): its colour comes in faintly from the
 * left, as the dock's does (DESIGN.md › Glass).
 *
 * It never has a second top: Material's sheet, grown to the screen's top, drew its fill up under
 * the status bar and put its handle (where the glass starts) below it. Here the sheet's content
 * is held short of that: a sheet taller than the screen stops a little under the status bar and
 * scrolls inside, so above its round top there is only the dimmed page. `maxWidth`: how wide it
 * may be (Material's 640 dp unless a sheet asks for more).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun GlassSheet(
    onDismissRequest: () -> Unit,
    sheetState: SheetState = rememberModalBottomSheetState(),
    art: String? = null,
    maxWidth: androidx.compose.ui.unit.Dp = BottomSheetDefaults.SheetMaxWidth,
    /**
     * Opens where it stands, with no slide and no fade (its shade, its fill): what stood in for it
     * there ([sheetStandIn], the player's Up next card) has risen to its place. It leaves as any
     * sheet does.
     */
    atOnce: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    if (materialStyle()) return MaterialSheet(onDismissRequest, sheetState, maxWidth, atOnce, content)
    var blurred by remember { mutableStateOf(false) }
    val opening = sheetOpening(atOnce, sheetState)
    val shape = BottomSheetDefaults.ExpandedShape
    val shown = sheetState.targetValue != SheetValue.Hidden
    val cover = glassCover(art).takeIf { art != null }
    // Past the foot of the tallest sheet: the screen's height.
    val reach = with(LocalDensity.current) { androidx.compose.ui.platform.LocalWindowInfo.current.containerSize.height.toDp() }
    val dark = darkPage()
    // The tallest the content may be: the screen less the status bar (and a cut-out), a small
    // gap, the handle's row, and the foot's bars, which the sheet keeps clear inside it.
    val density = LocalDensity.current
    val topBars = with(density) { androidx.compose.foundation.layout.WindowInsets.safeDrawing.getTop(density).toDp() }
    val footBars = with(density) { androidx.compose.foundation.layout.WindowInsets.safeDrawing.getBottom(density).toDp() }
    var handle by remember { mutableStateOf(48.dp) }
    val tallest = (reach - topBars - 8.dp - handle - footBars).coerceAtLeast(120.dp)
    // Reduce motion: the sheet comes and goes at once, with no slide; its shade still fades.
    StillSheetMotion(reduceMotion() || opening, shade = opening) {
    ModalBottomSheet(
        onDismissRequest = onDismissRequest,
        sheetState = sheetState,
        sheetMaxWidth = maxWidth,
        shape = shape,
        containerColor = windowFill(MaterialTheme.colorScheme.surfaceContainerLow, blurred, shown, instant = atOnce),
        // Set, not derived: Material takes the text's colour from `contentColorFor(containerColor)`,
        // and the see-through fill is no colour of the scheme, so that gave the sheet window's
        // default, black: dark words on the dark glass wherever the page behind was blurred.
        contentColor = MaterialTheme.colorScheme.onSurface,
        // No room kept for the status bar inside the sheet: it never reaches it (see `tallest`).
        contentWindowInsets = { androidx.compose.foundation.layout.WindowInsets.safeDrawing.only(androidx.compose.foundation.layout.WindowInsetsSides.Bottom) },
        // The glass's tint and edge light are drawn from the handle's row, which moves with the
        // sheet: the sheet's own outer box is not where the sheet shows as it slides.
        dragHandle = {
            Box(
                Modifier
                    .fillMaxWidth()
                    .onSizeChanged { with(density) { it.height.toDp() }.let { h -> if (h != handle) handle = h } }
                    .sheetGlass(shape, dark, cover, reach),
                contentAlignment = androidx.compose.ui.Alignment.Center,
            ) {
                BottomSheetDefaults.DragHandle()
            }
        },
    ) {
        val on = windowBlur()
        SideEffect { blurred = on }
        Column(Modifier.fillMaxWidth().heightIn(max = tallest)) { content() }
    }
    }
}

/**
 * Material's sheet slides by the theme's motion (its spatial specs, and the fast effects spec for
 * leaving). With Reduce motion, those are snaps, so it shows and goes without moving. `shade`:
 * its shade comes at once too (a sheet opening where its stand-in stood). Always the same frame
 * round the sheet, so a change of `still` while it is open does not build the sheet anew.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun StillSheetMotion(still: Boolean, shade: Boolean = false, content: @Composable () -> Unit) {
    val base = MaterialTheme.motionScheme
    val snaps = remember(base, shade) {
        object : androidx.compose.material3.MotionScheme by base {
            override fun <T> defaultSpatialSpec(): androidx.compose.animation.core.FiniteAnimationSpec<T> = androidx.compose.animation.core.snap()
            override fun <T> fastSpatialSpec(): androidx.compose.animation.core.FiniteAnimationSpec<T> = androidx.compose.animation.core.snap()
            override fun <T> slowSpatialSpec(): androidx.compose.animation.core.FiniteAnimationSpec<T> = androidx.compose.animation.core.snap()
            override fun <T> fastEffectsSpec(): androidx.compose.animation.core.FiniteAnimationSpec<T> = androidx.compose.animation.core.snap()
            override fun <T> defaultEffectsSpec(): androidx.compose.animation.core.FiniteAnimationSpec<T> = if (shade) androidx.compose.animation.core.snap() else base.defaultEffectsSpec()
            override fun <T> slowEffectsSpec(): androidx.compose.animation.core.FiniteAnimationSpec<T> = if (shade) androidx.compose.animation.core.snap() else base.slowEffectsSpec()
        }
    }
    MaterialTheme(
        colorScheme = MaterialTheme.colorScheme,
        motionScheme = if (still) snaps else base,
        shapes = MaterialTheme.shapes,
        typography = MaterialTheme.typography,
        content = content,
    )
}

/**
 * Whether a sheet asked to open `atOnce` is still opening: until it has first stood open. Then it
 * moves as any sheet (it slides away).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun sheetOpening(atOnce: Boolean, state: SheetState): Boolean {
    var opened by remember { mutableStateOf(false) }
    if (!opened && atOnce && state.currentValue != SheetValue.Hidden && state.currentValue == state.targetValue) {
        SideEffect { opened = true }
    }
    return atOnce && !opened
}

/**
 * Material's dialog on glass (see [GlassSheet]): the page behind it blurred where the system
 * allows, its fill clear enough to show it, and the edge light.
 */
@Composable
fun GlassAlertDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    dismissButton: (@Composable () -> Unit)? = null,
    icon: (@Composable () -> Unit)? = null,
    title: (@Composable () -> Unit)? = null,
    text: (@Composable () -> Unit)? = null,
    properties: DialogProperties = DialogProperties(),
) {
    if (materialStyle()) return MaterialAlertDialog(onDismissRequest, confirmButton, modifier, dismissButton, icon, title, text, properties)
    var blurred by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(28.dp)
    AlertDialog(
        onDismissRequest = onDismissRequest,
        // The blur is set from inside the dialog's own window: the button row is always there.
        confirmButton = {
            val on = windowBlur()
            SideEffect { blurred = on }
            confirmButton()
        },
        modifier = modifier.edgeLight(shape, darkPage()),
        dismissButton = dismissButton,
        icon = icon,
        title = title,
        text = text,
        shape = shape,
        containerColor = windowFill(MaterialTheme.colorScheme.surfaceContainerHigh, blurred),
        properties = properties,
    )
}

/** A menu's corners (sort, view, and the like). */
val MenuShape = RoundedCornerShape(18.dp)

/**
 * A small dropdown menu with the glass's edge light. A menu is its own small window that the
 * page's blur does not reach, and the system's blur behind it would blur the whole screen for a
 * few rows, so its fill stays solid.
 */
@Composable
fun GlassMenu(
    expanded: Boolean,
    onDismissRequest: () -> Unit,
    modifier: Modifier = Modifier,
    offset: DpOffset = DpOffset(0.dp, 0.dp),
    content: @Composable ColumnScope.() -> Unit,
) {
    if (materialStyle()) return MaterialMenu(expanded, onDismissRequest, modifier, offset, content)
    DropdownMenu(
        expanded = expanded,
        onDismissRequest = onDismissRequest,
        modifier = modifier.edgeLight(MenuShape, darkPage()),
        offset = offset,
        shape = MenuShape,
        containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        content = content,
    )
}

/**
 * The sign that shows when a page is pulled down to read the library again: a small disc of
 * glass with a thin ring in the accent. The ring fills as the page is pulled, and turns while
 * the library is read. Needle's own, in place of Material's indicator.
 */
@Composable
fun androidx.compose.foundation.layout.BoxScope.PullGlass(
    state: androidx.compose.material3.pulltorefresh.PullToRefreshState,
    refreshing: Boolean,
) {
    val pulled = state.distanceFraction.coerceIn(0f, 1f)
    val shown = androidx.compose.animation.core.animateFloatAsState(if (refreshing) 1f else pulled, label = "pull").value
    if (shown <= 0.01f) return
    val turn = if (refreshing) {
        androidx.compose.animation.core.rememberInfiniteTransition(label = "pull-turn").animateFloat(
            0f, 360f,
            androidx.compose.animation.core.infiniteRepeatable(
                androidx.compose.animation.core.tween(900, easing = androidx.compose.animation.core.LinearEasing),
            ),
            label = "pull-angle",
        ).value
    } else 0f
    val accent = MaterialTheme.colorScheme.primary
    val track = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.14f)
    androidx.compose.foundation.layout.Box(
        Modifier
            .align(androidx.compose.ui.Alignment.TopCenter)
            .graphicsLayer {
                // It comes down from above the page's top, growing and fading in with the pull.
                translationY = -44.dp.toPx() + 60.dp.toPx() * shown
                alpha = shown
                scaleX = 0.7f + 0.3f * shown
                scaleY = 0.7f + 0.3f * shown
            }
            .size(40.dp)
            .glass(androidx.compose.foundation.shape.CircleShape, shadow = 8.dp, kind = GlassKind.Icons),
        contentAlignment = androidx.compose.ui.Alignment.Center,
    ) {
        androidx.compose.foundation.Canvas(Modifier.size(20.dp)) {
            val stroke = androidx.compose.ui.graphics.drawscope.Stroke(2.5.dp.toPx(), cap = androidx.compose.ui.graphics.StrokeCap.Round)
            drawArc(track, 0f, 360f, false, style = stroke)
            if (refreshing) drawArc(accent, turn - 90f, 100f, false, style = stroke)
            else drawArc(accent, -90f, 360f * pulled, false, style = stroke)
        }
    }
}
