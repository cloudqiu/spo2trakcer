package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.DeviceRegistration

/**
 * Where the registration of this phone with its backend is kept.
 *
 * The registration holds a credential that can be revoked by the backend, so it
 * is kept in the protected storage of the phone and never in the readings.
 */
interface PairingRepository {
    /** The registration of this phone, when it has one. */
    suspend fun load(): DeviceRegistration?

    /** Keeps the registration of this phone. */
    suspend fun save(registration: DeviceRegistration)

    /** Forgets the registration of this phone. */
    suspend fun clear()
}
