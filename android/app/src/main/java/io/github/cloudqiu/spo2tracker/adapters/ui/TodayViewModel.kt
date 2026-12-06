package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.cloudqiu.spo2tracker.application.ReadingClock
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.LocalDate
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

internal sealed interface TodayState {
    data object Loading : TodayState
    data object Unavailable : TodayState

    data class Ready(
        val trackingDate: LocalDate,
        val readings: Map<CheckpointId, ReadingRevision>,
    ) : TodayState
}

internal class TodayViewModel(
    private val readings: ReadingUseCases,
    private val clock: ReadingClock,
    private val loadSubject: suspend () -> Subject,
) : ViewModel() {
    private val mutableState = MutableStateFlow<TodayState>(TodayState.Loading)
    val state = mutableState.asStateFlow()
    private var refreshJob: Job? = null

    fun refresh() {
        if (refreshJob?.isActive == true) return
        if (mutableState.value !is TodayState.Ready) mutableState.value = TodayState.Loading
        refreshJob = viewModelScope.launch {
            mutableState.value = try {
                val subject = loadSubject()
                val date = subject.trackingDate(clock.now())
                val results = readings.history(subject, date, date)
                TodayState.Ready(date, results.associateBy { it.checkpoint.checkpointId })
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                TodayState.Unavailable
            }
        }
    }
}
