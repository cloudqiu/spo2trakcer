package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.CheckpointKey
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.SpO2
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class ReadingUseCasesTest {
    private val subject = Subject(UUID.randomUUID(), ZoneId.of("Asia/Shanghai"))
    private val sunday = LocalDate.parse("2026-12-06")
    private val repository = MemoryReadingRepository()
    private val useCases = ReadingUseCases(repository) { Instant.parse("2026-12-05T17:00:00Z") }

    @Test
    fun checkpointIdsAreStableAndInDailyOrder() {
        assertEquals(
            listOf("morning_quiet", "lunchtime", "movement", "sleep_time"),
            CheckpointId.entries.map { it.code },
        )
    }

    @Test
    fun captureAndTodayUseSubjectDateAcrossUtcMidnight() = runBlocking {
        val reading = useCases.capture(
            subject, CheckpointId.MORNING_QUIET, measurementAt("2026-12-05T23:16:00Z"),
        )

        assertEquals(1, reading.revision)
        assertEquals(CheckpointKey(subject.id, sunday, CheckpointId.MORNING_QUIET), reading.checkpoint)
        assertEquals(listOf(reading), useCases.today(subject))
    }

    @Test
    fun explicitBedtimeDateStaysFixedWhenTheMeasurementIsEdited() = runBlocking {
        val original = useCases.capture(
            subject,
            CheckpointId.SLEEP_TIME,
            measurementAt("2026-12-06T16:20:00Z"),
            trackingDate = sunday,
        )
        val edited = useCases.edit(original, measurementAt("2026-12-06T16:25:00Z", bpm = 68))

        assertEquals(listOf(original, edited), repository.revisions)
        assertEquals(original.readingId, edited.readingId)
        assertEquals(original.checkpoint, edited.checkpoint)
        assertEquals(2, edited.revision)
        assertEquals(Instant.parse("2026-12-06T16:25:00Z"), edited.measurement.measuredAt)
        val travellingSubject = subject.copy(trackingTimeZone = ZoneId.of("Pacific/Auckland"))
        assertEquals(listOf(edited), useCases.history(travellingSubject, sunday, sunday))
    }

    @Test
    fun staleEditAndDuplicateCaptureLeaveCurrentReadingIntact() {
        val measurement = measurementAt("2026-12-06T08:30:00Z")
        val original = runBlocking { useCases.capture(subject, CheckpointId.MOVEMENT, measurement) }
        val latest = runBlocking { useCases.edit(original, measurement.copy(heartRate = HeartRate(87))) }

        val stale = assertThrows(ReadingChangedException::class.java) {
            runBlocking { useCases.edit(original, measurement) }
        }
        assertEquals(original.checkpoint, stale.checkpoint)
        assertThrows(ReadingChangedException::class.java) {
            runBlocking { useCases.capture(subject, CheckpointId.MOVEMENT, measurement) }
        }
        assertEquals(listOf(original, latest), repository.revisions)
    }

    @Test
    fun historyIsScopedToSubjectRangeAndOptionalCheckpoint() = runBlocking {
        val saturday = sunday.minusDays(1)
        val measurement = measurementAt("2026-12-06T04:00:00Z")
        val lunch = useCases.capture(subject, CheckpointId.LUNCHTIME, measurement)
        val morning = useCases.capture(subject, CheckpointId.MORNING_QUIET, measurement)
        val prior = useCases.capture(subject, CheckpointId.MORNING_QUIET, measurement, saturday)
        val otherSubject = useCases.capture(
            subject.copy(id = UUID.randomUUID()), CheckpointId.MORNING_QUIET, measurement,
        )

        assertNotEquals(morning.readingId, otherSubject.readingId)
        assertEquals(listOf(morning, lunch, prior), useCases.history(subject, saturday, sunday))
        assertEquals(
            listOf(morning, prior),
            useCases.history(subject, saturday, sunday, CheckpointId.MORNING_QUIET),
        )
    }

    @Test
    fun rejectsAnInvertedHistoryRange() {
        assertThrows(IllegalArgumentException::class.java) {
            runBlocking { useCases.history(subject, sunday, sunday.minusDays(1)) }
        }
    }

    private fun measurementAt(instant: String, bpm: Int = 67): Measurement =
        Measurement(SpO2(975), HeartRate(bpm), Instant.parse(instant), ZoneId.of("UTC"), ZoneOffset.UTC)

    private class MemoryReadingRepository : ReadingRepository {
        val revisions = mutableListOf<ReadingRevision>()
        private val current = mutableMapOf<CheckpointKey, ReadingRevision>()

        override suspend fun append(revision: ReadingRevision, expectedCurrent: ReadingRevision?): Boolean {
            if (current[revision.checkpoint] != expectedCurrent) return false
            revisions += revision
            current[revision.checkpoint] = revision
            return true
        }

        override suspend fun currentReadings(
            subjectId: UUID,
            from: LocalDate,
            through: LocalDate,
            checkpointId: CheckpointId?,
        ): List<ReadingRevision> = current.values.filter {
            it.checkpoint.subjectId == subjectId &&
                it.checkpoint.trackingDate in from..through &&
                (checkpointId == null || it.checkpoint.checkpointId == checkpointId)
        }
    }
}
