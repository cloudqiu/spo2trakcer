package io.github.cloudqiu.spo2tracker.domain

import java.time.Instant
import java.util.UUID

/**
 * The pairing of this phone with a backend.
 *
 * A pairing code carries the address of the backend, the fingerprint of its key
 * and a short-lived claim. The phone compares the fingerprint with the one it
 * already holds, so a new address of the same backend is welcome and another
 * backend is not.
 */
object Pairing {
    /** The version of the pairing code this app understands. */
    const val VERSION: Int = 1

    /** The length of the fingerprint of the key of the backend. */
    const val FINGERPRINT_LENGTH: Int = 43
}

/** The payload of a pairing code. */
data class PairingQr(
    val version: Int,
    val endpoint: String,
    val serverKeySha256: String,
    val pairingCode: String,
    val expiresAt: Instant,
) {
    /** Whether the code has expired at the given moment. */
    fun isExpired(now: Instant): Boolean = expiresAt <= now

    companion object {
        private val ENDPOINT = Regex("^https://[^/?#@]+/api/v1$")
        private val FINGERPRINT = Regex("^[A-Za-z0-9_-]{" + Pairing.FINGERPRINT_LENGTH + "}$")

        /**
         * Reads a pairing code and refuses the ones this app cannot use.
         */
        fun of(
            version: Int,
            endpoint: String,
            serverKeySha256: String,
            pairingCode: String,
            expiresAt: Instant,
        ): PairingQr {
            if (version != Pairing.VERSION) {
                throw UnsupportedCodeVersionException(version)
            }
            if (!ENDPOINT.matches(endpoint)) {
                throw MalformedCodeException("the address of the backend is not an HTTPS LAN address")
            }
            if (!FINGERPRINT.matches(serverKeySha256)) {
                throw MalformedCodeException("the key of the backend is not a fingerprint")
            }
            if (pairingCode.isBlank()) {
                throw MalformedCodeException("the code is empty")
            }
            return PairingQr(version, endpoint, serverKeySha256, pairingCode, expiresAt)
        }
    }
}

/** What this phone holds of its backend. */
data class DeviceRegistration(
    val endpoint: String,
    val serverKeySha256: String,
    val subjectId: UUID,
    val deviceId: UUID,
    val uploadToken: String,
)

/** Why a pairing did not happen. */
enum class PairingFailure {
    /** The code comes from a newer version of the backend. */
    UnsupportedVersion,

    /** The code is not a pairing code this app can read. */
    MalformedCode,

    /** The code has expired. */
    CodeExpired,

    /** The code was already used or the backend does not know it. */
    CodeUnavailable,

    /** The code belongs to another backend than the one this phone holds. */
    IdentityMismatch,

    /** The backend could not be reached. */
    Unreachable,

    /** The pairing could not be kept on this phone. */
    Storage,
}

/** A pairing that did not happen. */
sealed class PairingException(val kind: PairingFailure, message: String) : Exception(message)

class UnsupportedCodeVersionException(val version: Int) : PairingException(
    PairingFailure.UnsupportedVersion,
    "The pairing code has the version " + version + ", which this app does not understand.",
)

class MalformedCodeException(reason: String) : PairingException(
    PairingFailure.MalformedCode,
    "The pairing code is not usable: " + reason,
)

class CodeExpiredException : PairingException(
    PairingFailure.CodeExpired,
    "The pairing code has expired.",
)

class CodeUnavailableException : PairingException(
    PairingFailure.CodeUnavailable,
    "The pairing code was already used or has expired.",
)

class ServerIdentityMismatchException : PairingException(
    PairingFailure.IdentityMismatch,
    "The pairing code belongs to another backend.",
)

class BackendUnreachableException(reason: String) : PairingException(
    PairingFailure.Unreachable,
    "The backend could not be reached: " + reason,
)

class PairingStorageException(reason: String) : PairingException(
    PairingFailure.Storage,
    "The pairing could not be kept on this phone: " + reason,
)
