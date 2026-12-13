package io.github.cloudqiu.spo2tracker.adapters.ui

import android.content.Context
import android.view.View
import android.widget.TimePicker
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import androidx.test.core.app.ApplicationProvider
import androidx.test.espresso.Espresso.onView
import androidx.test.espresso.UiController
import androidx.test.espresso.ViewAction
import androidx.test.espresso.action.ViewActions.click
import androidx.test.espresso.matcher.RootMatchers.isDialog
import androidx.test.espresso.matcher.ViewMatchers.isAssignableFrom
import androidx.test.espresso.matcher.ViewMatchers.withText
import io.github.cloudqiu.spo2tracker.adapters.persistence.RoomReadingRepository
import io.github.cloudqiu.spo2tracker.adapters.persistence.TrackerDatabase
import io.github.cloudqiu.spo2tracker.application.ReadingClock
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.SpO2
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.Instant
import java.time.ZoneId
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.hamcrest.Matcher
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class ReadingEntryTest {
    @get:Rule
    val compose = createComposeRule()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val databaseName = "reading-entry-test-${UUID.randomUUID()}.db"
    private val database = TrackerDatabase.open(context, databaseName)
    private val subject = Subject(UUID.randomUUID(), ZoneId.of("Asia/Shanghai"))
    private val clock = ReadingClock { Instant.parse("2026-12-05T23:16:00Z") }
    private val readings = ReadingUseCases(RoomReadingRepository(database), clock)

    @After
    fun closeDatabase() {
        database.close()
        context.deleteDatabase(databaseName)
    }

    @Test
    fun validatesThenSavesAndEditsOneOfflineReadingThroughToday() {
        val today = TodayViewModel(readings, clock) { subject }
        compose.setContent {
            val state = today.state.collectAsStateWithLifecycle().value
            TrackerApp(state, today::refresh, history = { _, _ -> }) { checkpoint, date, close ->
                val editor = viewModel<ReadingEditorViewModel>(
                    factory = viewModelFactory {
                        initializer { ReadingEditorViewModel(checkpoint, date, readings, clock) { subject } }
                    },
                )
                ReadingEditorRoute(checkpoint, date, editor, close)
            }
        }

        openMorningCheckpoint()
        compose.onNodeWithText("Log reading").assertIsDisplayed()
        compose.onNodeWithTag("reading_spo2").performTextReplacement("101")
        save()
        compose.onNodeWithText("Enter 0–100 with up to one decimal place.").performScrollTo().assertIsDisplayed()
        assertTrue(runBlocking { readings.today(subject).isEmpty() })

        compose.onNodeWithTag("reading_spo2").performScrollTo().performTextReplacement("97.5")
        compose.onNodeWithTag("reading_pulse").performScrollTo().performTextReplacement("67")
        compose.onNodeWithTag("reading_measurement_time").performScrollTo().performClick()
        onView(isAssignableFrom(TimePicker::class.java)).inRoot(isDialog()).perform(SelectTime(8, 45))
        onView(withText(android.R.string.ok)).inRoot(isDialog()).perform(click())
        save()

        waitForText("97.5%")
        compose.onNodeWithText("67 bpm").assertIsDisplayed()
        compose.onNodeWithText("1 of 4 checkpoints logged").assertIsDisplayed()
        val original = runBlocking { readings.today(subject).single() }
        assertEquals(SpO2(975), original.measurement.spo2)
        assertEquals(Instant.parse("2026-12-06T00:45:00Z"), original.measurement.measuredAt)

        openMorningCheckpoint()
        compose.onNodeWithText("Edit reading").assertIsDisplayed()
        compose.onNodeWithTag("reading_pulse").performTextReplacement("68")
        save()

        waitForText("68 bpm")
        val edited = runBlocking { readings.today(subject).single() }
        assertEquals(original.readingId, edited.readingId)
        assertEquals(original.checkpoint, edited.checkpoint)
        assertEquals(original.measurement.measuredAt, edited.measurement.measuredAt)
        assertEquals(2, edited.revision)
        assertEquals(HeartRate(68), edited.measurement.heartRate)
    }

    private fun openMorningCheckpoint() {
        compose.waitUntil(timeoutMillis = 5_000) {
            compose.onAllNodesWithTag("checkpoint_morning_quiet").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithTag("checkpoint_morning_quiet").performClick()
        compose.waitUntil(timeoutMillis = 5_000) {
            compose.onAllNodesWithTag("reading_spo2").fetchSemanticsNodes().isNotEmpty()
        }
    }

    private fun save() = compose.onNodeWithTag("save_reading").performScrollTo().performClick()

    private fun waitForText(text: String) = compose.waitUntil(timeoutMillis = 5_000) {
        compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    }

    private class SelectTime(private val hour: Int, private val minute: Int) : ViewAction {
        override fun getConstraints(): Matcher<View> = isAssignableFrom(TimePicker::class.java)

        override fun getDescription(): String = "Choose $hour:$minute"

        override fun perform(uiController: UiController, view: View) {
            (view as TimePicker).hour = hour
            view.minute = minute
            uiController.loopMainThreadUntilIdle()
        }
    }
}
