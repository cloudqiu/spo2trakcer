package io.github.cloudqiu.spo2tracker.adapters.notifications

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import io.github.cloudqiu.spo2tracker.MainActivity
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.TrackerApplication
import io.github.cloudqiu.spo2tracker.adapters.ui.checkpointTitleRes
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

internal const val ReminderAction = "io.github.cloudqiu.spo2tracker.action.REMIND"
internal const val ReminderCheckpointExtra = "checkpoint"
internal const val ReminderChannelId = "reading_reminders"

/** True when the app may post notifications. Reminders stay scheduled when it may not. */
internal fun canPostNotifications(context: Context): Boolean {
    val manager = context.getSystemService(NotificationManager::class.java)
    return manager.areNotificationsEnabled() &&
        manager.getNotificationChannel(ReminderChannelId)?.importance != NotificationManager.IMPORTANCE_NONE &&
        (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)
}

/** Posts the prompt for one checkpoint and links it to that checkpoint's editor. */
class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val checkpoint = intent.getStringExtra(ReminderCheckpointExtra)
            ?.let { code -> CheckpointId.entries.firstOrNull { it.code == code } }
            ?: return
        val appContext = context.applicationContext
        val pending = goAsync()
        CoroutineScope(SupervisorJob() + Dispatchers.Default).launch {
            try {
                if ((appContext as TrackerApplication).reminders.reschedule(checkpoint)) {
                    post(appContext, checkpoint)
                }
            } catch (_: Exception) {
                // The next app start rebuilds the schedule.
            } finally {
                pending.finish()
            }
        }
    }

    private fun post(context: Context, checkpoint: CheckpointId) {
        if (!canPostNotifications(context)) return
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(
                ReminderChannelId,
                context.getString(R.string.reminder_channel_name),
                NotificationManager.IMPORTANCE_DEFAULT,
            ).apply { description = context.getString(R.string.reminder_channel_description) },
        )
        val open = PendingIntent.getActivity(
            context,
            checkpoint.ordinal,
            Intent(context, MainActivity::class.java)
                .setAction("${ReminderAction}.open.${checkpoint.code}")
                .putExtra(ReminderCheckpointExtra, checkpoint.code)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification.Builder(context, ReminderChannelId)
            .setSmallIcon(R.drawable.ic_reminder)
            .setContentTitle(context.getString(R.string.reminder_notification_title, context.getString(checkpointTitleRes(checkpoint))))
            .setContentText(context.getString(R.string.reminder_notification_body))
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        manager.notify(checkpoint.ordinal, notification)
    }

    companion object {
        fun reminderIntent(context: Context, checkpoint: CheckpointId): Intent =
            Intent(context, ReminderReceiver::class.java)
                .setAction(ReminderAction)
                .putExtra(ReminderCheckpointExtra, checkpoint.code)
    }
}

/** Rebuilds every pending schedule after a reboot or a clock or time-zone change. */
class ReminderRescheduleReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val appContext = context.applicationContext
        val pending = goAsync()
        CoroutineScope(SupervisorJob() + Dispatchers.Default).launch {
            try {
                (appContext as TrackerApplication).reminders.rescheduleAll()
            } catch (_: Exception) {
                // The next app start rebuilds the schedule.
            } finally {
                pending.finish()
            }
        }
    }
}
