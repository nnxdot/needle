package fyi.nnx.needle

import fyi.nnx.needle.m3e.ArtworkPolicy
import fyi.nnx.needle.m3e.badgeRadius
import fyi.nnx.needle.m3e.player.CoverStyle
import fyi.nnx.needle.m3e.withArtwork
import fyi.nnx.needle.m3e.player.compactButtons
import androidx.compose.material3.darkColorScheme
import androidx.compose.ui.graphics.Color
import fyi.nnx.needle.m3e.adaptive.SheetBounds
import fyi.nnx.needle.m3e.adaptive.sheetBounds
import fyi.nnx.needle.m3e.adaptive.playerPaneWidth
import fyi.nnx.needle.m3e.player.PlayerUi
import fyi.nnx.needle.m3e.library.shelfSide
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.M3Nav
import fyi.nnx.needle.m3e.M3Tab
import fyi.nnx.needle.m3e.adaptive.Fold
import fyi.nnx.needle.m3e.adaptive.Layout
import fyi.nnx.needle.m3e.adaptive.layoutFor
import fyi.nnx.needle.m3e.player.Look
import fyi.nnx.needle.m3e.player.PlayerSection
import fyi.nnx.needle.m3e.player.Tool
import fyi.nnx.needle.m3e.player.hasSection
import fyi.nnx.needle.ui.AppPillTools
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.UiStyle
import fyi.nnx.needle.ui.chosenButtons
import fyi.nnx.needle.ui.collectionLength
import fyi.nnx.needle.ui.orderedTools
import fyi.nnx.needle.ui.toolAvailable
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MaterialParityTest {
    @Test fun materialIsTheHandheldDefaultAndSavedChoicesWin() {
        for (unset in listOf(null, "", "unknown")) {
            assertEquals(UiStyle.Material, UiStyle.of(unset))
            assertEquals(UiStyle.Glass, UiStyle.of(unset, tv = true))
        }
        for (style in UiStyle.entries) {
            assertEquals(style, UiStyle.of(style.id))
            assertEquals(style, UiStyle.of(style.id, tv = true))
        }
    }

    @Test fun coverColoursFollowThePageAndMiniPlayerSwitchesIndependently() {
        val policy = ArtworkPolicy(custom = false, pinnedAccent = false, covers = false, mini = true, ambient = false)
        assertFalse(policy.useCover(isMini = false, musicActive = false))
        assertTrue(policy.useCover(isMini = true, musicActive = false))
        val reversed = policy.copy(covers = true, mini = false)
        assertTrue(reversed.useCover(isMini = false, musicActive = false))
        assertFalse(reversed.useCover(isMini = true, musicActive = false))
    }

    @Test fun customAndAmbientPalettesCannotBeReplacedByNestedArtwork() {
        val policy = ArtworkPolicy(custom = false, pinnedAccent = true, covers = true, mini = true, ambient = true)
        assertTrue(policy.music)
        assertFalse(policy.copy(custom = true).music)
        for (mini in listOf(true, false)) {
            assertFalse(policy.useCover(mini, musicActive = true))
            assertFalse(policy.copy(custom = true).useCover(mini, musicActive = false))
        }
    }

    @Test fun choosingAnAccentKeepsButtonAndLabelColoursTogether() {
        val base = darkColorScheme(primary = Color.Blue, onPrimary = Color.White, secondaryContainer = Color.Cyan)
        val art = darkColorScheme(primary = Color.Yellow, onPrimary = Color.Black, background = Color.DarkGray)
        val pinned = base.withArtwork(art, pinAccent = true)
        assertEquals(base.primary, pinned.primary)
        assertEquals(base.onPrimary, pinned.onPrimary)
        assertEquals(base.secondaryContainer, pinned.secondaryContainer)
        assertEquals(art.background, pinned.background)
        assertEquals(art, base.withArtwork(art, pinAccent = false))
        assertEquals(base, base.withArtwork(null, pinAccent = true))
    }

    @Test fun coverOnlyPlayerLeavesSquareCornersVisibleInsideTheTrack() {
        assertEquals(20.dp, CoverStyle.Square.badgeRadius())
        assertEquals(CoverStyle.Square.badgeRadius(), CoverStyle.Fill.badgeRadius())
        assertEquals(32.dp, CoverStyle.Round.badgeRadius())
        assertEquals(CoverStyle.Round.badgeRadius(), CoverStyle.Cookie.badgeRadius())
    }

    @Test fun miniPlayerUsesOnlySavedControlsAndPreservesTheirOrder() {
        val custom = listOf("next", "repeat", "play", "previous")
        assertEquals(listOf("play"), compactButtons(custom, 1))
        assertEquals(listOf("next", "play"), compactButtons(custom, 2))
        assertEquals(listOf("next", "play", "previous"), compactButtons(custom, 3))
        assertEquals(listOf("play", "repeat"), compactButtons(listOf("repeat"), 2))
        assertEquals(listOf("play"), compactButtons(listOf("play", "lyrics"), 3))
    }

    @Test fun bottomSheetsRespectBothEdgesOfAnAsymmetricHinge() {
        val window = DpSize(740.dp, 820.dp)
        val book = Fold(false, 330.dp, 350.dp)
        assertEquals(SheetBounds((-205).dp, 330.dp, 820.dp), sheetBounds(window, book, true))
        assertEquals(SheetBounds(175.dp, 390.dp, 820.dp), sheetBounds(window, book, false))
        val tabletop = Fold(true, 380.dp, 400.dp)
        assertEquals(SheetBounds(0.dp, 740.dp, 420.dp), sheetBounds(window, tabletop, true))
    }

    @Test fun coversFitThePaneAndTheTabletPlayerLeavesRoomForBrowsing() {
        assertEquals(146.dp, shelfSide(336.dp))
        assertEquals(131.dp, shelfSide(592.dp))
        assertEquals(344.dp, playerPaneWidth(1000.dp))
        assertEquals(440.dp, playerPaneWidth(1600.dp))
    }

    @Test fun floatingShortcutsToggleWithoutSwitchingThePlayerSection() {
        val player = PlayerUi("record")
        for (tool in listOf(Tool.Lyrics, Tool.UpNext)) {
            player.toggleFloatingTool(tool)
            assertEquals(tool, player.floatingTool)
            assertFalse(player.open)
            assertEquals(PlayerSection.Playing, player.section)
            player.toggleFloatingTool(tool)
            assertEquals(null, player.floatingTool)
            assertEquals(Look.Record, player.look)
        }
    }

    @Test fun switchingAndDismissingFloatingToolsPreservesTheSavedLook() {
        val player = PlayerUi("lyrics")
        player.toggleFloatingTool(Tool.Lyrics)
        player.toggleFloatingTool(Tool.UpNext)
        assertEquals(Tool.UpNext, player.floatingTool)
        player.dismissFloatingTool()
        assertEquals(null, player.floatingTool)
        assertEquals(PlayerSection.Lyrics, player.section)
        player.toggleFloatingTool(Tool.UpNext)
        player.show()
        assertTrue(player.open)
        assertEquals(null, player.floatingTool)
        player.close()
        assertEquals(PlayerSection.Lyrics, player.section)
    }

    @Test fun resizingTransfersTheFloatingToolOnlyToADedicatedPane() {
        val player = PlayerUi("record")
        player.toggleFloatingTool(Tool.UpNext)
        player.dismissFloatingTool(moveToPane = true)
        assertEquals(null, player.floatingTool)
        assertEquals(PlayerSection.Queue, player.section)
        assertFalse(player.open)
    }

    @Test fun playerTabsOwnTheirToolsAndLeaveTheSavedLookAlone() {
        assertEquals(listOf(Tool.Lyrics, Tool.UpNext), Tool.entries.filter { it.hasSection })
        assertEquals(PlayerSection.Lyrics, PlayerSection.forLook(Look.Lyrics))
        assertEquals(PlayerSection.Playing, PlayerSection.forLook(Look.Record))
        assertEquals(PlayerSection.Queue, PlayerSection.forTool(Tool.UpNext))
        assertEquals(PlayerSection.Lyrics, PlayerSection.forTool(Tool.Lyrics))
        assertEquals(Look.Cover, PlayerSection.Playing.displayLook(Look.Lyrics))
        assertEquals(Look.Lyrics, PlayerSection.Lyrics.displayLook(Look.Record))
        assertEquals(Look.Record, PlayerSection.Playing.displayLook(Look.Record))
    }

    @Test fun shortCollectionsNeverShowZeroMinutes() {
        assertEquals("1 second", collectionLength(1.0))
        assertEquals("25 seconds", collectionLength(25.0))
        assertEquals("25 sec", collectionLength(25.0, compact = true))
        assertEquals("1 minute", collectionLength(60.0))
        assertEquals("1 h 1 min", collectionLength(3660.0))
    }

    @Test fun everyGlassToolHasExactlyOneMaterialAction() {
        assertEquals(AppPillTools.sorted(), Tool.entries.map { it.id }.sorted())
    }

    @Test fun customToolbarRespectsOrderCapacityAndAnEmptySelection() {
        assertEquals(emptyList<String>(), orderedTools(emptyList(), AppPillTools, 4))
        assertEquals(listOf("loop", "queue", "lyrics"),
            orderedTools(listOf("loop", "retired", "queue", "loop", "lyrics", "timing"), AppPillTools, 3))
        assertEquals(listOf("play", "shuffle", "next"), chosenButtons(listOf("shuffle", "next", "shuffle")))
    }

    @Test fun remoteAndVideoToolsUseTheSameRulesInBothInterfaces() {
        assertEquals(setOf("speed", "sound", "timing", "video"),
            AppPillTools.filterNot { toolAvailable(it, computer = true, videoAvailable = false) }.toSet())
        assertTrue(AppPillTools.all { toolAvailable(it, computer = false, videoAvailable = true) })
    }

    @Test fun aVideoDoesNotBecomeTheDefaultLookForAudio() {
        assertEquals(Look.Cover, Look.of("video"))
        assertEquals(Look.Cover, Look.of("unknown"))
        for (look in Look.entries - Look.Video) assertEquals(look, Look.of(look.saved))
    }

    @Test fun tabsRetainTheirOwnStackAndReselectPopsOnlyThatTab() {
        val nav = M3Nav()
        nav.open(Route.History)
        nav.choose(M3Tab.Library)
        nav.open(Route.Artists)
        nav.open(Route.Artist("Hana Mori"))
        nav.open(Route.Artist("Hana Mori"))
        assertTrue(nav.back())
        assertEquals(Route.Artists, nav.current)
        nav.choose(M3Tab.Home)
        assertEquals(Route.History, nav.current)
        nav.choose(M3Tab.Home)
        assertFalse(nav.back())
        nav.choose(M3Tab.Library)
        assertEquals(Route.Artists, nav.current)
    }

    @Test fun splitListReplacesTheDetailWhileBackReturnsToTheList() {
        val nav = M3Nav()
        nav.choose(M3Tab.Library)
        val list = nav.listView()
        list.open(Route.Artist("Hana Mori"))
        list.open(Route.Artist("Mara Quinn"))
        assertEquals(Route.Library, list.current)
        assertEquals(Route.Artist("Mara Quinn"), nav.current)
        assertTrue(nav.back())
        assertEquals(Route.Library, nav.current)
    }

    @Test fun bookPlaybackKeepsBrowsingOnTheLeftIncludingTheCurrentDetail() {
        val nav = M3Nav()
        nav.choose(M3Tab.Library)
        val idle = nav.bookBrowser(hasSong = false)
        idle.open(Route.Artists)
        assertEquals(Route.Library, idle.current)
        val browser = nav.bookBrowser(hasSong = true)
        assertEquals(Route.Artists, browser.current)
        browser.open(Route.Artist("Hana Mori"))
        assertEquals(listOf(Route.Library, Route.Artists, Route.Artist("Hana Mori")), browser.stack)
        assertTrue(browser.back())
        assertEquals(Route.Artists, browser.current)
        assertEquals(Route.Library, nav.bookBrowser(hasSong = false).current)
        assertEquals(Route.Artists, nav.detail)
    }

    @Test fun resizingAndFoldsChooseTheRightPlayerLayout() {
        fun at(width: Int, fold: Fold? = null) = layoutFor(DpSize(width.dp, 760.dp), fold)
        assertEquals(Layout.Phone, at(599))
        assertEquals(Layout.Rail, at(600))
        assertEquals(Layout.Rail, at(999))
        assertEquals(Layout.RailPane, at(1000))
        assertEquals(Layout.Split, at(1100, Fold(false, 540.dp, 560.dp)))
        assertEquals(Layout.Rail, at(700, Fold(false, 150.dp, 160.dp)))
        assertEquals(Layout.Tabletop, at(700, Fold(true, 350.dp, 360.dp)))
        assertEquals(Layout.Tabletop, at(500, Fold(true, 360.dp, 360.dp)))
        assertEquals(Layout.Rail, at(700, Fold(true, 610.dp, 620.dp)))
        assertEquals(Layout.Phone, at(500, Fold(true, 90.dp, 100.dp)))
        assertEquals(Layout.Rail, at(680, Fold(false, 345.dp, 325.dp)))
        assertEquals(Layout.Split, at(680, Fold(false, 340.dp, 340.dp)))
    }
}
