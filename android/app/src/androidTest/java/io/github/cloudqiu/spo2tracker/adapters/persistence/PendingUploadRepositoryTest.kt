package io.github.cloudqiu.spo2tracker.adapters.persistence

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.ReceiptStatus
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.SpO2
import io.github.cloudqiu.spo2tracker.domain.Subject
import io.github.cloudqiu.spo2tracker.domain.UploadReceipt
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test

/**
 * The readings that wait for the backend and the ones it has taken.
 */
class PendingUploadRepositoryTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val databaseName = "pending-test-${UUID.randomUUID()}.db"
    private val subject = Subject(UUID.randomUUID(), ZoneId.of("Asia/Shanghai"))
    private val trackingDate = LocalDate.parse("2026-12-06")
    private val bedtime = Measurement(
        spo2 = SpO2(975),
        heartRate = HeartRate(67),
        measuredAt = Instant.parse("2026-12-06T16:20:00Z"),
        enteredTimeZone = ZoneId.of("Asia/Shanghai"),
        enteredOffset = ZoneOffset.ofHours(8),
    )
    private lateinit var database: TrackerDatabase

    @Before
    fun openDatabase() {
        database = TrackerDatabase.open(context, databaseName)
    }

    @After
    fun closeDatabase() {
        database.close()
        context.deleteDatabase(databaseName)
    }

    @Test
    fun thePendingReadingsAreTheOnesThatWait() = runBlocking {
        val reading = capture()

        val pending = RoomPendingUploadRepository(database)

        assertEquals(listOf(reading), pending.pending())
        assertEquals(1, pending.pendingCount())
        assertEquals(0, pending.uploadedCount())
    }

    @Test
    fun anAcknowledgedReadingLeavesThePhone() = runBlocking {
        val reading = capture()
        val pending = RoomPendingUploadRepository(database)

        pending.acknowledge(
            listOf(UploadReceipt(reading.readingId, reading.revision, ReceiptStatus.Stored)),
        )

        assertEquals(emptyList<ReadingRevision>(), pending.pending())
        assertEquals(0, pending.pendingCount())
        assertEquals(1, pending.uploadedCount())
    }

    @Test
    fun aRefusedReadingStaysOnThePhone() = runBlocking {
        val reading = capture()
        val pending = RoomPendingUploadRepository(database)

        pending.acknowledge(
            listOf(UploadReceipt(reading.readingId, reading.revision, ReceiptStatus.Rejected)),
        )

        assertEquals(listOf(reading), pending.pending())
        assertEquals(1, pending.pendingCount())
        assertEquals(0, pending.uploadedCount())
    }

    @Test
    fun anEditedReadingWaitsWithBothOfItsRevisions() = runBlocking {
        val reading = capture()
        val edited = readings().edit(reading, bedtime.copy(heartRate = HeartRate(68)))
        val pending = RoomPendingUploadRepository(database)

        assertEquals(listOf(reading, edited), pending.pending())
        assertEquals(1, pending.pendingCount())
    }

    private suspend fun capture(): ReadingRevision =
        readings().capture(subject, CheckpointId.SLEEP_TIME, bedtime, trackingDate)

    private fun readings() = ReadingUseCases(RoomReadingRepository(database)) { bedtime.measuredAt }
}
