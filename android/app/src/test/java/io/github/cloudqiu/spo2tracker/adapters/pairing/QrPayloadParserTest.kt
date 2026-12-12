package io.github.cloudqiu.spo2tracker.adapters.pairing

import io.github.cloudqiu.spo2tracker.domain.MalformedCodeException
import io.github.cloudqiu.spo2tracker.domain.UnsupportedCodeVersionException
import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class QrPayloadParserTest {
    private val payload = """
        {
          "version": 1,
          "endpoint": "https://192.168.1.42:8443/api/v1",
          "server_key_sha256": "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o",
          "pairing_code": "example_pairing_code_v1",
          "expires_at": "2026-12-06T06:05:00Z"
        }
    """.trimIndent()

    @Test
    fun readsThePayloadOfACode() {
        val code = QrPayloadParser.parse(payload)
        assertEquals(1, code.version)
        assertEquals("https://192.168.1.42:8443/api/v1", code.endpoint)
        assertEquals("RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o", code.serverKeySha256)
        assertEquals("example_pairing_code_v1", code.pairingCode)
        assertEquals(Instant.parse("2026-12-06T06:05:00Z"), code.expiresAt)
    }

    @Test
    fun readsTheMomentOfExpiryWithMilliseconds() {
        val code = QrPayloadParser.parse(
            payload.replace("2026-12-06T06:05:00Z", "2026-12-06T06:05:00.000Z"),
        )
        assertEquals(Instant.parse("2026-12-06T06:05:00Z"), code.expiresAt)
    }

    @Test
    fun refusesATextThatIsNoCode() {
        val failure = runCatching { QrPayloadParser.parse("hello") }.exceptionOrNull()
        assertTrue(failure is MalformedCodeException)
    }

    @Test
    fun refusesACodeOfAnotherVersion() {
        val failure = runCatching {
            QrPayloadParser.parse(payload.replace("\"version\": 1", "\"version\": 2"))
        }.exceptionOrNull()
        assertTrue(failure is UnsupportedCodeVersionException)
    }

    @Test
    fun refusesACodeWithoutAMomentOfExpiry() {
        val failure = runCatching {
            QrPayloadParser.parse(payload.replace("\"2026-12-06T06:05:00Z\"", "\"soon\""))
        }.exceptionOrNull()
        assertTrue(failure is MalformedCodeException)
    }

    @Test
    fun refusesACodeWithoutAnAddress() {
        val failure = runCatching {
            QrPayloadParser.parse(payload.replace("\"https://192.168.1.42:8443/api/v1\"", "\"\""))
        }.exceptionOrNull()
        assertTrue(failure is MalformedCodeException)
    }
}
