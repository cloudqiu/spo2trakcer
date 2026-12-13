package io.github.cloudqiu.spo2tracker.adapters.ui

import android.content.Context
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import androidx.test.core.app.ApplicationProvider
import io.github.cloudqiu.spo2tracker.adapters.persistence.RoomReadingRepository
import io.github.cloudqiu.spo2tracker.adapters.persistence.TrackerDatabase
import io.github.cloudqiu.spo2tracker.application.ReadingClock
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
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/**
 * The caregiver catches up with a day that has no reading.
 */
class BackfillTest {
    @get:Rule
    val compose = createComposeRule()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val databaseName = "backfill-test-${UUID.randomUUID()}.db"
    private val database = TrackerDatabase.open(context, databaseName)
    private val subject = Subject(UUID.randomUUID(), ZoneId.of("Asia/Shanghai"))
    private val today = LocalDate.parse("2026-12-06")
    private val yesterday = today.minusDays(1)
    private val clock = ReadingClock { Instant.parse("2026-12-06T05:00:00Z") }
    private val readings = ReadingUseCases(RoomReadingRepository(database), clock)

    @After
    fun closeDatabase() {
        database.close()
        context.deleteDatabase(databaseName)
    }

    @Test
    fun logsAReadingOfAPastDayFromTheGridOfTheDays() {
        openBackfill()

        // The day that waits for a reading offers an empty cell.
        compose.onNodeWithTag("backfill_2026-12-05_morning_quiet").performScrollTo().performClick()

        // The editor opens on that day.
        compose.waitUntil(timeoutMillis = 5_000) {
            compose.onAllNodesWithTag("reading_spo2").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithTag("reading_spo2").performTextReplacement("96")
        compose.onNodeWithTag("reading_pulse").performScrollTo().performTextReplacement("70")
        compose.onNodeWithTag("save_reading").performScrollTo().performClick()

        // The reading belongs to the day that was backfilled, not to today.
        compose.waitUntil(timeoutMillis = 5_000) {
            runBlocking { readings.history(subject, yesterday, yesterday) }.isNotEmpty()
        }
        val stored = runBlocking { readings.history(subject, yesterday, yesterday) }
        assertEquals(1, stored.size)
        assertEquals(yesterday, stored.single().checkpoint.trackingDate)
        assertEquals(CheckpointId.MORNING_QUIET, stored.single().checkpoint.checkpointId)
        assertEquals(SpO2(960), stored.single().measurement.spo2)
        assertEquals(HeartRate(70), stored.single().measurement.heartRate)
        assertEquals(Instant.parse("2026-12-05T05:00:00Z"), stored.single().measurement.measuredAt)

        // The grid shows the reading that was just logged.
        compose.waitUntil(timeoutMillis = 5_000) {
            compose.onAllNodesWithText("96%").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithContentDescription("96%", substring = true).assertIsDisplayed()
    }

    @Test
    fun showsTheReadingOfADayAndTheGapsAroundIt() {
        runBlocking { record(CheckpointId.MORNING_QUIET, yesterday, 975, 67) }

        openBackfill()

        compose.onNodeWithContentDescription("97.5%", substring = true).assertIsDisplayed()
        compose.onNodeWithTag("backfill_2026-12-05_lunchtime").assertIsDisplayed()
    }

    private fun openBackfill() {
        val history = HistoryViewModel(readings, clock) { subject }
        val backfill = BackfillViewModel(readings, clock) { subject }
        compose.setContent {
            TrackerApp(
                today = TodayState.Ready(today, emptyMap()),
                refreshToday = { },
                history = { onBackfill, openReading -> HistoryRoute(history, openReading, onBackfill) },
                backfill = { onBack, openReading -> BackfillRoute(backfill, openReading, onBack) },
            ) { checkpoint, date, close ->
                val editor = viewModel<ReadingEditorViewModel>(
                    factory = viewModelFactory {
                        initializer { ReadingEditorViewModel(checkpoint, date, readings, clock) { subject } }
                    },
                )
                ReadingEditorRoute(checkpoint, date, editor, close)
            }
        }
        compose.onNodeWithTag("tab_history").performClick()
        compose.onNodeWithTag("history_backfill").performScrollTo().performClick()
        compose.waitUntil(timeoutMillis = 5_000) {
            compose.onAllNodesWithTag("backfill_2026-12-05_morning_quiet").fetchSemanticsNodes().isNotEmpty()
        }
    }

    private suspend fun record(checkpoint: CheckpointId, date: LocalDate, spo2: Int, pulse: Int) {
        val time = date.atStartOfDay(subject.trackingTimeZone).plusHours(7)
        readings.capture(
            subject,
            checkpoint,
            Measurement(SpO2(spo2), HeartRate(pulse), time.toInstant(), time.zone, ZoneOffset.ofHours(8)),
        )
    }
}
