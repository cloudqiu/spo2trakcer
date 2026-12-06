package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.cloudqiu.spo2tracker.application.ReminderUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.Reminder
import java.time.LocalTime
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

internal sealed interface ReminderSettingsState {
    data object Loading : ReminderSettingsState
    data object Unavailable : ReminderSettingsState

    data class Ready(val reminders: List<Reminder>, val updateFailed: Boolean = false) : ReminderSettingsState
}

internal class ReminderSettingsViewModel(
    private val reminders: ReminderUseCases,
) : ViewModel() {
    private val mutableState = MutableStateFlow<ReminderSettingsState>(ReminderSettingsState.Loading)
    val state = mutableState.asStateFlow()

    fun refresh() = viewModelScope.launch { load() }

    fun setEnabled(checkpoint: CheckpointId, enabled: Boolean) =
        update { reminders.setEnabled(checkpoint, enabled) }

    fun setTime(checkpoint: CheckpointId, time: LocalTime) =
        update { reminders.setTime(checkpoint, time) }

    private fun update(change: suspend () -> Unit) = viewModelScope.launch {
        val failed = try {
            change()
            false
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            true
        }
        load(failed)
    }

    private suspend fun load(updateFailed: Boolean = false) {
        mutableState.value = try {
            ReminderSettingsState.Ready(reminders.reminders(), updateFailed)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            ReminderSettingsState.Unavailable
        }
    }
}
