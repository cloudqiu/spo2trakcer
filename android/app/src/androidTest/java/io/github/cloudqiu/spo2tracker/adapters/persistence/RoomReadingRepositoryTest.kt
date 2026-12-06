package io.github.cloudqiu.spo2tracker.adapters.persistence

import android.content.Context
import android.database.sqlite.SQLiteConstraintException
import androidx.test.core.app.ApplicationProvider
import io.github.cloudqiu.spo2tracker.application.ReadingChangedException
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.SpO2
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.UUID
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class RoomReadingRepositoryTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val databaseName = "readings-test-${UUID.randomUUID()}.db"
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
    fun captureAndEditSurviveDatabaseReopenWithBothUploadEntries() = runBlocking {
        val original = useCases().capture(subject, CheckpointId.SLEEP_TIME, bedtime, trackingDate)
        reopenDatabase()
        assertEquals(listOf(original), history())
        assertEquals(listOf(original.readingId to 1), pendingRevisions())

        val edited = useCases().edit(original, bedtime.copy(heartRate = HeartRate(68)))
        reopenDatabase()

        assertEquals(listOf(edited), history())
        assertEquals(original.readingId, edited.readingId)
        assertEquals(trackingDate, edited.checkpoint.trackingDate)
        assertEquals(listOf(original.readingId to 1, original.readingId to 2), pendingRevisions())
        assertEquals(2, storedRevisionCount())
        assertTrue(useCases().history(subject, trackingDate, trackingDate, CheckpointId.MOVEMENT).isEmpty())
    }

    @Test
    fun failedOutboxInsertRollsBackRevisionAndCurrentPointer() {
        val original = runBlocking {
            useCases().capture(subject, CheckpointId.SLEEP_TIME, bedtime, trackingDate)
        }
        database.openHelper.writableDatabase.execSQL(
            """
            CREATE TRIGGER fail_pending_upload BEFORE INSERT ON pending_uploads
            BEGIN SELECT RAISE(ABORT, 'simulated outbox failure'); END
            """.trimIndent(),
        )
        val updated = bedtime.copy(heartRate = HeartRate(68))

        assertThrows(SQLiteConstraintException::class.java) {
            runBlocking { useCases().edit(original, updated) }
        }

        assertEquals(listOf(original), runBlocking { history() })
        assertEquals(listOf(original.readingId to 1), pendingRevisions())
        assertEquals(1, storedRevisionCount())

        database.openHelper.writableDatabase.execSQL("DROP TRIGGER fail_pending_upload")
        val retried = runBlocking { useCases().edit(original, updated) }
        assertEquals(2, retried.revision)
        assertEquals(listOf(retried), runBlocking { history() })
        assertEquals(listOf(original.readingId to 1, original.readingId to 2), pendingRevisions())
    }

    @Test
    fun competingEditsSaveOnlyOneRevisionAndOneUpload() = runBlocking {
        val readings = useCases()
        val original = readings.capture(subject, CheckpointId.SLEEP_TIME, bedtime, trackingDate)

        val results = listOf(68, 69).map { bpm ->
            async { runCatching { readings.edit(original, bedtime.copy(heartRate = HeartRate(bpm))) } }
        }.awaitAll()

        val saved = results.single { it.isSuccess }.getOrThrow()
        assertTrue(results.single { it.isFailure }.exceptionOrNull() is ReadingChangedException)
        assertEquals(listOf(saved), history())
        assertEquals(listOf(original.readingId to 1, original.readingId to 2), pendingRevisions())
        assertEquals(2, storedRevisionCount())
    }

    private fun useCases() = ReadingUseCases(RoomReadingRepository(database)) { bedtime.measuredAt }

    private suspend fun history() = useCases().history(subject, trackingDate, trackingDate)

    private fun reopenDatabase() {
        database.close()
        database = TrackerDatabase.open(context, databaseName)
    }

    private fun pendingRevisions(): List<Pair<UUID, Int>> =
        database.openHelper.readableDatabase.query(
            "SELECT reading_id, revision FROM pending_uploads ORDER BY reading_id, revision",
        ).use { cursor ->
            buildList {
                while (cursor.moveToNext()) {
                    add(UUID.fromString(cursor.getString(0)) to cursor.getInt(1))
                }
            }
        }

    private fun storedRevisionCount(): Int =
        database.openHelper.readableDatabase.query("SELECT COUNT(*) FROM reading_revisions").use { cursor ->
            check(cursor.moveToFirst())
            cursor.getInt(0)
        }
}
