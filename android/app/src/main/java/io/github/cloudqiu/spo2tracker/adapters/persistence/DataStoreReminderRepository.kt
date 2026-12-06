package io.github.cloudqiu.spo2tracker.adapters.persistence

import android.content.Context
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import io.github.cloudqiu.spo2tracker.application.ReminderRepository
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.DefaultReminders
import io.github.cloudqiu.spo2tracker.domain.Reminder
import java.time.LocalTime
import java.time.format.DateTimeParseException
import kotlinx.coroutines.flow.first

private val Context.reminderPreferences by preferencesDataStore("reminder_preferences")

class DataStoreReminderRepository(context: Context) : ReminderRepository {
    private val preferences = context.applicationContext.reminderPreferences

    override suspend fun load(): List<Reminder> {
        val stored = preferences.data.first()
        return DefaultReminders.all.map { fallback ->
            val time = stored[timeKey(fallback.checkpointId)]?.let(::parseTime) ?: fallback.time
            val enabled = stored[enabledKey(fallback.checkpointId)] ?: fallback.enabled
            Reminder(fallback.checkpointId, enabled, time)
        }
    }

    override suspend fun save(reminder: Reminder) {
        preferences.edit { values ->
            values[enabledKey(reminder.checkpointId)] = reminder.enabled
            values[timeKey(reminder.checkpointId)] = reminder.time.toString()
        }
    }

    private fun parseTime(stored: String): LocalTime? = try {
        LocalTime.parse(stored).takeIf { it.second == 0 && it.nano == 0 }
    } catch (_: DateTimeParseException) {
        null
    }

    private fun enabledKey(checkpointId: CheckpointId) = booleanPreferencesKey("enabled_${checkpointId.code}")

    private fun timeKey(checkpointId: CheckpointId) = stringPreferencesKey("time_${checkpointId.code}")
}
