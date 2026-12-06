package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.Reminder

interface ReminderRepository {
    /** Returns one reminder per checkpoint in checkpoint order, using defaults for unset values. */
    suspend fun load(): List<Reminder>

    suspend fun save(reminder: Reminder)
}
