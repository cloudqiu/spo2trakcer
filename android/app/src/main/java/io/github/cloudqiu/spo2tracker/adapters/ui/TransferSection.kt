package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.domain.UploadFailure

/**
 * What the phone knows about the readings it has and has not sent.
 */
@Composable
internal fun TransferSection(
    state: TransferState,
    onUpload: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            text = stringResource(R.string.transfer_title),
            modifier = Modifier.semantics { heading() },
            style = MaterialTheme.typography.titleMedium,
        )
        Text(
            text = stringResource(R.string.transfer_counts, state.pending, state.uploaded),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
        when (val phase = state.phase) {
            TransferPhase.Idle -> Unit
            TransferPhase.Uploading -> Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp)
                Text(stringResource(R.string.transfer_uploading), style = MaterialTheme.typography.bodySmall)
            }
            TransferPhase.Finished -> Text(
                text = stringResource(R.string.transfer_finished),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
            TransferPhase.NotPaired -> Text(
                text = stringResource(R.string.transfer_not_paired),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
            is TransferPhase.Failed -> Text(
                text = transferFailureText(phase.failure),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        OutlinedButton(
            onClick = onUpload,
            enabled = state.phase !is TransferPhase.Uploading,
            modifier = Modifier.testTag("upload_readings"),
        ) { Text(stringResource(R.string.transfer_upload)) }
    }
}

/**
 * The reason a transfer did not happen.
 */
@Composable
private fun transferFailureText(failure: UploadFailure): String = when (failure) {
    UploadFailure.NotPaired -> stringResource(R.string.transfer_not_paired)
    UploadFailure.Unreachable -> stringResource(R.string.transfer_failed_unreachable)
    UploadFailure.Refused -> stringResource(R.string.transfer_failed_refused)
    UploadFailure.CredentialRefused -> stringResource(R.string.transfer_failed_credential)
    UploadFailure.Malformed -> stringResource(R.string.transfer_failed_malformed)
}
