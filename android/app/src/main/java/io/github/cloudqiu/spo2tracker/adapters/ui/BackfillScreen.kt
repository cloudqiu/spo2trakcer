package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import java.text.NumberFormat
import java.time.LocalDate
import java.time.format.DateTimeFormatter

/**
 * The screen where a caregiver catches up with the days that wait for a reading.
 */
@Composable
internal fun BackfillRoute(
    model: BackfillViewModel,
    onOpenReading: (CheckpointId, LocalDate) -> Unit,
    onBack: () -> Unit,
) {
    val state by model.state.collectAsStateWithLifecycle()
    LifecycleResumeEffect(model) {
        model.refresh()
        onPauseOrDispose { }
    }
    BackfillScreen(state, onOpenReading, onBack, model::refresh)
}

@Composable
internal fun BackfillScreen(
    state: BackfillState,
    onOpenReading: (CheckpointId, LocalDate) -> Unit,
    onBack: () -> Unit,
    onRetry: () -> Unit,
) {
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        TrackerHeader(title = stringResource(R.string.backfill_title)) {
            TextButton(
                onClick = onBack,
                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.inverseOnSurface),
            ) { Text(stringResource(R.string.backfill_back)) }
        }
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            when (state) {
                BackfillState.Loading -> Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                    Text(stringResource(R.string.backfill_loading))
                }
                BackfillState.Unavailable -> {
                    Text(stringResource(R.string.backfill_unavailable))
                    OutlinedButton(onClick = onRetry) { Text(stringResource(R.string.retry)) }
                }
                is BackfillState.Ready -> BackfillDays(state, onOpenReading)
            }
        }
    }
}

/**
 * The days that wait for a reading, one row per day.
 */
@Composable
private fun BackfillDays(
    state: BackfillState.Ready,
    onOpenReading: (CheckpointId, LocalDate) -> Unit,
) {
    val locale = LocalConfiguration.current.locales[0]
    val dayFormat = DateTimeFormatter.ofPattern("EEE d MMM", locale)
    Text(
        text = stringResource(
            R.string.backfill_summary,
            state.logged,
            state.expected,
            BACKFILL_WINDOW_DAYS,
        ),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
    Text(
        text = stringResource(R.string.backfill_hint),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        BackfillHeaderRow()
        state.days.forEach { day ->
            BackfillDayRow(day, dayFormat.format(day.date), onOpenReading)
        }
    }
}

/**
 * The name of every checkpoint above its column.
 */
@Composable
private fun BackfillHeaderRow() {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1.5f))
        CheckpointId.entries.forEach { checkpoint ->
            Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                Icon(
                    imageVector = checkpointIcon(checkpoint),
                    contentDescription = checkpointTitle(checkpoint),
                    modifier = Modifier.size(18.dp),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

/**
 * One day with the reading of every checkpoint of that day.
 */
@Composable
private fun BackfillDayRow(
    day: BackfillDay,
    label: String,
    onOpenReading: (CheckpointId, LocalDate) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = label,
            modifier = Modifier.weight(1.5f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodyMedium,
        )
        CheckpointId.entries.forEach { checkpoint ->
            BackfillCell(checkpoint, day, label, onOpenReading, Modifier.weight(1f))
        }
    }
}

/**
 * One checkpoint of one day, with the reading it holds or a gap.
 */
@Composable
private fun BackfillCell(
    checkpoint: CheckpointId,
    day: BackfillDay,
    dayLabel: String,
    onOpenReading: (CheckpointId, LocalDate) -> Unit,
    modifier: Modifier = Modifier,
) {
    val reading = day.reading(checkpoint)
    val colors = MaterialTheme.colorScheme
    val locale = LocalConfiguration.current.locales[0]
    val value = if (reading == null) {
        stringResource(R.string.backfill_no_reading)
    } else {
        val number = NumberFormat.getNumberInstance(locale).format(reading.measurement.spo2.percent)
        stringResource(R.string.spo2_readout, number)
    }
    val description = stringResource(
        R.string.backfill_cell_description,
        checkpointTitle(checkpoint),
        dayLabel,
        value,
    )
    Surface(
        onClick = { onOpenReading(checkpoint, day.date) },
        modifier = modifier
            .testTag("backfill_${day.date}_${checkpoint.code}")
            .semantics { contentDescription = description },
        shape = RoundedCornerShape(10.dp),
        color = if (reading == null) Color.Transparent else colors.primaryContainer,
        contentColor = if (reading == null) colors.onSurfaceVariant else colors.onPrimaryContainer,
        border = if (reading == null) BorderStroke(1.dp, colors.outlineVariant) else null,
    ) {
        Box(Modifier.fillMaxWidth().height(38.dp), contentAlignment = Alignment.Center) {
            Text(
                text = if (reading == null) "–" else value,
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
    }
}

/**
 * The mark of one checkpoint.
 */
private fun checkpointIcon(checkpoint: CheckpointId): ImageVector =
    CheckpointPresentation.entries.first { it.id == checkpoint }.icon
