package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.CodeExpiredException
import io.github.cloudqiu.spo2tracker.domain.DeviceRegistration
import io.github.cloudqiu.spo2tracker.domain.PairingQr
import io.github.cloudqiu.spo2tracker.domain.ServerIdentityMismatchException

/**
 * The pairing of this phone with its backend.
 *
 * A code of the backend this phone already holds updates the address and keeps
 * the device, so the readings that wait for an upload are not lost. A code of
 * another backend is refused, because the readings of the subject would go to
 * the wrong place.
 */
class PairingUseCases(
    private val repository: PairingRepository,
    private val client: PairingClient,
    private val clock: ReadingClock,
) {
    /** The registration of this phone, when it has one. */
    suspend fun registration(): DeviceRegistration? = repository.load()

    /**
     * Claims a pairing code and keeps the result on this phone.
     */
    suspend fun pair(code: PairingQr, deviceLabel: String): DeviceRegistration {
        val stored = repository.load()
        if (stored != null && stored.serverKeySha256 != code.serverKeySha256) {
            throw ServerIdentityMismatchException()
        }
        if (code.isExpired(clock.now())) {
            throw CodeExpiredException()
        }

        val enrollment = client.claim(
            endpoint = code.endpoint,
            serverKeySha256 = code.serverKeySha256,
            claim = PairingClaim(
                pairingCode = code.pairingCode,
                deviceLabel = deviceLabel,
                deviceId = stored?.deviceId,
            ),
        )

        val registration = DeviceRegistration(
            endpoint = code.endpoint,
            serverKeySha256 = code.serverKeySha256,
            subjectId = enrollment.subjectId,
            deviceId = enrollment.deviceId,
            uploadToken = enrollment.uploadToken,
        )
        repository.save(registration)
        return registration
    }

    /** Forgets the backend of this phone. */
    suspend fun forget() = repository.clear()
}
