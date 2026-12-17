package fyi.nnx.needle.m3e.adaptive

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp

internal val LocalBookLeft = compositionLocalOf { false }
internal val LocalWindowSize = compositionLocalOf { DpSize.Zero }

internal data class SheetBounds(val offset: Dp, val width: Dp, val height: Dp)

internal fun sheetBounds(window: DpSize, fold: Fold, list: Boolean): SheetBounds = when {
    fold.tabletop -> SheetBounds(0.dp, window.width, window.height - fold.end)
    list -> SheetBounds((fold.start - window.width) / 2, fold.start, window.height)
    else -> SheetBounds(fold.end / 2, window.width - fold.end, window.height)
}

/** Keep the standard drag handle, scrim and dismissal, but anchor the sheet to one physical leaf. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AdaptiveBottomSheet(
    onDismissRequest: () -> Unit,
    containerColor: Color,
    sheetState: SheetState = rememberModalBottomSheetState(),
    content: @Composable ColumnScope.() -> Unit,
) {
    val fold = LocalFold.current
    val bounds = fold?.let { sheetBounds(LocalWindowSize.current, it, LocalBookLeft.current) }
    val width = BottomSheetDefaults.SheetMaxWidth
    ModalBottomSheet(
        onDismissRequest = onDismissRequest,
        modifier = if (bounds == null) Modifier else Modifier.absoluteOffset(x = bounds.offset),
        sheetMaxWidth = bounds?.let { minOf(width, it.width) } ?: width,
        sheetState = sheetState,
        containerColor = containerColor,
    ) {
        // Constrain the content only. The sheet uses the full window to calculate its bottom anchor.
        if (fold?.tabletop == true && bounds != null) {
            Column(Modifier.fillMaxWidth().heightIn(max = (bounds.height - 84.dp).coerceAtLeast(0.dp)), content = content)
        } else content()
    }
}
