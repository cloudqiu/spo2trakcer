package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.DefaultReminders
import io.github.cloudqiu.spo2tracker.domain.Reminder
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.Instant
import java.time.LocalTime
import java.time.ZoneId
import java.util.UUID
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class ReminderUseCasesTest {
    private val subject = Subject(UUID.randomUUID(), ZoneId.of("Asia/Shanghai"))
    private val repository = MemoryReminderRepository()
    private val scheduler = RecordingScheduler()
    private val useCases = ReminderUseCases(repository, scheduler) { subject }

    @Test
    fun aNewPhoneStartsWithFourDisabledRemindersInCheckpointOrder() = runBlocking {
        assertEquals(DefaultReminders.all, useCases.reminders())
        assertEquals(CheckpointId.entries.map { it.code }, useCases.reminders().map { it.checkpointId.code })
        assertEquals(emptyList<Reminder>(), repository.saved)
    }

    @Test
    fun enablingOneReminderLeavesTheOthersAlone() = runBlocking {
        useCases.setEnabled(CheckpointId.LUNCHTIME, true)

        val reminders = useCases.reminders()
        assertEquals(listOf(CheckpointId.LUNCHTIME), reminders.filter { it.enabled }.map { it.checkpointId })
        assertEquals(listOf(Reminder(CheckpointId.LUNCHTIME, true, LocalTime.of(12, 30))), scheduler.replacements.map { it.first })
        assertEquals(subject.trackingTimeZone, scheduler.replacements.single().second)
    }

    @Test
    fun changingATimeReplacesTheScheduleAndDisablingClearsIt() = runBlocking {
        useCases.setEnabled(CheckpointId.MORNING_QUIET, true)
        useCases.setTime(CheckpointId.MORNING_QUIET, LocalTime.of(6, 15))
        useCases.setEnabled(CheckpointId.MORNING_QUIET, false)

        assertEquals(
            listOf(
                Reminder(CheckpointId.MORNING_QUIET, true, LocalTime.of(7, 0)),
                Reminder(CheckpointId.MORNING_QUIET, true, LocalTime.of(6, 15)),
                Reminder(CheckpointId.MORNING_QUIET, false, LocalTime.of(6, 15)),
            ),
            scheduler.replacements.map { it.first },
        )
        assertEquals(Reminder(CheckpointId.MORNING_QUIET, false, LocalTime.of(6, 15)), useCases.reminders().first())
    }

    @Test
    fun reschedulingRebuildsEveryScheduleAfterARebootOrTimeZoneChange() = runBlocking {
        useCases.setEnabled(CheckpointId.SLEEP_TIME, true)
        scheduler.replacements.clear()

        useCases.rescheduleAll()

        assertEquals(
            DefaultReminders.all.map { it.copy(enabled = it.checkpointId == CheckpointId.SLEEP_TIME) },
            scheduler.replacements.map { it.first },
        )
        assertEquals(List(CheckpointId.entries.size) { subject.trackingTimeZone }, scheduler.replacements.map { it.second })
    }

    @Test
    fun reschedulingOneCheckpointKeepsTheOthersUntouched() = runBlocking {
        useCases.setEnabled(CheckpointId.MOVEMENT, true)
        scheduler.replacements.clear()

        useCases.reschedule(CheckpointId.MOVEMENT)

        assertEquals(listOf(Reminder(CheckpointId.MOVEMENT, true, LocalTime.of(17, 0))), scheduler.replacements.map { it.first })
    }

    @Test
    fun rejectsReminderTimesThatAreNotWholeMinutes() {
        assertThrows(IllegalArgumentException::class.java) {
            Reminder(CheckpointId.MOVEMENT, true, LocalTime.of(17, 0, 30))
        }
    }

    @Test
    fun nextAlarmUsesTheIntendedWallTimeAfterTheSpringGap() {
        val zone = ZoneId.of("America/New_York")
        val reminder = Reminder(CheckpointId.MORNING_QUIET, true, LocalTime.of(2, 30))
        assertEquals(Instant.parse("2026-03-08T07:30:00Z"), reminder.nextTrigger(Instant.parse("2026-03-08T05:00:00Z"), zone))
        assertEquals(Instant.parse("2026-03-09T06:30:00Z"), reminder.nextTrigger(Instant.parse("2026-03-08T08:00:00Z"), zone))
    }

    @Test
    fun repeatedWallTimeOnlySchedulesTheFirstOccurrence() {
        val zone = ZoneId.of("America/New_York")
        val reminder = Reminder(CheckpointId.MORNING_QUIET, true, LocalTime.of(1, 30))
        assertEquals(Instant.parse("2026-11-01T05:30:00Z"), reminder.nextTrigger(Instant.parse("2026-11-01T05:00:00Z"), zone))
        assertEquals(Instant.parse("2026-11-02T06:30:00Z"), reminder.nextTrigger(Instant.parse("2026-11-01T05:45:00Z"), zone))
    }

    @Test
    fun overlappingChangesKeepBothTheEnabledStateAndTheSelectedTime() = runBlocking {
        val started = CompletableDeferred<Unit>()
        val continueFirst = CompletableDeferred<Unit>()
        val useCases = ReminderUseCases(repository, scheduler) {
            started.complete(Unit)
            continueFirst.await()
            subject
        }
        coroutineScope {
            val enabled = async { useCases.setEnabled(CheckpointId.MOVEMENT, true) }
            started.await()
            val changed = async(start = CoroutineStart.UNDISPATCHED) {
                useCases.setTime(CheckpointId.MOVEMENT, LocalTime.of(16, 30))
            }
            continueFirst.complete(Unit)
            enabled.await()
            changed.await()
        }
        val updated = Reminder(CheckpointId.MOVEMENT, true, LocalTime.of(16, 30))
        assertEquals(updated, useCases.reminders().single { it.checkpointId == CheckpointId.MOVEMENT })
        assertEquals(updated, scheduler.replacements.last().first)
    }

    private class MemoryReminderRepository : ReminderRepository {
        val saved = mutableListOf<Reminder>()
        private val stored = mutableMapOf<CheckpointId, Reminder>()

        override suspend fun load(): List<Reminder> = DefaultReminders.all.map { stored[it.checkpointId] ?: it }

        override suspend fun save(reminder: Reminder) {
            saved += reminder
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
