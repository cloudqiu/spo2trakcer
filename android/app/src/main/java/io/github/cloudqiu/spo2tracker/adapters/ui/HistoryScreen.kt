package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import java.text.NumberFormat
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

@Composable
internal fun HistoryRoute(
    model: HistoryViewModel,
    openReading: (CheckpointId, LocalDate) -> Unit,
    onBackfill: () -> Unit,
) {
    val state by model.state.collectAsStateWithLifecycle()
    LifecycleResumeEffect(model) {
        model.refresh()
        onPauseOrDispose { }
    }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        TrackerHeader(
            title = stringResource(R.string.tab_history),
            progress = stringResource(R.string.history_local),
        ) {
            TextButton(
                onClick = onBackfill,
                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.inverseOnSurface),
                modifier = Modifier.testTag("history_backfill"),
            ) { Text(stringResource(R.string.history_backfill)) }
        }
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            HistoryFilter(
                label = stringResource(R.string.history_checkpoint),
                selected = state.filters.checkpoint,
                options = CheckpointId.entries,
                tag = "history_checkpoint",
                format = { checkpointTitle(it) },
                select = model::selectCheckpoint,
            )
            HistoryFilter(
                label = stringResource(R.string.history_range),
                selected = state.filters.range,
                options = HistoryRange.entries,
                tag = "history_range",
                format = { stringResource(it.label) },
                select = model::selectRange,
            )

            when (val result = state.result) {
                HistoryResult.Loading -> Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                    Text(stringResource(R.string.history_loading))
                }
                HistoryResult.Unavailable -> {
                    Text(stringResource(R.string.history_unavailable))
                    OutlinedButton(onClick = model::refresh) { Text(stringResource(R.string.retry)) }
                }
                is HistoryResult.Loaded -> HistoryResults(result, openReading)
            }
        }
    }
}

@Composable
private fun <T> HistoryFilter(
    label: String,
    selected: T,
    options: List<T>,
    tag: String,
    format: @Composable (T) -> String,
    select: (T) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(label, style = MaterialTheme.typography.labelLarge)
        Box {
            OutlinedButton(
                onClick = { expanded = true },
                modifier = Modifier.fillMaxWidth().testTag(tag),
            ) {
                Text(format(selected), Modifier.weight(1f))
                Icon(TrackerIcons.chevronDown, contentDescription = null)
            }
            DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                options.forEach { option ->
                    DropdownMenuItem(text = { Text(format(option)) }, onClick = {
                        expanded = false
                        select(option)
                    })
                }
            }
        }
    }
}

@Composable
private fun HistoryResults(
    result: HistoryResult.Loaded,
    openReading: (CheckpointId, LocalDate) -> Unit,
) {
    val locale = LocalConfiguration.current.locales[0]
    val dateFormat = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale)
    Text(
        text = stringResource(R.string.history_date_span, dateFormat.format(result.from), dateFormat.format(result.through)),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
    if (result.readings.isEmpty()) {
        Text(stringResource(R.string.history_empty), style = MaterialTheme.typography.bodyMedium)
        return
    }

    val spo2 = remember(result) {
        HistorySeries(
            result.from, result.through,
            result.readings.associate { it.checkpoint.trackingDate to it.measurement.spo2.percent.toDouble() },
        )
    }
    val pulse = remember(result) {
        HistorySeries(
            result.from, result.through,
            result.readings.associate { it.checkpoint.trackingDate to it.measurement.heartRate.beatsPerMinute.toDouble() },
        )
    }
    ReadingTrendChart(stringResource(R.string.editor_spo2), spo2, spo2.bounds(1.0, 100.0), result.from, result.through)
    ReadingTrendChart(stringResource(R.string.editor_pulse), pulse, pulse.bounds(5.0), result.from, result.through)

    Text(
        text = stringResource(R.string.history_readings),
        modifier = Modifier.semantics { heading() },
        style = MaterialTheme.typography.titleMedium,
    )
    result.readings.forEach { HistoryReadingRow(it, openReading) }
}

@Composable
private fun HistoryReadingRow(
    reading: ReadingRevision,
    openReading: (CheckpointId, LocalDate) -> Unit,
) {
    val locale = LocalConfiguration.current.locales[0]
    val trackingDate = reading.checkpoint.trackingDate
    val measurement = reading.measurement
    val localTime = measurement.measuredAt.atOffset(measurement.enteredOffset)
    val timeFormat = if (localTime.toLocalDate() == trackingDate) {
        DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)
    } else {
        DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT)
    }.withLocale(locale)
    val dateFormat = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale)
    val numbers = NumberFormat.getNumberInstance(locale)
    val colors = MaterialTheme.colorScheme
    Surface(
        onClick = { openReading(reading.checkpoint.checkpointId, trackingDate) },
        modifier = Modifier
            .fillMaxWidth()
            .testTag("history_reading_${trackingDate}_${reading.checkpoint.checkpointId.code}"),
        shape = RoundedCornerShape(16.dp),
        color = colors.surface,
        border = BorderStroke(1.dp, colors.outlineVariant),
    ) {
        Row(
            modifier = Modifier.padding(12.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(dateFormat.format(trackingDate), fontWeight = FontWeight.SemiBold)
                Text(timeFormat.format(localTime), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
            }
            Column(horizontalAlignment = Alignment.End) {
                Text(stringResource(R.string.spo2_readout, numbers.format(measurement.spo2.percent)), fontWeight = FontWeight.SemiBold)
                Text(
                    stringResource(R.string.pulse_readout, numbers.format(measurement.heartRate.beatsPerMinute)),
                    color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}
