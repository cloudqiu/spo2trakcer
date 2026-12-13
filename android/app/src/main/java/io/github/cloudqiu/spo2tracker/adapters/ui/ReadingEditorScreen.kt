package io.github.cloudqiu.spo2tracker.adapters.ui

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

@Composable
internal fun ReadingEditorRoute(
    checkpoint: CheckpointId,
    date: LocalDate,
    model: ReadingEditorViewModel,
    close: () -> Unit,
) {
    val locale = LocalConfiguration.current.locales[0]
    val dateFormat = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale)
    val state by model.state.collectAsStateWithLifecycle()
    val currentClose by rememberUpdatedState(close)
    LaunchedEffect(model) { model.start(locale) }
    LaunchedEffect(state) {
        if (state == ReadingEditorState.Saved) currentClose()
    }
    val editing = state as? ReadingEditorState.Editing
    BackHandler(enabled = editing?.saving == true) { }

    Column(Modifier.fillMaxSize().navigationBarsPadding().imePadding().verticalScroll(rememberScrollState())) {
        TrackerHeader(
            title = stringResource(if (editing?.original == null) R.string.editor_log_title else R.string.editor_edit_title),
            date = stringResource(
                R.string.editor_checkpoint_day,
                checkpointTitle(checkpoint),
                dateFormat.format(date),
            ),
        )
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            when (val current = state) {
                ReadingEditorState.Loading -> CircularProgressIndicator(Modifier.size(28.dp), strokeWidth = 2.dp)
                ReadingEditorState.Unavailable -> {
                    Text(stringResource(R.string.error_load_reading))
                    OutlinedButton(onClick = { model.load(locale) }) { Text(stringResource(R.string.retry)) }
                }
                ReadingEditorState.Saved -> Unit
                is ReadingEditorState.Editing -> ReadingFields(current, model)
            }
            if (state != ReadingEditorState.Saved) {
                TextButton(
                    onClick = close,
                    enabled = editing?.saving != true,
                    modifier = Modifier.fillMaxWidth(),
                ) { Text(stringResource(R.string.cancel)) }
            }
        }
    }
}

