package io.github.cloudqiu.spo2tracker.application

import java.util.UUID

/**
 * The claim of a pairing code.
 *
 * The device this phone already holds is sent with the claim, so the backend
 * gives that device back with a fresh credential instead of a second device.
 */
data class PairingClaim(
    val pairingCode: String,
    val deviceLabel: String,
    val deviceId: UUID?,
)

/** What the backend answers to a claim. */
data class DeviceEnrollment(
    val subjectId: UUID,
    val subjectTimeZone: String,
    val deviceId: UUID,
    val uploadToken: String,
)

/**
 * The backend this phone claims a pairing code at.
 *
 * The fingerprint of the key of the backend belongs to the code and not to the
 * client, because the client cannot know the key before it reads the code.
 */
interface PairingClient {
    suspend fun claim(
        endpoint: String,
        serverKeySha256: String,
        claim: PairingClaim,
    ): DeviceEnrollment
}
