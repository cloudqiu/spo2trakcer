package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import java.text.NumberFormat
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.LocalDate

@Composable
internal fun TodayScreen(
    state: TodayState,
    retry: () -> Unit,
    openReading: (CheckpointId, LocalDate) -> Unit,
    transfer: TransferState = TransferState(),
    onUpload: () -> Unit = {},
) {
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        when (state) {
            is TodayState.Ready -> DailyCheckpoints(state, openReading, transfer, onUpload)
            TodayState.Loading -> {
                TrackerHeader(stringResource(R.string.tab_today))
                Row(
                    modifier = Modifier.padding(20.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(modifier = Modifier.size(24.dp), strokeWidth = 2.dp)
                    Text(stringResource(R.string.today_loading))
                }
            }
            TodayState.Unavailable -> {
                TrackerHeader(stringResource(R.string.tab_today))
                Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(R.string.today_unavailable))
                    OutlinedButton(onClick = retry) { Text(stringResource(R.string.retry)) }
                }
            }
        }
    }
}

@Composable
private fun DailyCheckpoints(
    state: TodayState.Ready,
    openReading: (CheckpointId, LocalDate) -> Unit,
    transfer: TransferState,
    onUpload: () -> Unit,
) {
    val locale = LocalConfiguration.current.locales[0]
    val date = DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL).withLocale(locale).format(state.trackingDate)
    val logged = state.readings.size
    TrackerHeader(
        title = stringResource(R.string.tab_today),
        date = date,
        progress = stringResource(R.string.checkpoints_logged, logged, CheckpointId.entries.size),
    )

    val next = CheckpointId.entries.firstOrNull { it !in state.readings }
    Column(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        TransferSection(transfer, onUpload)
        CheckpointId.entries.forEach { checkpoint ->
            CheckpointRow(checkpoint, state.readings[checkpoint], highlighted = checkpoint == next) {
                openReading(checkpoint, state.trackingDate)
            }
        }
    }
}

@Composable
private fun CheckpointRow(
    checkpoint: CheckpointId,
    reading: ReadingRevision?,
    highlighted: Boolean,
    openReading: () -> Unit,
) {
    val label = CheckpointPresentation.entries.first { it.id == checkpoint }
    val colors = MaterialTheme.colorScheme
    val stackValues = LocalDensity.current.fontScale >= 1.4f
    Surface(
        onClick = openReading,
        modifier = Modifier.fillMaxWidth().testTag("checkpoint_${checkpoint.code}"),
        shape = RoundedCornerShape(16.dp),
        color = if (highlighted) colors.primaryContainer else colors.surface,
        border = BorderStroke(1.dp, colors.outlineVariant),
    ) {
        Row(
            modifier = Modifier.heightIn(min = 68.dp).padding(12.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Surface(
                modifier = Modifier.size(36.dp),
                shape = RoundedCornerShape(12.dp),
                color = colors.primaryContainer,
                contentColor = colors.onPrimaryContainer,
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(label.icon, contentDescription = null, modifier = Modifier.size(20.dp))
                }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    text = stringResource(label.title),
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = FontWeight.SemiBold,
                )
                val subtitle = if (reading == null) {
                    stringResource(label.context)
                } else {
                    val measured = reading.measurement
                    val time = DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)
                        .withLocale(LocalConfiguration.current.locales[0])
                        .format(measured.measuredAt.atOffset(measured.enteredOffset))
                    stringResource(R.string.saved_on_phone_at, time)
                }
                Text(subtitle, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                if (stackValues) CheckpointReadout(reading, Alignment.Start)
            }
            if (!stackValues) CheckpointReadout(reading, Alignment.End)
        }
    }
}

@Composable
private fun CheckpointReadout(reading: ReadingRevision?, alignment: Alignment.Horizontal) {
    if (reading == null) {
        Text(
            text = stringResource(R.string.log_reading),
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.primary,
        )
        return
    }

    val number = NumberFormat.getNumberInstance(LocalConfiguration.current.locales[0])
    Column(horizontalAlignment = alignment) {
        Text(
            text = stringResource(R.string.spo2_readout, number.format(reading.measurement.spo2.percent)),
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
        )
        Text(
            text = stringResource(R.string.pulse_readout, number.format(reading.measurement.heartRate.beatsPerMinute)),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
internal fun checkpointTitle(checkpoint: CheckpointId): String = stringResource(checkpointTitleRes(checkpoint))

internal fun checkpointTitleRes(checkpoint: CheckpointId): Int =
    CheckpointPresentation.entries.first { it.id == checkpoint }.title

internal enum class CheckpointPresentation(
    val id: CheckpointId,
    @get:StringRes val title: Int,
    @get:StringRes val context: Int,
    val icon: ImageVector,
) {
    MORNING(CheckpointId.MORNING_QUIET, R.string.checkpoint_morning, R.string.checkpoint_after_waking, TrackerIcons.morning),
    LUNCH(CheckpointId.LUNCHTIME, R.string.checkpoint_lunch, R.string.checkpoint_around_lunch, TrackerIcons.lunch),
    MOVEMENT(CheckpointId.MOVEMENT, R.string.checkpoint_movement, R.string.checkpoint_before_sunset, TrackerIcons.movement),
    SLEEP(CheckpointId.SLEEP_TIME, R.string.checkpoint_sleep, R.string.checkpoint_bedtime, TrackerIcons.sleep),
}
