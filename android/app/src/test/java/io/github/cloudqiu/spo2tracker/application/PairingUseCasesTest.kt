package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.DeviceRegistration
import io.github.cloudqiu.spo2tracker.domain.PairingQr
import io.github.cloudqiu.spo2tracker.domain.ServerIdentityMismatchException
import java.time.Instant
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingUseCasesTest {
    private val fingerprint = "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o"
    private val otherFingerprint = "rLxovJgjtbcLa1F_om42v9C9CT81q0qOkkENpwYmaVM"
    private val now = Instant.parse("2026-12-09T05:00:00Z")
    private val subject = UUID.fromString("10000000-0000-4000-8000-000000000001")
    private val device = UUID.fromString("20000000-0000-4000-8000-000000000001")

    private class FakeRepository(var stored: DeviceRegistration? = null) : PairingRepository {
        override suspend fun load(): DeviceRegistration? = stored
        override suspend fun save(registration: DeviceRegistration) {
            stored = registration
        }

        override suspend fun clear() {
            stored = null
        }
    }

    private class FakeClient(
        private val enrollment: DeviceEnrollment = DeviceEnrollment(
            subjectId = UUID.fromString("10000000-0000-4000-8000-000000000001"),
            subjectTimeZone = "Asia/Shanghai",
            deviceId = UUID.fromString("20000000-0000-4000-8000-000000000001"),
            uploadToken = "a_token_of_the_device",
        ),
    ) : PairingClient {
        val claims = mutableListOf<PairingClaim>()
        var endpoints = mutableListOf<String>()

        override suspend fun claim(
            endpoint: String,
            serverKeySha256: String,
            claim: PairingClaim,
        ): DeviceEnrollment {
            endpoints += endpoint
            claims += claim
            return enrollment
        }
    }

    private fun useCases(repository: FakeRepository, client: FakeClient) =
        PairingUseCases(repository, client, ReadingClock { now })

    private fun code(
        endpoint: String = "https://192.168.1.42:8443/api/v1",
        serverKeySha256: String = fingerprint,
        expiresAt: Instant = Instant.parse("2026-12-09T06:05:00Z"),
    ) = PairingQr.of(1, endpoint, serverKeySha256, "a_pairing_code", expiresAt)

    @Test
    fun keepsTheRegistrationOfTheFirstPairing() = runBlocking {
        val repository = FakeRepository()
        val client = FakeClient()
        val useCases = useCases(repository, client)

        val registration = useCases.pair(code(), "Caregiver phone A")

        assertEquals("https://192.168.1.42:8443/api/v1", registration.endpoint)
        assertEquals(subject, registration.subjectId)
        assertEquals(device, registration.deviceId)
        assertEquals("a_token_of_the_device", registration.uploadToken)
        assertEquals(registration, repository.stored)
        assertEquals("Caregiver phone A", client.claims.single().deviceLabel)
        assertEquals(null, client.claims.single().deviceId)
    }

    @Test
    fun aFreshCodeOfTheSameBackendKeepsTheDeviceAndTakesTheNewAddress() = runBlocking {
        val stored = DeviceRegistration(
            endpoint = "https://192.168.1.42:8443/api/v1",
            serverKeySha256 = fingerprint,
            subjectId = subject,
            deviceId = device,
            uploadToken = "the_old_token",
        )
        val repository = FakeRepository(stored)
        val client = FakeClient()
        val useCases = useCases(repository, client)

        val registration = useCases.pair(
            code(endpoint = "https://192.168.1.99:8443/api/v1"),
            "Caregiver phone A",
        )

        assertEquals("https://192.168.1.99:8443/api/v1", registration.endpoint)
        assertEquals(device, registration.deviceId)
        assertEquals(device, client.claims.single().deviceId)
        assertEquals(listOf("https://192.168.1.99:8443/api/v1"), client.endpoints)
        assertEquals(registration, repository.stored)
    }

    @Test
    fun refusesACodeOfAnotherBackend() = runBlocking {
        val stored = DeviceRegistration(
            endpoint = "https://192.168.1.42:8443/api/v1",
            serverKeySha256 = fingerprint,
            subjectId = subject,
            deviceId = device,
            uploadToken = "the_old_token",
        )
        val repository = FakeRepository(stored)
        val client = FakeClient()
        val useCases = useCases(repository, client)

        val failure = runCatching {
            useCases.pair(code(serverKeySha256 = otherFingerprint), "Caregiver phone A")
        }.exceptionOrNull()

        assertTrue(failure is ServerIdentityMismatchException)
        assertTrue(client.claims.isEmpty())
        assertEquals(stored, repository.stored)
    }

    @Test
    fun refusesACodeThatHasExpired() = runBlocking {
        val repository = FakeRepository()
        val client = FakeClient()
        val useCases = useCases(repository, client)

        val failure = runCatching {
            useCases.pair(code(expiresAt = Instant.parse("2026-12-09T04:59:00Z")), "Caregiver phone A")
        }.exceptionOrNull()

        assertTrue(failure is io.github.cloudqiu.spo2tracker.domain.CodeExpiredException)
        assertTrue(client.claims.isEmpty())
        assertEquals(null, repository.stored)
    }

    @Test
    fun forgetsTheBackendOfThePhone() = runBlocking {
        val stored = DeviceRegistration(
            endpoint = "https://192.168.1.42:8443/api/v1",
            serverKeySha256 = fingerprint,
            subjectId = subject,
            deviceId = device,
            uploadToken = "the_old_token",
        )
        val repository = FakeRepository(stored)
        val useCases = useCases(repository, FakeClient())

        useCases.forget()

        assertEquals(null, repository.stored)
        assertEquals(null, useCases.registration())
    }
}