@Composable
private fun ReadingFields(state: ReadingEditorState.Editing, model: ReadingEditorViewModel) {
    val locale = LocalConfiguration.current.locales[0]
    val context = LocalContext.current
    val focus = LocalFocusManager.current
    val dateFormat = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale)
    val timeFormat = DateTimeFormatter.ofPattern(
        if (DateFormat.is24HourFormat(context)) "HH:mm" else "h:mm a",
        locale,
    )
    val enabled = !state.saving
    val draft = state.draft
    ReadingNumberField(
        label = stringResource(R.string.editor_spo2),
        value = draft.spo2,
        onChange = model::setSpo2,
        keyboard = KeyboardType.Decimal,
        imeAction = ImeAction.Next,
        enabled = enabled,
        error = state.errors.spo2,
        modifier = Modifier.testTag("reading_spo2"),
    )
    ReadingNumberField(
        label = stringResource(R.string.editor_pulse),
        value = draft.pulse,
        onChange = model::setPulse,
        keyboard = KeyboardType.Number,
        imeAction = ImeAction.Done,
        enabled = enabled,
        error = state.errors.pulse,
        modifier = Modifier.testTag("reading_pulse"),
    )

    Text(stringResource(R.string.measurement_time_zone, state.timeZone.id), style = MaterialTheme.typography.bodySmall)
    val measuredDate = draft.measuredAt.toLocalDate()
    val measuredTime = draft.measuredAt.toLocalTime()
    EditorSelector(
        label = stringResource(R.string.measurement_date),
        value = dateFormat.format(measuredDate),
        enabled = enabled,
        tag = "reading_measurement_date",
    ) { showDatePicker(context, measuredDate, state.today, model::setMeasurementDate) }
    EditorSelector(
        label = stringResource(R.string.measurement_time),
        value = timeFormat.format(measuredTime),
        enabled = enabled,
        tag = "reading_measurement_time",
    ) {
        TimePickerDialog(
            context,
            { _, hour, minute -> model.setMeasurementTime(LocalTime.of(hour, minute)) },
            measuredTime.hour,
            measuredTime.minute,
            DateFormat.is24HourFormat(context),
        ).show()
    }

    val offsets = state.validOffsets
    if (offsets.size > 1) {
        Text(stringResource(R.string.choose_occurrence))
        offsets.forEachIndexed { index, offset ->
            FilterChip(
                selected = draft.selectedOffset == offset,
                enabled = enabled,
                onClick = { model.setOffset(offset) },
                label = {
                    val label = if (index == 0) R.string.first_occurrence else R.string.second_occurrence
                    Text(stringResource(label, if (offset.id == "Z") "+00:00" else offset.id))
                },
            )
        }
    }
    state.errors.time?.let { EditorError(it) }

    if (state.original == null) {
        EditorSelector(
            label = stringResource(R.string.tracking_date),
            value = dateFormat.format(state.trackingDate),
            enabled = enabled,
            tag = "reading_tracking_date",
        ) { showDatePicker(context, state.trackingDate, state.today, model::setTrackingDate) }
        if (draft.trackingDateOverride != null) {
            TextButton(onClick = { model.setTrackingDate(null) }, enabled = enabled) {
                Text(stringResource(R.string.use_measurement_date))
            }
        }
    } else {
        Text(
            stringResource(R.string.fixed_tracking_date, dateFormat.format(state.trackingDate)),
            style = MaterialTheme.typography.bodySmall,
        )
    }

    when (state.failure) {
        SaveFailure.STALE_READING -> {
            EditorError(R.string.error_stale_reading)
            OutlinedButton(onClick = { model.load(locale) }) { Text(stringResource(R.string.reload_reading)) }
        }
        SaveFailure.UNAVAILABLE -> EditorError(R.string.error_save_reading)
        null -> Unit
    }
    Button(
        onClick = {
            focus.clearFocus()
            model.save(locale)
        },
        enabled = enabled && state.failure != SaveFailure.STALE_READING,
        modifier = Modifier.fillMaxWidth().testTag("save_reading"),
    ) {
        Text(stringResource(if (state.saving) R.string.saving_reading else R.string.save_reading))
    }
}

@Composable
private fun ReadingNumberField(
    label: String,
    value: String,
    onChange: (String) -> Unit,
    keyboard: KeyboardType,
    imeAction: ImeAction,
    enabled: Boolean,
    error: Int?,
    modifier: Modifier,
) {
    val focus = LocalFocusManager.current
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        modifier = modifier.fillMaxWidth(),
        label = { Text(label) },
        enabled = enabled,
        singleLine = true,
        isError = error != null,
        supportingText = error?.let { { Text(stringResource(it)) } },
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, imeAction = imeAction),
        keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
    )
}

@Composable
private fun EditorSelector(label: String, value: String, enabled: Boolean, tag: String, select: () -> Unit) {
    Column {
        Text(label, style = MaterialTheme.typography.labelLarge)
        OutlinedButton(onClick = select, enabled = enabled, modifier = Modifier.fillMaxWidth().testTag(tag)) {
            Text(value)
        }
    }
}

@Composable
private fun EditorError(message: Int) {
    Text(stringResource(message), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
}

/**
 * Lets the caregiver pick a day, but never a day that has not happened yet.
 */
private fun showDatePicker(
    context: android.content.Context,
    date: LocalDate,
    latest: LocalDate,
    selected: (LocalDate) -> Unit,
) {
    val dialog = DatePickerDialog(
        context,
        { _, year, month, day -> selected(LocalDate.of(year, month + 1, day)) },
        date.year,
        date.monthValue - 1,
        date.dayOfMonth,
    )
    if (date <= latest) {
        dialog.datePicker.maxDate = latest.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
    }
    dialog.show()
}
