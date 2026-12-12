package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.cloudqiu.spo2tracker.adapters.pairing.QrPayloadParser
import io.github.cloudqiu.spo2tracker.application.PairingUseCases
import io.github.cloudqiu.spo2tracker.domain.PairingException
import io.github.cloudqiu.spo2tracker.domain.PairingFailure
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * The state of the pairing of this phone.
 */
sealed interface PairingState {
    /** The camera looks for the code of the backend. */
    data object Scanning : PairingState

    /** The code was read and the claim is running. */
    data object Claiming : PairingState

    /** The phone is paired with the backend at the given address. */
    data class Paired(val endpoint: String) : PairingState

    /** The pairing did not happen. */
    data class Failed(val failure: PairingFailure) : PairingState
}

/**
 * The pairing of this phone with its backend.
 */
class PairingViewModel(
    private val pairing: PairingUseCases,
    private val defaultDeviceLabel: String,
) : ViewModel() {
    private val _state = MutableStateFlow<PairingState>(PairingState.Scanning)
    val state: StateFlow<PairingState> = _state.asStateFlow()

    private val _deviceLabel = MutableStateFlow(defaultDeviceLabel)
    val deviceLabel: StateFlow<String> = _deviceLabel.asStateFlow()

    private var claimed = false

    /** Shows the pairing this phone already holds. */
    fun refresh() {
        viewModelScope.launch {
            val registration = pairing.registration()
            _state.value = if (registration == null) {
                PairingState.Scanning
            } else {
                PairingState.Paired(registration.endpoint)
            }
        }
    }

    /** The name the backend knows this phone by. */
    fun setDeviceLabel(label: String) {
        _deviceLabel.value = label
    }

    /**
     * Reads a code of the camera and claims it.
     */
    fun onCode(text: String) {
        if (claimed) return
        claimed = true
        viewModelScope.launch {
            _state.value = PairingState.Claiming
            try {
                val code = QrPayloadParser.parse(text)
                val label = _deviceLabel.value.trim().ifEmpty { defaultDeviceLabel }
                val registration = pairing.pair(code, label)
                _state.value = PairingState.Paired(registration.endpoint)
            } catch (failure: PairingException) {
                _state.value = PairingState.Failed(failure.kind)
                claimed = false
            }
        }
    }

    /** Looks for a code again. */
    fun scanAgain() {
        claimed = false
        _state.value = PairingState.Scanning
    }
}
