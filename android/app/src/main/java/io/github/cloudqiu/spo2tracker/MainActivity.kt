package io.github.cloudqiu.spo2tracker

import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.appcompat.app.AppCompatActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import io.github.cloudqiu.spo2tracker.adapters.notifications.ReminderCheckpointExtra
import io.github.cloudqiu.spo2tracker.adapters.ui.BackfillRoute
import io.github.cloudqiu.spo2tracker.adapters.ui.BackfillViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.HistoryRoute
import io.github.cloudqiu.spo2tracker.adapters.ui.PairingRoute
import io.github.cloudqiu.spo2tracker.adapters.ui.PairingViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.HistoryViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.ReadingEditorRoute
import io.github.cloudqiu.spo2tracker.adapters.ui.ReadingEditorViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.ReminderSettingsRoute
import io.github.cloudqiu.spo2tracker.adapters.ui.ReminderSettingsViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.TodayViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.TrackerApp
import io.github.cloudqiu.spo2tracker.adapters.ui.TransferViewModel
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import java.time.LocalDate
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

class MainActivity : AppCompatActivity() {
    private companion object {
        /** The longest label the backend accepts. */
        const val MAX_DEVICE_LABEL_LENGTH = 80
    }

    private val reminderTarget = mutableStateOf<Pair<CheckpointId, LocalDate>?>(null)
    private var pendingCheckpoint: CheckpointId? = null
    private var reminderJob: Job? = null
    private val todayModel by viewModels<TodayViewModel> {
        val tracker = application as TrackerApplication
        viewModelFactory {
            initializer { TodayViewModel(tracker.readings, tracker.clock, tracker::localSubject) }
        }
    }
    private val historyModel by viewModels<HistoryViewModel> {
        val tracker = application as TrackerApplication
        viewModelFactory {
            initializer { HistoryViewModel(tracker.readings, tracker.clock, tracker::localSubject) }
        }
    }
    private val backfillModel by viewModels<BackfillViewModel> {
        val tracker = application as TrackerApplication
        viewModelFactory {
            initializer {
                BackfillViewModel(tracker.readings, tracker.clock, loadSubject = tracker::localSubject)
            }
        }
    }
    private val pairingModel by viewModels<PairingViewModel> {
        val tracker = application as TrackerApplication
        viewModelFactory {
            initializer { PairingViewModel(tracker.pairing, deviceLabel()) }
        }
    }
    private val transferModel by viewModels<TransferViewModel> {
        val tracker = application as TrackerApplication
        viewModelFactory {
            initializer { TransferViewModel(tracker.uploads) }
        }
    }
    private val settingsModel by viewModels<ReminderSettingsViewModel> {
        val tracker = application as TrackerApplication
        viewModelFactory {
            initializer { ReminderSettingsViewModel(tracker.reminders) }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT))
        val checkpointCode = if (savedInstanceState == null) {
            intent.getStringExtra(ReminderCheckpointExtra)
        } else {
            savedInstanceState.getString(ReminderCheckpointExtra)
        }
        openReminder(checkpointCode)

        val tracker = application as TrackerApplication
        setContent {
            val transfer by transferModel.state.collectAsStateWithLifecycle()
            TrackerApp(
                today = todayModel.state.collectAsStateWithLifecycle().value,
                refreshToday = todayModel::refresh,
                transfer = transfer,
                onUpload = transferModel::upload,
                refreshTransfer = transferModel::refresh,
                reminderTarget = reminderTarget.value,
                onCheckpointOpened = {
                    reminderTarget.value = null
                    pendingCheckpoint = null
                },
                history = { onBackfill, openReading ->
                    HistoryRoute(historyModel, openReading, onBackfill)
                },
                settings = { onPair ->
                    ReminderSettingsRoute(
                        settingsModel,
                        onPair,
                        transfer,
                        transferModel::upload,
                        transferModel::refresh,
                    )
                },
                pairing = { onBack -> PairingRoute(pairingModel, onBack) },
                backfill = { onBack, openReading -> BackfillRoute(backfillModel, openReading, onBack) },
            ) { checkpoint, date, close ->
                val model = viewModel<ReadingEditorViewModel>(
                    factory = viewModelFactory {
                        initializer {
                            ReadingEditorViewModel(checkpoint, date, tracker.readings, tracker.clock, tracker::localSubject)
                        }
                    },
                )
                ReadingEditorRoute(checkpoint, date, model, close)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        openReminder(intent.getStringExtra(ReminderCheckpointExtra))
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(ReminderCheckpointExtra, pendingCheckpoint?.code)
    }

    /** The name the backend knows this phone by. */
    private fun deviceLabel(): String =
        listOf(Build.MANUFACTURER, Build.MODEL)
            .filter { it.isNotBlank() }
            .distinct()
            .joinToString(" ")
            .ifEmpty { "Phone" }
            .take(MAX_DEVICE_LABEL_LENGTH)

    private fun openReminder(code: String?) {
        val checkpoint = CheckpointId.entries.firstOrNull { it.code == code } ?: return
        val tracker = application as TrackerApplication
        pendingCheckpoint = checkpoint
        reminderTarget.value = null
        reminderJob?.cancel()
        reminderJob = lifecycleScope.launch {
            try {
                val date = tracker.localSubject().trackingDate(tracker.clock.now())
                reminderTarget.value = checkpoint to date
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                pendingCheckpoint = null
            }
        }
    }
}
