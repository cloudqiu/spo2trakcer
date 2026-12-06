package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.annotation.StringRes
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.application.ReadingClock
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.LocalDate
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

internal enum class HistoryRange(val days: Long, @get:StringRes val label: Int) {
    WEEK(7, R.string.history_last_week),
    MONTH(30, R.string.history_last_month),
    QUARTER(90, R.string.history_last_quarter),
}

internal data class HistoryFilters(
    val checkpoint: CheckpointId = CheckpointId.MORNING_QUIET,
    val range: HistoryRange = HistoryRange.WEEK,
)

internal sealed interface HistoryResult {
    data object Loading : HistoryResult
    data object Unavailable : HistoryResult

    data class Loaded(
        val from: LocalDate,
        val through: LocalDate,
        val readings: List<ReadingRevision>,
    ) : HistoryResult
}

internal data class HistoryState(
    val filters: HistoryFilters = HistoryFilters(),
    val result: HistoryResult = HistoryResult.Loading,
)

internal class HistoryViewModel(
    private val readings: ReadingUseCases,
    private val clock: ReadingClock,
    private val loadSubject: suspend () -> Subject,
) : ViewModel() {
    private val mutableState = MutableStateFlow(HistoryState())
    val state = mutableState.asStateFlow()
    private var query: Job? = null

    fun refresh() = load(state.value.filters)

    fun selectCheckpoint(checkpoint: CheckpointId) {
        val filters = state.value.filters
        if (filters.checkpoint != checkpoint) load(filters.copy(checkpoint = checkpoint))
    }

    fun selectRange(range: HistoryRange) {
        val filters = state.value.filters
        if (filters.range != range) load(filters.copy(range = range))
    }

    private fun load(filters: HistoryFilters) {
        query?.cancel()
        mutableState.value = HistoryState(filters)
        query = viewModelScope.launch {
            val result = try {
                val subject = loadSubject()
                val through = subject.trackingDate(clock.now())
                val from = through.minusDays(filters.range.days - 1)
                HistoryResult.Loaded(from, through, readings.history(subject, from, through, filters.checkpoint))
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                HistoryResult.Unavailable
            }
            ensureActive()
            mutableState.value = HistoryState(filters, result)
        }
    }
}
