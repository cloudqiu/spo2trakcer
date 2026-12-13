package io.github.cloudqiu.spo2tracker.adapters.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.adapters.camera.CameraScannerPreview
import io.github.cloudqiu.spo2tracker.domain.PairingFailure

/**
 * The screen where this phone is paired with its backend.
 */
@Composable
internal fun PairingRoute(model: PairingViewModel, onBack: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val label by model.deviceLabel.collectAsStateWithLifecycle()
    LifecycleResumeEffect(model) {
        model.refresh()
        onPauseOrDispose { }
    }
    PairingScreen(state, label, model::setDeviceLabel, model::onCode, model::scanAgain, onBack)
}

@Composable
internal fun PairingScreen(
    state: PairingState,
    deviceLabel: String,
    setDeviceLabel: (String) -> Unit,
    onCode: (String) -> Unit,
    scanAgain: () -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    var granted by remember { mutableStateOf(hasCameraPermission(context)) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        granted = it
    }
    LifecycleResumeEffect(context) {
        granted = hasCameraPermission(context)
        onPauseOrDispose { }
    }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        TrackerHeader(stringResource(R.string.pairing_title)) {
            TextButton(
                onClick = onBack,
                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.inverseOnSurface),
            ) { Text(stringResource(R.string.pairing_back)) }
        }
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            when (state) {
                is PairingState.Paired -> {
                    Text(
                        text = stringResource(R.string.pairing_paired, state.endpoint),
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    OutlinedButton(onClick = scanAgain) {
                        Text(stringResource(R.string.pairing_scan_again))
                    }
                }
                is PairingState.Failed -> {
                    Text(
                        text = failureText(state.failure),
                        color = MaterialTheme.colorScheme.error,
                    )
                    OutlinedButton(onClick = scanAgain) {
                        Text(stringResource(R.string.pairing_scan_again))
                    }
                }
                PairingState.Scanning -> {
                    if (granted) {
                        CameraScannerPreview(onCode = onCode, modifier = Modifier.fillMaxWidth().height(280.dp))
                        Text(
                            text = stringResource(R.string.pairing_scan_hint),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    } else {
                        CameraPermissionPrompt { permission.launch(Manifest.permission.CAMERA) }
                    }
                }
                PairingState.Claiming -> {
                    Box(Modifier.fillMaxWidth().height(280.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator()
                    }
                    Text(stringResource(R.string.pairing_claiming))
                }
            }
            OutlinedTextField(
                value = deviceLabel,
                onValueChange = setDeviceLabel,
                label = { Text(stringResource(R.string.pairing_device_label)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

/**
 * The camera of the phone needs its permission before it may read a code.
 */
@Composable
private fun CameraPermissionPrompt(onRequest: () -> Unit) {
    Text(stringResource(R.string.pairing_permission_needed))
    OutlinedButton(onClick = onRequest) {
        Text(stringResource(R.string.pairing_allow_camera))
    }
}

/**
 * The reason of a pairing that did not happen.
 */
@Composable
private fun failureText(failure: PairingFailure): String = when (failure) {
    PairingFailure.UnsupportedVersion -> stringResource(R.string.pairing_failed_unsupported_version)
    PairingFailure.MalformedCode -> stringResource(R.string.pairing_failed_malformed)
    PairingFailure.CodeExpired -> stringResource(R.string.pairing_failed_expired)
    PairingFailure.CodeUnavailable -> stringResource(R.string.pairing_failed_unavailable)
    PairingFailure.IdentityMismatch -> stringResource(R.string.pairing_failed_identity)
    PairingFailure.Unreachable -> stringResource(R.string.pairing_failed_unreachable)
    PairingFailure.Storage -> stringResource(R.string.pairing_failed_storage)
}

/**
 * Whether the camera of this phone may be used.
 */
internal fun hasCameraPermission(context: Context): Boolean =
    ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
