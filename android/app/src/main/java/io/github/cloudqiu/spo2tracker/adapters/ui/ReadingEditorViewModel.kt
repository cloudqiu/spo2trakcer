package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.application.ReadingChangedException
import io.github.cloudqiu.spo2tracker.application.ReadingClock
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.SpO2
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.math.BigDecimal
import java.text.DecimalFormat
import java.text.NumberFormat
import java.text.ParsePosition
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.temporal.ChronoUnit
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

internal data class ReadingDraft(
    val spo2: String,
    val pulse: String,
    val measuredAt: LocalDateTime,
    val selectedOffset: ZoneOffset?,
    val trackingDateOverride: LocalDate?,
)

internal data class ReadingErrors(val spo2: Int? = null, val pulse: Int? = null, val time: Int? = null)

internal enum class SaveFailure { STALE_READING, UNAVAILABLE }

internal sealed interface ReadingEditorState {
    data object Loading : ReadingEditorState
    data object Unavailable : ReadingEditorState
    data object Saved : ReadingEditorState

    data class Editing(
        val subject: Subject,
        val original: ReadingRevision?,
        val timeZone: ZoneId,
        val today: LocalDate,
        val draft: ReadingDraft,
        val errors: ReadingErrors = ReadingErrors(),
        val saving: Boolean = false,
        val failure: SaveFailure? = null,
    ) : ReadingEditorState {
        val trackingDate: LocalDate
            get() = original?.checkpoint?.trackingDate ?: draft.trackingDateOverride ?: draft.measuredAt.toLocalDate()

        val validOffsets: List<ZoneOffset>
            get() = timeZone.rules.getValidOffsets(draft.measuredAt)
    }
}

