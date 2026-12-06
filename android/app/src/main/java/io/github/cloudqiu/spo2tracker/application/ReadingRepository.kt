package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import java.time.LocalDate
import java.util.UUID

interface ReadingRepository {
    /**
     * Persists a revision and its pending upload atomically. A null expected revision requires
     * an empty checkpoint. An edit requires the checkpoint's current reading ID and revision
     * to match [expectedCurrent]. A mismatch returns false without changing either record.
     */
    suspend fun append(revision: ReadingRevision, expectedCurrent: ReadingRevision?): Boolean

    /** Returns the current revision per matching checkpoint in the inclusive date range. */
    suspend fun currentReadings(
        subjectId: UUID,
        from: LocalDate,
        through: LocalDate,
        checkpointId: CheckpointId? = null,
    ): List<ReadingRevision>
}
