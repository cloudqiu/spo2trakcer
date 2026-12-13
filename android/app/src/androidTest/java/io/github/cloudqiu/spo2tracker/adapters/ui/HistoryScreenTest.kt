package io.github.cloudqiu.spo2tracker.adapters.ui

import android.content.Context
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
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
import org.junit.Rule
import org.junit.Test

class HistoryScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val databaseName = "reading-history-test-${UUID.randomUUID()}.db"
    private val database = TrackerDatabase.open(context, databaseName)
    private val subject = Subject(UUID.randomUUID(), ZoneId.of("Asia/Shanghai"))
    private val today = LocalDate.parse("2026-12-06")
    private val clock = ReadingClock { Instant.parse("2026-12-06T05:00:00Z") }
    private val readings = ReadingUseCases(RoomReadingRepository(database), clock)

    @After
    fun closeDatabase() {
        database.close()
        context.deleteDatabase(databaseName)
    }

    @Test
    fun showsPerCheckpointTrendsAndExactValuesAcrossDateRanges() {
        runBlocking {
            record(CheckpointId.MORNING_QUIET, today, 980, 67)
            record(CheckpointId.MORNING_QUIET, today.minusDays(2), 975, 69)
            record(CheckpointId.LUNCHTIME, today, 991, 78)
            record(CheckpointId.LUNCHTIME, today.minusDays(19), 962, 80)
        }
        val model = HistoryViewModel(readings, clock) { subject }
        compose.setContent {
            TrackerApp(
                TodayState.Ready(today, emptyMap()),
                refreshToday = { },
                history = { _, openReading -> HistoryRoute(model, openReading, {}) },
            ) {
                _, _, _ ->
            }
        }

        compose.onNodeWithTag("tab_history").performClick()
        waitForText("97.5%")
        compose.onNodeWithContentDescription(
            "SpO₂ (%) trend. 2 readings across 7 days. Exact values are listed below.",
        ).assertExists()
        compose.onNodeWithContentDescription(
            "Heart rate (bpm) trend. 2 readings across 7 days. Exact values are listed below.",
        ).assertExists()
        compose.onNodeWithText("97.5%").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("69 bpm").performScrollTo().assertIsDisplayed()

        pick("history_checkpoint", "Lunchtime")
        waitForText("99.1%")
        compose.onNodeWithText("97.5%").assertDoesNotExist()
        compose.onNodeWithText("96.2%").assertDoesNotExist()

        pick("history_range", "Last 30 days")
        waitForText("96.2%")
        compose.onNodeWithText("96.2%").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("80 bpm").performScrollTo().assertIsDisplayed()

        pick("history_checkpoint", "Movement")
        waitForText("No readings for this checkpoint in the selected dates.")
        compose.onNodeWithText("96.2%").assertDoesNotExist()
    }

    private suspend fun record(checkpoint: CheckpointId, date: LocalDate, spo2: Int, pulse: Int) {
        val time = date.atStartOfDay(subject.trackingTimeZone).plusHours(7)
        readings.capture(
            subject,
            checkpoint,
            Measurement(SpO2(spo2), HeartRate(pulse), time.toInstant(), time.zone, ZoneOffset.ofHours(8)),
        )
    }

    private fun pick(filter: String, option: String) {
        compose.onNodeWithTag(filter).performScrollTo().performClick()
        compose.onNodeWithText(option).performClick()
    }

    private fun waitForText(text: String) = compose.waitUntil(timeoutMillis = 5_000) {
        compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    }
}
