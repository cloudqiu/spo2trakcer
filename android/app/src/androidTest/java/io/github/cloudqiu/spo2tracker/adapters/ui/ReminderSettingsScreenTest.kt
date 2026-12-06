package io.github.cloudqiu.spo2tracker.adapters.ui

import android.Manifest
import android.content.Context
import android.os.Build
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import androidx.test.platform.app.InstrumentationRegistry
import io.github.cloudqiu.spo2tracker.application.ReminderRepository
import io.github.cloudqiu.spo2tracker.application.ReminderScheduler
import io.github.cloudqiu.spo2tracker.application.ReminderUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.DefaultReminders
import io.github.cloudqiu.spo2tracker.domain.Reminder
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.ZoneId
import java.util.UUID
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

class ReminderSettingsScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val subject = Subject(UUID.randomUUID(), ZoneId.of("Asia/Shanghai"))
    private val repository = MemoryReminderRepository()
    private val scheduler = RecordingScheduler()
    private val useCases = ReminderUseCases(repository, scheduler) { subject }

    @Before
    fun allowNotifications() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            InstrumentationRegistry.getInstrumentation().uiAutomation.grantRuntimePermission(
                ApplicationProvider.getApplicationContext<Context>().packageName,
                Manifest.permission.POST_NOTIFICATIONS,
            )
        }
    }

    @Test
    fun eachReminderTogglesIndependently() {
        val model = ReminderSettingsViewModel(useCases)
        compose.setContent { ReminderSettingsRoute(model) }
        awaitReminders(model)

        CheckpointId.entries.forEach { checkpoint ->
            compose.onNodeWithTag("reminder_switch_${checkpoint.code}").assertIsOff()
        }

        compose.onNodeWithTag("reminder_switch_lunchtime").performClick()
        compose.waitUntil(timeoutMillis = 5_000) { enabled(CheckpointId.LUNCHTIME, model) }

        compose.onNodeWithTag("reminder_switch_lunchtime").assertIsOn()
        compose.onNodeWithTag("reminder_switch_morning_quiet").assertIsOff()
        compose.onNodeWithTag("reminder_switch_movement").assertIsOff()
        compose.onNodeWithTag("reminder_switch_sleep_time").assertIsOff()
        assertEquals(
            listOf(CheckpointId.LUNCHTIME),
            scheduler.replacements.filter { it.first.enabled }.map { it.first.checkpointId },
        )
    }

    private fun awaitReminders(model: ReminderSettingsViewModel) = compose.waitUntil(timeoutMillis = 5_000) {
        model.state.value is ReminderSettingsState.Ready
    }

    private fun enabled(checkpoint: CheckpointId, model: ReminderSettingsViewModel): Boolean =
        (model.state.value as? ReminderSettingsState.Ready)
            ?.reminders
            ?.any { it.checkpointId == checkpoint && it.enabled } == true

    private class MemoryReminderRepository : ReminderRepository {
        private val stored = mutableMapOf<CheckpointId, Reminder>()

        override suspend fun load(): List<Reminder> = DefaultReminders.all.map { stored[it.checkpointId] ?: it }

        override suspend fun save(reminder: Reminder) {
            stored[reminder.checkpointId] = reminder
        }
    }

    private class RecordingScheduler : ReminderScheduler {
        val replacements = mutableListOf<Pair<Reminder, ZoneId>>()

        override fun replace(reminder: Reminder, zone: ZoneId) {
            replacements += reminder to zone
        }
    }
}
