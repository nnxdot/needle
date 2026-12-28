package fyi.nnx.needle

import fyi.nnx.needle.ui.songRefreshIds
import fyi.nnx.needle.ui.songWindow
import org.junit.Assert.assertEquals
import org.junit.Test

class SongPagesTest {
    @Test fun visibleRowsAndNeighborsAreBoundedByTheIndex() {
        assertEquals(0 until 0, songWindow(-3, 0, 0))
        assertEquals(0 until 12, songWindow(-3, 6, 12))
        assertEquals(64 until 256, songWindow(133, 140, 50_000))
        assertEquals(64 until 145, songWindow(133, 144, 145))
        assertEquals(0 until 12, songWindow(4_000, 4_015, 12))
        assertEquals(0 until 0, songWindow(4_000, 4_015, 0))
    }

    @Test fun ratingsOnlyRefreshAffectedRowsUnlessSeveralEditsArrivedTogether() {
        val wanted = listOf("a", "b", "c")
        val loaded = setOf("a", "b")
        assertEquals(listOf("c"), songRefreshIds(wanted, loaded, 1, NeedleApp.RatingChange(1, "b")))
        assertEquals(listOf("b", "c"), songRefreshIds(wanted, loaded, 1, NeedleApp.RatingChange(2, "b")))
        assertEquals(listOf("c"), songRefreshIds(wanted, loaded, 1, NeedleApp.RatingChange(2, "d")))
        assertEquals(wanted, songRefreshIds(wanted, loaded, 1, NeedleApp.RatingChange(3, "d")))
        assertEquals(wanted, songRefreshIds(wanted, loaded, 1, NeedleApp.RatingChange(2, null)))
    }
}
