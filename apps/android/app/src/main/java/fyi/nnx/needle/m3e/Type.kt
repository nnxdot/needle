package fyi.nnx.needle.m3e

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.ui.titleFamilyFor
import fyi.nnx.needle.ui.textFamilyFor
import androidx.compose.material3.Typography
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import fyi.nnx.needle.R

/**
 * Needle M3E's type (M3E.md rule 5): Google Sans Flex, shipped in the app (res/font, OFL licence
 * in assets/licenses). One variable font file; each weight and width is a setting of its axes.
 */
@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
object M3Type {
    private fun flex(weight: Int, width: Float = 100f) = Font(
        R.font.google_sans_flex,
        weight = FontWeight(weight),
        variationSettings = FontVariation.Settings(FontVariation.weight(weight), FontVariation.width(width)),
    )

    /** Google Sans Flex at its normal width, 400 to 800. */
    val Flex = FontFamily(flex(400), flex(500), flex(600), flex(650), flex(700), flex(800))

    /** The wide axis (wdth 151), for the year story's big numbers and nothing else. */
    val Wide = FontFamily(flex(600, 151f), flex(700, 151f), flex(800, 151f), flex(900, 151f))

    /** Even-width figures, so times and counts never jitter as they change. */
    const val TabularFeatures = "tnum"

    private fun style(size: Int, line: Int, weight: Int, tracking: TextUnit = 0.em) = TextStyle(
        fontFamily = Flex,
        fontWeight = FontWeight(weight),
        fontSize = size.sp,
        lineHeight = line.sp,
        letterSpacing = tracking,
    )

    /**
     * Material's scale in Google Sans Flex. headlineMedium is the one page title at 30 sp
     * (MediumFlexibleTopAppBar uses it expanded, titleLarge folded).
     */
    val typography = Typography(
        displayLarge = style(57, 64, 700, (-0.02).em),
        displayMedium = style(45, 52, 700, (-0.015).em),
        displaySmall = style(36, 44, 700, (-0.01).em),
        headlineLarge = style(32, 40, 700, (-0.01).em),
        headlineMedium = style(30, 38, 700, (-0.01).em),
        headlineSmall = style(24, 32, 650),
        titleLarge = style(20, 28, 650),
        titleMedium = style(16, 24, 600),
        titleSmall = style(14, 20, 600),
        bodyLarge = style(16, 24, 400),
        bodyMedium = style(14, 20, 400),
        bodySmall = style(12, 16, 400),
        labelLarge = style(14, 20, 600),
        labelMedium = style(12, 16, 600),
        labelSmall = style(11, 16, 600),
    )
}

/** This style with even-width figures (times, counts, the speed). */
/** Changing Material typography must not replace a listener's Glass font choices. */
internal object MaterialFonts {
    const val Default = "google_sans_flex"
    private val prefs = NeedleApp.instance.getSharedPreferences("material_fonts", android.content.Context.MODE_PRIVATE)
    var title by mutableStateOf(prefs.getString("title", null) ?: Default)
        private set
    var text by mutableStateOf(prefs.getString("body", null) ?: Default)
        private set

    fun select(heading: Boolean, id: String) {
        if (heading) title = id else text = id
        prefs.edit().putString(if (heading) "title" else "body", id).apply()
    }

    fun family(heading: Boolean, id: String) = when {
        id == Default -> M3Type.Flex
        heading -> titleFamilyFor(id)
        else -> textFamilyFor(id)
    }

    fun typography(): Typography = with(M3Type.typography) {
        if (title == Default && text == Default) return this
        val h = family(true, title)
        val t = family(false, text)
        copy(
            displayLarge = displayLarge.copy(fontFamily = h),
            displayMedium = displayMedium.copy(fontFamily = h),
            displaySmall = displaySmall.copy(fontFamily = h),
            headlineLarge = headlineLarge.copy(fontFamily = h),
            headlineMedium = headlineMedium.copy(fontFamily = h),
            headlineSmall = headlineSmall.copy(fontFamily = h),
            titleLarge = titleLarge.copy(fontFamily = h),
            titleMedium = titleMedium.copy(fontFamily = t),
            titleSmall = titleSmall.copy(fontFamily = t),
            bodyLarge = bodyLarge.copy(fontFamily = t),
            bodyMedium = bodyMedium.copy(fontFamily = t),
            bodySmall = bodySmall.copy(fontFamily = t),
            labelLarge = labelLarge.copy(fontFamily = t),
            labelMedium = labelMedium.copy(fontFamily = t),
            labelSmall = labelSmall.copy(fontFamily = t),
        )
    }
}

val TextStyle.tabular: TextStyle get() = copy(fontFeatureSettings = M3Type.TabularFeatures)

/** This style in the wide axis (the year story's numbers). */
val TextStyle.wide: TextStyle get() = copy(fontFamily = M3Type.Wide, fontFeatureSettings = M3Type.TabularFeatures)
