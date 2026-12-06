package io.github.cloudqiu.spo2tracker.domain

import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.util.UUID

data class Subject(
    val id: UUID,
    val trackingTimeZone: ZoneId,
) {
    init {
        requireIanaTimeZone(trackingTimeZone)
    }

    fun trackingDate(instant: Instant): LocalDate =
        instant.atZone(trackingTimeZone).toLocalDate()
}

private val ianaTimeZoneIds = ZoneId.getAvailableZoneIds()

internal fun requireIanaTimeZone(zone: ZoneId) {
    require(zone.id in ianaTimeZoneIds) { "Use an IANA time-zone ID." }
}
