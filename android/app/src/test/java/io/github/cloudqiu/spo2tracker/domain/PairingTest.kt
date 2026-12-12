package io.github.cloudqiu.spo2tracker.domain

import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingTest {
    private val fingerprint = "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o"
    private val expiresAt = Instant.parse("2026-12-09T06:05:00Z")

    private fun code(
        version: Int = Pairing.VERSION,
        endpoint: String = "https://192.168.1.42:8443/api/v1",
        serverKeySha256: String = fingerprint,
        pairingCode: String = "a_pairing_code",
    ) = PairingQr.of(version, endpoint, serverKeySha256, pairingCode, expiresAt)

    @Test
    fun readsACodeOfTheSupportedVersion() {
        val code = code()
        assertEquals("https://192.168.1.42:8443/api/v1", code.endpoint)
        assertEquals(fingerprint, code.serverKeySha256)
        assertEquals("a_pairing_code", code.pairingCode)
        assertEquals(expiresAt, code.expiresAt)
    }

    @Test
    fun refusesACodeOfAnotherVersion() {
        val failure = runCatching { code(version = 2) }.exceptionOrNull()
        assertTrue(failure is UnsupportedCodeVersionException)
        assertEquals(PairingFailure.UnsupportedVersion, (failure as PairingException).kind)
    }

    @Test
    fun refusesAnAddressThatIsNotHttps() {
        val failure = runCatching { code(endpoint = "http://192.168.1.42:8443/api/v1") }.exceptionOrNull()
        assertTrue(failure is MalformedCodeException)
    }

    @Test
    fun refusesAnAddressWithoutTheApiPath() {
        val failure = runCatching { code(endpoint = "https://192.168.1.42:8443") }.exceptionOrNull()
        assertTrue(failure is MalformedCodeException)
    }

    @Test
    fun refusesAnAddressThatCarriesAUser() {
        val failure = runCatching { code(endpoint = "https://user@192.168.1.42:8443/api/v1") }.exceptionOrNull()
        assertTrue(failure is MalformedCodeException)
    }

    @Test
    fun refusesAKeyThatIsNoFingerprint() {
        val failure = runCatching { code(serverKeySha256 = "too short") }.exceptionOrNull()
        assertTrue(failure is MalformedCodeException)
    }

    @Test
    fun refusesAnEmptyCode() {
        val failure = runCatching { code(pairingCode = " ") }.exceptionOrNull()
        assertTrue(failure is MalformedCodeException)
    }

    @Test
    fun tellsWhetherTheCodeHasExpired() {
        assertFalse(code().isExpired(Instant.parse("2026-12-09T06:04:59Z")))
        assertTrue(code().isExpired(Instant.parse("2026-12-09T06:05:00Z")))
        assertTrue(code().isExpired(Instant.parse("2026-12-09T07:00:00Z")))
    }
}
