package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.CheckpointKey
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.LocalDate
import java.util.UUID

class ReadingUseCases(
    private val repository: ReadingRepository,
    private val clock: ReadingClock,
) {
    suspend fun capture(
        subject: Subject,
        checkpointId: CheckpointId,
        measurement: Measurement,
        trackingDate: LocalDate = subject.trackingDate(measurement.measuredAt),
    ): ReadingRevision {
        val checkpoint = CheckpointKey(subject.id, trackingDate, checkpointId)
        val reading = ReadingRevision(UUID.randomUUID(), checkpoint, revision = 1, measurement)
        return append(reading, expectedCurrent = null)
    }

    suspend fun edit(current: ReadingRevision, measurement: Measurement): ReadingRevision =
        append(current.revise(measurement), expectedCurrent = current)

    suspend fun today(subject: Subject): List<ReadingRevision> {
        val date = subject.trackingDate(clock.now())
        return history(subject, date, date)
    }

    suspend fun history(
        subject: Subject,
        from: LocalDate,
        through: LocalDate,
        checkpointId: CheckpointId? = null,
    ): List<ReadingRevision> {
        require(from <= through) { "The start date must be on or before the end date." }
        return repository.currentReadings(subject.id, from, through, checkpointId)
            .sortedWith(
                compareByDescending<ReadingRevision> { it.checkpoint.trackingDate }
                    .thenBy { it.checkpoint.checkpointId },
            )
    }

    private suspend fun append(
        revision: ReadingRevision,
        expectedCurrent: ReadingRevision?,
    ): ReadingRevision {
        if (!repository.append(revision, expectedCurrent)) {
            throw ReadingChangedException(revision.checkpoint)
        }
        return revision
    }
}

class ReadingChangedException(val checkpoint: CheckpointKey) :
    IllegalStateException("The checkpoint changed. Reload the current reading before saving.")
