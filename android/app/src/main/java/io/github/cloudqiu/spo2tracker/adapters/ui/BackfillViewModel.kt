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

/** How many days the backfill reaches back from today. */
internal const val BACKFILL_WINDOW_DAYS = 30L

/** One day of the backfill with the readings that day holds. */
internal data class BackfillDay(
    val date: LocalDate,
    val readings: Map<CheckpointId, ReadingRevision>,
) {
    /** The reading of one checkpoint of that day, if it has one. */
    fun reading(checkpoint: CheckpointId): ReadingRevision? = readings[checkpoint]

    /** The checkpoints of that day that wait for a reading. */
    val missing: Int get() = CheckpointId.entries.count { it !in readings }
}

internal sealed interface BackfillState {
    data object Loading : BackfillState
    data object Unavailable : BackfillState

    data class Ready(val days: List<BackfillDay>) : BackfillState {
        /** The readings the days hold. */
        val logged: Int get() = days.sumOf { it.readings.size }

        /** The checkpoints the days hold. */
        val expected: Int get() = days.size * CheckpointId.entries.size

        /** The checkpoints that wait for a reading. */
        val missing: Int get() = expected - logged
    }
}

/**
 * The days that wait for a reading, so a caregiver can catch up after a gap.
 *
 * The days come from the readings this phone keeps, so the backfill never offers a day
 * that is in the future and never hides a reading that the phone already holds.
 */
internal class BackfillViewModel(
    private val readings: ReadingUseCases,
    private val clock: ReadingClock,
    private val windowDays: Long = BACKFILL_WINDOW_DAYS,
    private val loadSubject: suspend () -> Subject,
) : ViewModel() {
    private val mutableState = MutableStateFlow<BackfillState>(BackfillState.Loading)
    val state = mutableState.asStateFlow()
    private var query: Job? = null

    /** Loads the days again, for instance after a reading was saved. */
    fun refresh() {
        query?.cancel()
        query = viewModelScope.launch {
            val result = try {
                val subject = loadSubject()
                val through = subject.trackingDate(clock.now())
                val from = through.minusDays(windowDays - 1)
                val found = readings.history(subject, from, through)
                val byDate = found.groupBy { it.checkpoint.trackingDate }
                val days = (0 until windowDays.toInt()).map { offset ->
                    val date = through.minusDays(offset.toLong())
                    BackfillDay(date, byDate[date].orEmpty().associateBy { it.checkpoint.checkpointId })
                }
                BackfillState.Ready(days)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                BackfillState.Unavailable
            }
            mutableState.value = result
        }
    }
}
