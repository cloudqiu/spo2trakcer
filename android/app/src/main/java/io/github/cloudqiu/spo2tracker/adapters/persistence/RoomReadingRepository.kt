package io.github.cloudqiu.spo2tracker.adapters.persistence

import androidx.room.withTransaction
import io.github.cloudqiu.spo2tracker.application.ReadingRepository
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import java.time.LocalDate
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
