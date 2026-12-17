package fyi.nnx.needle

import fyi.nnx.needle.core.HistoryItem
import fyi.nnx.needle.m3e.pages.historyRows
import org.junit.Assert.assertEquals
import org.junit.Test

class MaterialHistoryTest {
    private fun entry(at: Long, counted: Boolean = false, title: String = "One") =
        HistoryItem(null, title, "Artist", "Album", at, if (counted) 100.0 else 4.0, counted)

    @Test fun identicalRecordsAreOnlyShownOnce() {
        val row = historyRows(listOf(entry(102), entry(102))).single()
        assertEquals(1, row.attempts)
        assertEquals(" · skipped", row.summary)
    }

    @Test fun adjacentRestartsKeepTheirOutcomes() {
        val input = listOf(entry(110, true), entry(105), entry(102))
        val row = historyRows(input).single()
        assertEquals(3, row.attempts)
        assertEquals(" · 1 played · 2 skipped", row.summary)
        assertEquals(3, input.size)
        assertEquals(" · skipped ×2", historyRows(input.drop(1)).single().summary)
    }

    @Test fun repeatsAcrossMinutesOrOtherSongsStaySeparate() {
        val input = listOf(entry(120), entry(119), entry(117, title = "Two"), entry(115))
        assertEquals(input, historyRows(input).map { it.item })
    }
}
