package io.github.cloudqiu.spo2tracker.domain

import java.math.BigDecimal
import java.time.Instant
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class MeasurementTest {
    private val shanghai = ZoneId.of("Asia/Shanghai")
    private val newYork = ZoneId.of("America/New_York")
    private val spo2 = SpO2(975)
    private val heartRate = HeartRate(67)

    @Test
    fun measuresSpO2InExactTenthsAndRequiresPositiveHeartRate() {
        assertEquals(BigDecimal("97.3"), SpO2.fromPercent(BigDecimal("97.30")).percent)
        assertEquals(SpO2(0), SpO2.fromPercent(BigDecimal.ZERO))
        assertEquals(SpO2(1000), SpO2.fromPercent(BigDecimal("100")))

        assertThrows(IllegalArgumentException::class.java) { SpO2.fromPercent(BigDecimal("97.31")) }
        assertThrows(IllegalArgumentException::class.java) { SpO2.fromPercent(BigDecimal("-0.1")) }
        assertThrows(IllegalArgumentException::class.java) { SpO2(1001) }
        assertThrows(IllegalArgumentException::class.java) { HeartRate(0) }
    }

    @Test
    fun preservesInstantZoneAndOffsetForAnUnambiguousTime() {
        val measurement = Measurement.fromLocalTime(
            spo2, heartRate, LocalDateTime.parse("2026-12-07T00:20"), shanghai,
        )

        assertEquals(Instant.parse("2026-12-06T16:20:00Z"), measurement.measuredAt)
        assertEquals(shanghai, measurement.enteredTimeZone)
        assertEquals(ZoneOffset.ofHours(8), measurement.enteredOffset)
    }

    @Test
    fun rejectsANonexistentLocalTime() {
        assertThrows(IllegalArgumentException::class.java) {
            Measurement.fromLocalTime(
                spo2, heartRate, LocalDateTime.parse("2026-03-08T02:30"), newYork,
            )
        }
    }

    @Test
    fun repeatedLocalTimeRequiresAnExplicitValidOffset() {
        val repeatedTime = LocalDateTime.parse("2026-11-01T01:30")

        assertThrows(IllegalArgumentException::class.java) {
            Measurement.fromLocalTime(spo2, heartRate, repeatedTime, newYork)
        }
        assertThrows(IllegalArgumentException::class.java) {
            Measurement.fromLocalTime(spo2, heartRate, repeatedTime, newYork, ZoneOffset.UTC)
        }
        val earlier = Measurement.fromLocalTime(
            spo2, heartRate, repeatedTime, newYork, ZoneOffset.ofHours(-4),
        )
        val later = Measurement.fromLocalTime(
            spo2, heartRate, repeatedTime, newYork, ZoneOffset.ofHours(-5),
        )

        assertEquals(Instant.parse("2026-11-01T05:30:00Z"), earlier.measuredAt)
        assertEquals(Instant.parse("2026-11-01T06:30:00Z"), later.measuredAt)
    }

    @Test
    fun rejectsMismatchedOffsetsOnAnExistingInstant() {
        assertThrows(IllegalArgumentException::class.java) {
            Measurement(spo2, heartRate, Instant.EPOCH, shanghai, ZoneOffset.UTC)
        }
    }
}
