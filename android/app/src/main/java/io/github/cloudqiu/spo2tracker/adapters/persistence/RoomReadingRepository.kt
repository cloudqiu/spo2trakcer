package io.github.cloudqiu.spo2tracker.adapters.persistence

import androidx.room.withTransaction
import io.github.cloudqiu.spo2tracker.application.ReadingRepository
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

internal class RoomReadingRepository(private val database: TrackerDatabase) : ReadingRepository {
    private val dao = database.readingDao()

    override suspend fun append(
        revision: ReadingRevision,
        expectedCurrent: ReadingRevision?,
    ): Boolean = database.withTransaction {
        val record = revision.toEntity()
        val current = dao.currentReading(record.subjectId, record.trackingEpochDay, record.checkpointId)
        if (current?.readingId != expectedCurrent?.readingId?.toString() ||
            current?.revision != expectedCurrent?.revision
        ) {
            return@withTransaction false
        }

        dao.insertRevision(record)
        dao.setCurrentReading(
            CurrentReadingEntity(
                subjectId = record.subjectId,
                trackingEpochDay = record.trackingEpochDay,
                checkpointId = record.checkpointId,
                readingId = record.readingId,
                revision = record.revision,
            ),
        )
        dao.insertPendingUpload(PendingUploadEntity(record.readingId, record.revision))
        true
    }

    override suspend fun currentReadings(
        subjectId: UUID,
        from: LocalDate,
        through: LocalDate,
        checkpointId: CheckpointId?,
    ): List<ReadingRevision> =
        dao.currentRevisions(subjectId.toString(), from.toEpochDay(), through.toEpochDay(), checkpointId?.code)
            .map(ReadingRevisionEntity::toDomain)
}

private fun ReadingRevision.toEntity() = ReadingRevisionEntity(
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

private fun ReadingRevisionEntity.toDomain() = ReadingRevision(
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
