package io.github.cloudqiu.spo2tracker.adapters.ui

import java.time.LocalDate
import java.time.temporal.ChronoUnit.DAYS
import kotlin.math.ceil
import kotlin.math.floor

internal data class HistoryPoint(val dayIndex: Int, val value: Double)
internal data class HistorySegment(val from: HistoryPoint, val through: HistoryPoint)

internal class HistorySeries(from: LocalDate, through: LocalDate, values: Map<LocalDate, Double>) {
    val dayCount = DAYS.between(from, through).toInt() + 1
    val points: List<HistoryPoint> = values.entries
        .filter { it.key in from..through }
        .sortedBy { it.key }
        .map { HistoryPoint(DAYS.between(from, it.key).toInt(), it.value) }

    val segments: List<HistorySegment> = points.zipWithNext()
        .filter { (previous, current) -> current.dayIndex == previous.dayIndex + 1 }
        .map { (previous, current) -> HistorySegment(previous, current) }

    fun bounds(padding: Double, maximum: Double = Double.POSITIVE_INFINITY): ClosedFloatingPointRange<Double> {
        val low = floor(points.minOf { it.value } - padding).coerceAtLeast(0.0)
        val high = ceil(points.maxOf { it.value } + padding).coerceAtMost(maximum)
        return low..high
    }
}