internal class ReadingEditorViewModel(
    private val checkpoint: CheckpointId,
    initialDate: LocalDate,
    private val readings: ReadingUseCases,
    private val clock: ReadingClock,
    private val loadSubject: suspend () -> Subject,
) : ViewModel() {
    private var requestedDate = initialDate
    private var started = false
    private val mutableState = MutableStateFlow<ReadingEditorState>(ReadingEditorState.Loading)
    val state = mutableState.asStateFlow()

    fun start(locale: Locale) {
        if (started) return
        started = true
        load(locale)
    }

    fun load(locale: Locale) {
        val previous = mutableState.value as? ReadingEditorState.Editing
        if (previous?.saving == true) return
        requestedDate = previous?.trackingDate ?: requestedDate
        val date = requestedDate
        mutableState.value = ReadingEditorState.Loading

        viewModelScope.launch {
            mutableState.value = try {
                val subject = loadSubject()
                val original = readings.history(subject, date, date, checkpoint).singleOrNull()
                val measurement = original?.measurement
                val zone = measurement?.enteredTimeZone ?: subject.trackingTimeZone
                val now = clock.now()
                // A day that has passed keeps the time of the moment, so a caregiver who
                // catches up only has to enter the values of that day.
                val measuredAt = measurement?.let { it.measuredAt.atOffset(it.enteredOffset).toLocalDateTime() }
                    ?: LocalDateTime.of(date, LocalTime.ofInstant(now, zone)).truncatedTo(ChronoUnit.MINUTES)
                val numbers = NumberFormat.getNumberInstance(locale).apply { isGroupingUsed = false }
                ReadingEditorState.Editing(
                    subject = subject,
                    original = original,
                    timeZone = zone,
                    today = subject.trackingDate(now),
                    draft = ReadingDraft(
                        spo2 = measurement?.let { numbers.format(it.spo2.percent) }.orEmpty(),
                        pulse = measurement?.heartRate?.beatsPerMinute?.toString().orEmpty(),
                        measuredAt = measuredAt,
                        selectedOffset = measurement?.enteredOffset,
                        trackingDateOverride = date.takeUnless { it == measuredAt.toLocalDate() },
                    ),
                )
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                ReadingEditorState.Unavailable
            }
        }
    }

    fun setSpo2(value: String) = updateDraft { it.copy(spo2 = value) }

    fun setPulse(value: String) = updateDraft { it.copy(pulse = value) }

    fun setMeasurementDate(date: LocalDate) = updateDraft {
        it.copy(measuredAt = LocalDateTime.of(date, it.measuredAt.toLocalTime()))
    }

    fun setMeasurementTime(time: LocalTime) = updateDraft {
        val oldTime = it.measuredAt.toLocalTime()
        val selectedTime = if (time == oldTime.truncatedTo(ChronoUnit.MINUTES)) oldTime else time
        it.copy(measuredAt = LocalDateTime.of(it.measuredAt.toLocalDate(), selectedTime))
    }

    fun setTrackingDate(date: LocalDate?) = updateDraft {
        it.copy(trackingDateOverride = date?.takeUnless { selected -> selected == it.measuredAt.toLocalDate() })
    }

    fun setOffset(offset: ZoneOffset) = updateDraft { it.copy(selectedOffset = offset) }

    fun save(locale: Locale) {
        val current = mutableState.value as? ReadingEditorState.Editing ?: return
        if (current.saving) return

        val spo2 = parsePercent(current.draft.spo2, locale)
        val pulse = current.draft.pulse.trim().toIntOrNull()?.takeIf { it > 0 }?.let(::HeartRate)
        val offsets = current.validOffsets
        val offset = offsets.singleOrNull() ?: current.draft.selectedOffset?.takeIf { it in offsets }
        val timeError = when {
            offsets.isEmpty() -> R.string.error_skipped_time
            offset == null -> R.string.error_choose_offset
            else -> null
        }
        if (spo2 == null || pulse == null || offset == null) {
            mutableState.value = current.copy(errors = ReadingErrors(
                spo2 = R.string.error_spo2.takeIf { spo2 == null },
                pulse = R.string.error_pulse.takeIf { pulse == null },
                time = timeError,
            ))
            return
        }

        val measurement = try {
            Measurement.fromLocalTime(spo2, pulse, current.draft.measuredAt, current.timeZone, offset)
        } catch (_: IllegalArgumentException) {
            mutableState.value = current.copy(errors = ReadingErrors(time = R.string.error_unsupported_time))
            return
        }
        val saving = current.copy(saving = true, failure = null, errors = ReadingErrors())
        mutableState.value = saving
        viewModelScope.launch {
            mutableState.value = try {
                val original = current.original
                if (original == null) {
                    readings.capture(current.subject, checkpoint, measurement, current.trackingDate)
                } else {
                    readings.edit(original, measurement)
                }
                ReadingEditorState.Saved
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: ReadingChangedException) {
                saving.copy(saving = false, failure = SaveFailure.STALE_READING)
            } catch (_: Exception) {
                saving.copy(saving = false, failure = SaveFailure.UNAVAILABLE)
            }
        }
    }

    private fun updateDraft(transform: (ReadingDraft) -> ReadingDraft) {
        val current = mutableState.value as? ReadingEditorState.Editing ?: return
        if (current.saving) return
        val draft = transform(current.draft)
        val validOffsets = current.timeZone.rules.getValidOffsets(draft.measuredAt)
        mutableState.value = current.copy(
            draft = draft.copy(selectedOffset = draft.selectedOffset?.takeIf { it in validOffsets }),
            errors = ReadingErrors(),
            failure = null,
        )
    }
}

private fun parsePercent(input: String, locale: Locale): SpO2? {
    val text = input.trim()
    val parser = NumberFormat.getNumberInstance(locale) as? DecimalFormat ?: return null
    parser.isParseBigDecimal = true
    parser.isGroupingUsed = false
    val position = ParsePosition(0)
    val value = parser.parse(text, position) as? BigDecimal ?: return null
    if (position.index != text.length) return null
    return try {
        SpO2.fromPercent(value)
    } catch (_: IllegalArgumentException) {
        null
    }
}
