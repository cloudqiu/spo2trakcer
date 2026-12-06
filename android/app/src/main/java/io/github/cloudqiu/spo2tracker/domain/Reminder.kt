package io.github.cloudqiu.spo2tracker.domain

import java.time.Instant
import java.time.LocalTime
import java.time.ZoneId

/**
 * A configurable local prompt for one checkpoint. [time] is a wall-clock time in the subject's
 * tracking time zone and uses whole minutes.
 */
data class Reminder(
    val checkpointId: CheckpointId,
    val enabled: Boolean,
    val time: LocalTime,
) {
    init {
        require(time.second == 0 && time.nano == 0) { "Reminder times use whole minutes." }
    }

    fun nextTrigger(after: Instant, zone: ZoneId): Instant {
        val date = after.atZone(zone).toLocalDate()
        val today = date.atTime(time).atZone(zone).toInstant()
        return if (today.isAfter(after)) today else date.plusDays(1).atTime(time).atZone(zone).toInstant()
    }
}

/** The reminders a phone starts with: one per checkpoint, disabled, at these default times. */
object DefaultReminders {
    val all: List<Reminder> = listOf(
        Reminder(CheckpointId.MORNING_QUIET, enabled = false, time = LocalTime.of(7, 0)),
        Reminder(CheckpointId.LUNCHTIME, enabled = false, time = LocalTime.of(12, 30)),
        Reminder(CheckpointId.MOVEMENT, enabled = false, time = LocalTime.of(17, 0)),
        Reminder(CheckpointId.SLEEP_TIME, enabled = false, time = LocalTime.of(21, 30)),
    )
}
