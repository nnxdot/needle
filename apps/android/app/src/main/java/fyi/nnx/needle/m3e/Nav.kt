package fyi.nnx.needle.m3e

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Search
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.vector.ImageVector
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.routeFrom
import fyi.nnx.needle.ui.routeJson

/**
 * The bar's four tabs (rule 7). Settings is not a tab: it opens from the avatar on Home.
 * The routes are today's `ui.Route` (every page Needle has, M3E-FEATURES.md); M3E draws its own
 * page for each (Routes.kt), so widgets, the tile and Settings links that open a route work here.
 */
enum class M3Tab(val label: String, val icon: ImageVector, val root: Route) {
    Home("Home", Icons.Rounded.Home, Route.Home),
    Library("Library", Icons.Rounded.LibraryMusic, Route.Library),
    Search("Search", Icons.Rounded.Search, Route.Search),
    Radio("Radio", Icons.Rounded.Radio, Route.Radio),
}

/**
 * Where the app is: the open tab, and each tab's own pages (Back goes down the open tab's).
 * Every M3E page gets it as `LocalNav.current`:
 *
 * - `open(route)` opens a page on the open tab (a tab's own first page switches to that tab);
 * - `back()` goes back one page; `backOrNull()` is Back for a page's top bar (null on a tab's first);
 * - `replace(route)` swaps the page on top (a playlist that became its copy).
 */
@Stable
class M3Nav internal constructor(
    private val state: NavState = NavState(),
    /**
     * The list pane of a two-pane split (a foldable open, adaptive/): it shows the open tab's
     * first page, and a page opened from it replaces the detail at the right.
     */
    internal val listPane: Boolean = false,
) {
    var tab: M3Tab
        get() = state.tab
        set(value) { state.tab = value }
    internal val stacks get() = state.stacks

    /** The open tab's pages, its first page first (only the first in a split's list pane). */
    val stack: List<Route> get() = if (listPane) listOf(fullStack.first()) else fullStack

    internal val fullStack: List<Route> get() = stacks[tab] ?: listOf(tab.root)

    /** The page showing. */
    val current: Route get() = stack.last()

    /** The page open over the tab's first page (a split's detail), or null. */
    val detail: Route? get() = fullStack.takeIf { it.size > 1 }?.last()

    fun open(route: Route) {
        M3Tab.entries.firstOrNull { it.root == route }?.let { choose(it, toRoot = false); return }
        // From a split's list: the detail beside it becomes this page.
        if (listPane) {
            val first = fullStack.first()
            if (fullStack != listOf(first, route)) stacks[tab] = listOf(first, route)
            return
        }
        // A second tap while the page comes in does not open it twice.
        if (stack.last() != route) stacks[tab] = stack + route
    }

    fun back(): Boolean {
        val pages = stack
        if (pages.size < 2) return false
        stacks[tab] = pages.dropLast(1)
        return true
    }

    fun backOrNull(): (() -> Unit)? = if (stack.size > 1) ({ back() }) else null

    fun replace(route: Route) {
        val pages = stack
        if (pages.size > 1) stacks[tab] = pages.dropLast(1) + route
    }

    /** A tab: tapping the open tab again goes back to its first page. */
    fun choose(t: M3Tab, toRoot: Boolean = true) {
        if (t == tab && toRoot) stacks[t] = listOf(t.root) else tab = t
    }

    /** The same place, seen from a split's list pane (adaptive/). */
    // Once the player owns the right leaf, the left browser needs its full back stack.
    internal fun bookBrowser(hasSong: Boolean): M3Nav = if (hasSong) this else listView()

    internal fun listView(): M3Nav = M3Nav(state, listPane = true)

    internal companion object {
        /** Kept as text while Android stops Needle in the background (as today's root keeps its stacks). */
        val Saver = Saver<M3Nav, String>(
            save = { nav ->
                org.json.JSONObject().apply {
                    put("tab", nav.tab.name)
                    nav.stacks.forEach { (t, pages) -> put(t.name, org.json.JSONArray(pages.map { routeJson(it) })) }
                }.toString()
            },
            restore = { text ->
                M3Nav().apply {
                    runCatching {
                        val o = org.json.JSONObject(text)
                        tab = M3Tab.valueOf(o.optString("tab", M3Tab.Home.name))
                        M3Tab.entries.forEach { t ->
                            val pages = o.optJSONArray(t.name) ?: return@forEach
                            val read = (0 until pages.length()).map { routeFrom(pages.optJSONObject(it)) }.takeWhile { it != null }.filterNotNull()
                            if (read.firstOrNull() == t.root) stacks[t] = read
                        }
                    }
                }
            },
        )
    }
}

/** What [M3Nav] and its split's list view share. */
@Stable
internal class NavState {
    var tab by mutableStateOf(M3Tab.Home)
    val stacks = mutableStateMapOf<M3Tab, List<Route>>()
}

@Composable
fun rememberM3Nav(showAppearance: Boolean = false): M3Nav = rememberSaveable(saver = M3Nav.Saver) {
    M3Nav().apply {
        if (showAppearance) {
            open(Route.Settings)
            open(Route.SettingsPage(fyi.nnx.needle.ui.SettingsSection.Appearance))
        }
    }
}

val LocalNav = staticCompositionLocalOf<M3Nav> { error("No M3Nav: M3E pages live inside M3Root") }
