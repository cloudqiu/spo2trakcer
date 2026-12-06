package io.github.cloudqiu.spo2tracker.domain

import java.math.BigDecimal
import java.time.Instant
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset

private const val MAX_OFFSET_SECONDS = 14 * 60 * 60

@JvmInline
value class SpO2(val tenthsOfPercent: Int) {
    init {
        require(tenthsOfPercent in 0..1000) { "SpO₂ must be between 0 and 100 percent." }
    }

    val percent: BigDecimal
        get() = BigDecimal.valueOf(tenthsOfPercent.toLong(), 1)

    companion object {
        fun fromPercent(percent: BigDecimal): SpO2 {
            require(percent >= BigDecimal.ZERO && percent <= BigDecimal.valueOf(100)) {
                "SpO₂ must be between 0 and 100 percent."
            }
            require(percent.stripTrailingZeros().scale() <= 1) {
                "Use at most one decimal place of SpO₂ precision."
            }
            return SpO2(percent.movePointRight(1).intValueExact())
        }
    }
}

@JvmInline
value class HeartRate(val beatsPerMinute: Int) {
    init {
        require(beatsPerMinute > 0) { "Heart rate must be a positive number of beats per minute." }
    }
}

data class Measurement(
    val spo2: SpO2,
    val heartRate: HeartRate,
    val measuredAt: Instant,
    val enteredTimeZone: ZoneId,
    val enteredOffset: ZoneOffset,
) {
    init {
        requireIanaTimeZone(enteredTimeZone)
        val offsetSeconds = enteredOffset.totalSeconds
        require(offsetSeconds % 60 == 0 && offsetSeconds in -MAX_OFFSET_SECONDS..MAX_OFFSET_SECONDS) {
            "The measurement offset must use whole minutes within 14 hours of UTC."
        }
        require(enteredTimeZone.rules.getOffset(measuredAt) == enteredOffset) {
            "The measurement offset does not match the time zone at that instant."
        }
    }

    companion object {
        fun fromLocalTime(
            spo2: SpO2,
            heartRate: HeartRate,
            measuredAt: LocalDateTime,
            enteredTimeZone: ZoneId,
            enteredOffset: ZoneOffset? = null,
        ): Measurement {
            val validOffsets = enteredTimeZone.rules.getValidOffsets(measuredAt)
            require(validOffsets.isNotEmpty()) { "The measurement time is skipped in this time zone." }
            val offset = enteredOffset ?: requireNotNull(validOffsets.singleOrNull()) {
                "Choose the UTC offset for the repeated local time."
            }
            require(offset in validOffsets) { "The selected offset is invalid for this local time." }
            return Measurement(spo2, heartRate, measuredAt.toInstant(offset), enteredTimeZone, offset)
        }
    }
}
