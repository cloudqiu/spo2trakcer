package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.cloudqiu.spo2tracker.application.UploadUseCases
import io.github.cloudqiu.spo2tracker.domain.UploadException
import io.github.cloudqiu.spo2tracker.domain.UploadFailure
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * The phase of the transfer of the readings.
 */
internal sealed interface TransferPhase {
    /** Nothing is being sent. */
    data object Idle : TransferPhase

    /** The readings are on their way to the backend. */
    data object Uploading : TransferPhase

    /** The backend has the readings it took. */
    data object Finished : TransferPhase

    /** The phone is not paired with a backend yet. */
    data object NotPaired : TransferPhase

    /** The transfer did not happen. */
    data class Failed(val failure: UploadFailure) : TransferPhase
}

/**
 * What the phone knows about the readings it has and has not sent.
 */
internal data class TransferState(
    val pending: Int = 0,
    val uploaded: Int = 0,
    val phase: TransferPhase = TransferPhase.Idle,
)

/**
 * The transfer of the readings of the phone.
 */
internal class TransferViewModel(
    private val uploads: UploadUseCases,
) : ViewModel() {
    private val _state = MutableStateFlow(TransferState())
    val state: StateFlow<TransferState> = _state.asStateFlow()

    /**
     * Shows how many readings wait for the backend and how many it has taken.
     */
    fun refresh() {
        viewModelScope.launch {
            val status = uploads.status()
            _state.value = TransferState(status.pending, status.uploaded, TransferPhase.Idle)
        }
    }

    /**
     * Sends the readings that wait for the backend.
     *
     * The readings that the backend did not take stay on the phone, so a
     * transfer that does not happen loses nothing.
     */
    fun upload() {
        if (_state.value.phase is TransferPhase.Uploading) return
        viewModelScope.launch {
            _state.value = _state.value.copy(phase = TransferPhase.Uploading)
            try {
                val report = uploads.upload()
                _state.value = TransferState(
                    pending = report.status.pending,
                    uploaded = report.status.uploaded,
                    phase = TransferPhase.Finished,
                )
            } catch (failure: UploadException) {
                val phase = when (failure.kind) {
                    UploadFailure.NotPaired -> TransferPhase.NotPaired
                    else -> TransferPhase.Failed(failure.kind)
                }
                val status = uploads.status()
                _state.value = TransferState(status.pending, status.uploaded, phase)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // The readings stay on the phone, so the next try sends them again.
                val status = uploads.status()
                _state.value = TransferState(
                    status.pending,
                    status.uploaded,
                    TransferPhase.Failed(UploadFailure.Unreachable),
                )
            }
        }
    }
}
