package io.github.cloudqiu.spo2tracker.adapters.ui

import android.Manifest
import android.app.TimePickerDialog
import android.os.Build
import android.text.format.DateFormat
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.adapters.localization.AppLanguage
import io.github.cloudqiu.spo2tracker.adapters.localization.applyLanguage
import io.github.cloudqiu.spo2tracker.adapters.localization.contextForLanguage
import io.github.cloudqiu.spo2tracker.adapters.localization.currentLanguage
import io.github.cloudqiu.spo2tracker.adapters.notifications.canPostNotifications
import io.github.cloudqiu.spo2tracker.adapters.notifications.refreshReminderChannel
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.Reminder
import java.time.LocalTime
import java.time.format.DateTimeFormatter

@Composable
internal fun ReminderSettingsRoute(
    model: ReminderSettingsViewModel,
    onPair: () -> Unit = {},
    transfer: TransferState = TransferState(),
    onUpload: () -> Unit = {},
    refreshTransfer: () -> Unit = {},
) {
    val state by model.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    LifecycleResumeEffect(model) {
        model.refresh()
        refreshTransfer()
        onPauseOrDispose { }
    }
    ReminderSettingsScreen(
        state,
        model::refresh,
        model::setEnabled,
        model::setTime,
        onPair,
        transfer,
        onUpload,
        language = currentLanguage(),
        onLanguage = { language ->
            applyLanguage(language)
            refreshReminderChannel(context.contextForLanguage(language))
        },
    )
}

@Composable
internal fun ReminderSettingsScreen(
    state: ReminderSettingsState,
    retry: () -> Unit,
    setEnabled: (CheckpointId, Boolean) -> Unit,
    setTime: (CheckpointId, LocalTime) -> Unit,
    onPair: () -> Unit = {},
    transfer: TransferState = TransferState(),
    onUpload: () -> Unit = {},
    language: AppLanguage = AppLanguage.System,
    onLanguage: (AppLanguage) -> Unit = {},
) {
    val context = LocalContext.current
    val locale = LocalConfiguration.current.locales[0]
    val timeFormat = DateTimeFormatter.ofPattern(
        if (DateFormat.is24HourFormat(context)) "HH:mm" else "h:mm a",
        locale,
    )
    var notificationsAllowed by remember { mutableStateOf(canPostNotifications(context)) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        notificationsAllowed = canPostNotifications(context)
    }
    LifecycleResumeEffect(context) {
        notificationsAllowed = canPostNotifications(context)
        onPauseOrDispose { }
    }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        TrackerHeader(stringResource(R.string.tab_settings))
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.reminders_title),
                modifier = Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = stringResource(R.string.reminders_inexact_note),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
            when (state) {
                ReminderSettingsState.Loading -> Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                    Text(stringResource(R.string.reminders_loading))
                }
                ReminderSettingsState.Unavailable -> {
                    Text(stringResource(R.string.reminders_unavailable))
                    OutlinedButton(onClick = retry) { Text(stringResource(R.string.retry)) }
                }
                is ReminderSettingsState.Ready -> state.reminders.forEach { reminder ->
                    ReminderRow(
                        reminder = reminder,
                        time = timeFormat.format(reminder.time),
                        toggle = { enabled ->
                            if (enabled && !notificationsAllowed && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                                permission.launch(Manifest.permission.POST_NOTIFICATIONS)
                            }
                            setEnabled(reminder.checkpointId, enabled)
                        },
                        changeTime = { setTime(reminder.checkpointId, it) },
                    )
                }
            }
            if (state is ReminderSettingsState.Ready && state.updateFailed) {
                Text(stringResource(R.string.reminder_update_failed), color = MaterialTheme.colorScheme.error)
            }
            if (!notificationsAllowed) {
                Text(
                    text = stringResource(R.string.reminders_notifications_off),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            TransferSection(transfer, onUpload)
            Text(
                text = stringResource(R.string.pairing_title),
                modifier = Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = stringResource(R.string.pairing_settings_note),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
            OutlinedButton(
                onClick = onPair,
                modifier = Modifier.testTag("pair_with_backend"),
            ) { Text(stringResource(R.string.pair_with_backend)) }
            LanguageSection(language, onLanguage)
        }
    }
}

@Composable
private fun ReminderRow(
    reminder: Reminder,
    time: String,
    toggle: (Boolean) -> Unit,
    changeTime: (LocalTime) -> Unit,
) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val title = checkpointTitle(reminder.checkpointId)
    val timeDescription = stringResource(R.string.reminder_time_description, title)
    val toggleDescription = stringResource(R.string.reminder_toggle_description, title)
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(16.dp),
        color = colors.surface,
        border = BorderStroke(1.dp, colors.outlineVariant),
    ) {
        Row(
            modifier = Modifier.padding(12.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(title, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.bodyLarge)
                OutlinedButton(
                    onClick = {
                        TimePickerDialog(
                            context,
                            { _, hour, minute -> changeTime(LocalTime.of(hour, minute)) },
                            reminder.time.hour,
                            reminder.time.minute,
                            DateFormat.is24HourFormat(context),
                        ).show()
                    },
                    modifier = Modifier
                        .testTag("reminder_time_${reminder.checkpointId.code}")
                        .semantics { contentDescription = timeDescription },
                ) { Text(time) }
            }
            Switch(
                checked = reminder.enabled,
                onCheckedChange = toggle,
                modifier = Modifier
                    .testTag("reminder_switch_${reminder.checkpointId.code}")
                    .semantics { contentDescription = toggleDescription },
            )
        }
    }
}
