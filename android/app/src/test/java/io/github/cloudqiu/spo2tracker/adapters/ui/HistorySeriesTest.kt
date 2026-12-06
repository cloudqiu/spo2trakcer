package io.github.cloudqiu.spo2tracker.adapters.ui

import java.time.LocalDate
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class HistorySeriesTest {
    private val start = LocalDate.parse("2026-12-01")

    @Test
    fun daysWithoutReadingsBreakTheLineWithoutShiftingAnyPoints() {
        val series = HistorySeries(
            start, start.plusDays(6),
            mapOf(start.plusDays(5) to 99.0, start.plusDays(1) to 97.0, start.plusDays(2) to 97.5),
        )

        assertEquals(7, series.dayCount)
        assertEquals(listOf(1, 2, 5), series.points.map { it.dayIndex })
        assertEquals(listOf(HistorySegment(HistoryPoint(1, 97.0), HistoryPoint(2, 97.5))), series.segments)
    }

    @Test
    fun clipsValuesOutsideTheRequestedDates() {
        val series = HistorySeries(
            start, start,
            mapOf(start.minusDays(1) to 70.0, start to 76.0, start.plusDays(1) to 85.0),
        )

        assertEquals(1, series.dayCount)
        assertEquals(listOf(HistoryPoint(0, 76.0)), series.points)
        assertTrue(series.segments.isEmpty())
    }

    @Test
    fun singleReadingsAtEitherSpO2BoundaryLeaveVerticalSpace() {
        val low = HistorySeries(start, start, mapOf(start to 0.0))
        val high = HistorySeries(start, start, mapOf(start to 100.0))

        assertEquals(0.0..1.0, low.bounds(1.0, 100.0))
        assertEquals(99.0..100.0, high.bounds(1.0, 100.0))
    }
}
