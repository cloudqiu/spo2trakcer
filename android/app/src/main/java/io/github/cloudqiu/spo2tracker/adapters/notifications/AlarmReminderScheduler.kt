package io.github.cloudqiu.spo2tracker.adapters.notifications

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import io.github.cloudqiu.spo2tracker.application.ReadingClock
import io.github.cloudqiu.spo2tracker.application.ReminderScheduler
import io.github.cloudqiu.spo2tracker.domain.Reminder
import java.time.ZoneId

/**
 * Schedules one inexact daily alarm per checkpoint. Each prompt re-arms its own alarm, and the
 * boot and time receivers rebuild every alarm, so a wall-clock time survives reboots, clock
 * changes and time-zone changes.
 */
class AlarmReminderScheduler(context: Context, private val clock: ReadingClock) : ReminderScheduler {
    private val appContext = context.applicationContext
    private val alarms = appContext.getSystemService(AlarmManager::class.java)

    override fun replace(reminder: Reminder, zone: ZoneId) {
        val pending = PendingIntent.getBroadcast(
            appContext,
            reminder.checkpointId.ordinal,
            ReminderReceiver.reminderIntent(appContext, reminder.checkpointId),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        alarms.cancel(pending)
        if (!reminder.enabled) return
        alarms.setAndAllowWhileIdle(
            AlarmManager.RTC_WAKEUP,
            reminder.nextTrigger(clock.now(), zone).toEpochMilli(),
            pending,
        )
    }
}
