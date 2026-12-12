package io.github.cloudqiu.spo2tracker.adapters.persistence

import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.CheckpointKey
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.SpO2
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.UUID

/**
 * The translation between a revision of the domain and the row of the database.
 *
 * The wire and the database keep their own shapes, so the translation lives
 * here at the edge of the app.
 */
internal fun ReadingRevision.toEntity() = ReadingRevisionEntity(
    readingId = readingId.toString(),
    revision = revision,
    subjectId = checkpoint.subjectId.toString(),
    trackingEpochDay = checkpoint.trackingDate.toEpochDay(),
    checkpointId = checkpoint.checkpointId.code,
    spo2TenthsPercent = measurement.spo2.tenthsOfPercent,
    heartRateBpm = measurement.heartRate.beatsPerMinute,
    measuredAt = measurement.measuredAt.toString(),
    enteredTimeZone = measurement.enteredTimeZone.id,
    enteredOffsetMinutes = measurement.enteredOffset.totalSeconds / 60,
)

internal fun ReadingRevisionEntity.toDomain() = ReadingRevision(
    readingId = UUID.fromString(readingId),
    checkpoint = CheckpointKey(
        subjectId = UUID.fromString(subjectId),
        trackingDate = LocalDate.ofEpochDay(trackingEpochDay),
        checkpointId = CheckpointId.entries.first { it.code == checkpointId },
    ),
    revision = revision,
    measurement = Measurement(
        spo2 = SpO2(spo2TenthsPercent),
        heartRate = HeartRate(heartRateBpm),
        measuredAt = Instant.parse(measuredAt),
        enteredTimeZone = ZoneId.of(enteredTimeZone),
        enteredOffset = ZoneOffset.ofTotalSeconds(enteredOffsetMinutes * 60),
    ),
)
