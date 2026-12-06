package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.Reminder
import java.time.ZoneId

interface ReminderScheduler {
    /**
     * Replaces the pending schedule for [reminder] in [zone], leaving no schedule for a disabled
     * reminder. Timing is inexact: the platform may delay or batch prompts to save battery.
     */
    fun replace(reminder: Reminder, zone: ZoneId)
}
