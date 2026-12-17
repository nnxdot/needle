package fyi.nnx.needle.m3e

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.animation.core.tween
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.BoundsTransform
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier

/**
 * The one hero motion (rule 9): the bar's cookie grows into the player's cover. Both cookies use
 * [heroCookie]; the shell provides the shared-transition scope and each side's visibility scope.
 * With Reduce motion nothing is shared: the player simply crossfades.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
val LocalShared = compositionLocalOf<SharedTransitionScope?> { null }

/** The visibility scope of the side a hero cookie is on (the bar, or the player). */
val LocalHeroScope = compositionLocalOf<AnimatedVisibilityScope?> { null }

/** One origin per page host so repeated albums on different shelves never compete. */
internal class AlbumOrigin {
    var tile by mutableStateOf<String?>(null)
    var key by mutableStateOf<String?>(null)
    fun select(id: String, album: String) {
        tile = id
        key = album
    }
}

internal val LocalAlbumOrigin = compositionLocalOf<AlbumOrigin?> { null }
internal val LocalAlbumVisible = compositionLocalOf { true }

@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
internal fun Modifier.albumHero(key: String, tile: String? = null): Modifier {
    val shared = LocalShared.current ?: return this
    val origin = LocalAlbumOrigin.current ?: return this
    if (LocalReduceMotion.current || origin.key != key || (tile != null && tile != origin.tile)) return this
    val visible = LocalAlbumVisible.current
    return with(shared) {
        this@albumHero.sharedElementWithCallerManagedVisibility(
            rememberSharedContentState("album/" + origin.tile),
            visible = visible,
            boundsTransform = { _, _ -> tween(245) },
        )
    }
}

private const val HeroKey = "m3e-playing-cookie"

// Match the player fade. Draw in its own layer so drag and back transforms apply from frame one.
private val HeroBounds = BoundsTransform { _, _ -> tween(260) }

/**
 * Marks the playing cookie that takes part in the hero motion. Only the bar's cookie and the
 * full player's cover use it; never two that show at the same time.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
fun Modifier.heroCookie(): Modifier {
    val shared = LocalShared.current ?: return this
    val scope = LocalHeroScope.current ?: return this
    if (LocalReduceMotion.current) return this
    return with(shared) {
        this@heroCookie.sharedElement(
            rememberSharedContentState(HeroKey),
            scope,
            boundsTransform = HeroBounds,
            renderInOverlayDuringTransition = false,
        )
    }
}
