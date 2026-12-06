package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.Reminder
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.LocalTime
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

class ReminderUseCases(
    private val repository: ReminderRepository,
    private val scheduler: ReminderScheduler,
    private val loadSubject: suspend () -> Subject,
) {
    private val scheduleLock = Mutex()

    suspend fun reminders(): List<Reminder> = repository.load()

    suspend fun setEnabled(checkpointId: CheckpointId, enabled: Boolean): Reminder =
        update(checkpointId) { it.copy(enabled = enabled) }

    suspend fun setTime(checkpointId: CheckpointId, time: LocalTime): Reminder =
        update(checkpointId) { it.copy(time = time) }

    /** Replaces the schedule of one checkpoint, such as after its prompt has fired. */
    suspend fun reschedule(checkpointId: CheckpointId): Boolean = scheduleLock.withLock {
        val reminder = repository.load().firstOrNull { it.checkpointId == checkpointId } ?: return@withLock false
        scheduler.replace(reminder, loadSubject().trackingTimeZone)
        reminder.enabled
    }

    /** Replaces every pending schedule, such as after a reboot or a time-zone change. */
    suspend fun rescheduleAll() = scheduleLock.withLock {
        val zone = loadSubject().trackingTimeZone
        repository.load().forEach { scheduler.replace(it, zone) }
    }

    private suspend fun update(checkpointId: CheckpointId, change: (Reminder) -> Reminder): Reminder = scheduleLock.withLock {
        val current = requireNotNull(repository.load().firstOrNull { it.checkpointId == checkpointId }) {
            "Unknown checkpoint: ${checkpointId.code}"
        }
        val updated = change(current)
        val zone = loadSubject().trackingTimeZone
        repository.save(updated)
        scheduler.replace(updated, zone)
        updated
    }
}
