package fyi.nnx.needle.m3e

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import kotlin.math.abs

/**
 * Whether the morphing bar is folded (rule 7). The shell puts [connection] around every page, so
 * any page's vertical scrolling folds it (finger up) or unfolds it (finger down). It changes
 * only once a scroll has started and gone [threshold], never on a tap, and at most once per
 * scroll: the decision holds until that scroll (and its fling) has ended.
 */
@Stable
class BarFold(private val threshold: Float) {
    var folded by mutableStateOf(false)
        private set

    private var moved = 0f
    private var decided = false

    fun unfold() {
        folded = false
    }

    val connection = object : NestedScrollConnection {
        override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
            if (source == NestedScrollSource.UserInput && !decided && available.y != 0f) {
                moved += available.y
                if (abs(moved) > threshold) {
                    decided = true
                    folded = moved < 0f
                }
            }
            return Offset.Zero
        }

        override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity {
            moved = 0f
            decided = false
            return Velocity.Zero
        }
    }
}

@Composable
fun rememberBarFold(): BarFold {
    val threshold = with(LocalDensity.current) { 24.dp.toPx() }
    return remember(threshold) { BarFold(threshold) }
}
