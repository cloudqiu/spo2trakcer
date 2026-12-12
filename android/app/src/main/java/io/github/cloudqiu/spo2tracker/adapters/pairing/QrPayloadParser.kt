package io.github.cloudqiu.spo2tracker.adapters.pairing

import io.github.cloudqiu.spo2tracker.domain.MalformedCodeException
import io.github.cloudqiu.spo2tracker.domain.PairingQr
import java.time.Instant
import java.time.format.DateTimeParseException
import org.json.JSONException
import org.json.JSONObject

/**
 * Reads the payload of a pairing code out of the text of a QR code.
 *
 * The payload is the JSON of the contract. Every rule about what a code may look
 * like belongs to the domain, so this only reads the fields and leaves the
 * decisions to it.
 */
object QrPayloadParser {
    fun parse(text: String): PairingQr {
        val json = try {
            JSONObject(text)
        } catch (failure: JSONException) {
            throw MalformedCodeException("the code is not a JSON object")
        }

        val expiresAt = try {
            Instant.parse(json.optString("expires_at", ""))
        } catch (failure: DateTimeParseException) {
            throw MalformedCodeException("the moment the code expires is not a moment")
        }

        return PairingQr.of(
            version = json.optInt("version", -1),
            endpoint = json.optString("endpoint", ""),
            serverKeySha256 = json.optString("server_key_sha256", ""),
            pairingCode = json.optString("pairing_code", ""),
            expiresAt = expiresAt,
        )
    }
}
