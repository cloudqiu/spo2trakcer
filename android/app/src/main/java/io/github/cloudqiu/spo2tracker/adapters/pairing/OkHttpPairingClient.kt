package io.github.cloudqiu.spo2tracker.adapters.pairing

import android.util.Base64
import io.github.cloudqiu.spo2tracker.application.DeviceEnrollment
import io.github.cloudqiu.spo2tracker.application.PairingClaim
import io.github.cloudqiu.spo2tracker.application.PairingClient
import io.github.cloudqiu.spo2tracker.domain.BackendUnreachableException
import io.github.cloudqiu.spo2tracker.domain.CodeUnavailableException
import io.github.cloudqiu.spo2tracker.domain.MalformedCodeException
import io.github.cloudqiu.spo2tracker.domain.ServerIdentityMismatchException
import java.io.IOException
import java.security.KeyStore
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLHandshakeException
import java.util.UUID
import javax.net.ssl.SSLContext
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONException
import org.json.JSONObject

/**
 * Claims a pairing code at the backend.
 *
 * The backend has its own certificate, so the client trusts the key of the code
 * and nothing else. The address of the code decides where the claim goes, and a
 * redirect to another address is refused.
 */
class OkHttpPairingClient : PairingClient {
    override suspend fun claim(
        endpoint: String,
        serverKeySha256: String,
        claim: PairingClaim,
    ): DeviceEnrollment = withContext(Dispatchers.IO) {
        val body = JSONObject()
            .put("pairing_code", claim.pairingCode)
            .put("device_label", claim.deviceLabel)
            .apply { claim.deviceId?.let { put("device_id", it.toString()) } }
            .toString()
            .toRequestBody(JSON)

        val request = Request.Builder()
            .url(endpoint + "/pairing/claims")
            .post(body)
            .build()

        try {
            clientFor(serverKeySha256).newCall(request).execute().use { response ->
                read(response.body.string(), response.code)
            }
        } catch (failure: IOException) {
            if (isAnotherIdentity(failure)) {
                throw ServerIdentityMismatchException()
            }
            throw BackendUnreachableException(failure.message ?: "the network failed")
        }
    }

    private fun read(body: String, status: Int): DeviceEnrollment {
        if (status !in 200..299) {
            when (status) {
                400 -> throw MalformedCodeException("the backend refused the claim")
                409 -> throw CodeUnavailableException()
                else -> throw BackendUnreachableException("the backend answered " + status)
            }
        }
        val json = try {
            JSONObject(body)
        } catch (failure: JSONException) {
            throw MalformedCodeException("the answer of the backend is not a JSON object")
        }
        return try {
            DeviceEnrollment(
                subjectId = UUID.fromString(json.getString("subject_id")),
                subjectTimeZone = json.getString("subject_time_zone"),
                deviceId = UUID.fromString(json.getString("device_id")),
                uploadToken = json.getString("upload_token"),
            )
        } catch (failure: JSONException) {
            throw MalformedCodeException("the answer of the backend does not hold an enrollment")
        } catch (failure: IllegalArgumentException) {
            throw MalformedCodeException("the answer of the backend does not hold an enrollment")
        }
    }

    /**
     * A client that trusts the key of the code and the certificates of the system.
     */
    private fun clientFor(serverKeySha256: String): OkHttpClient {
        val system = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
        system.init(null as KeyStore?)
        val systemManager = system.trustManagers.first() as X509TrustManager

        val context = SSLContext.getInstance("TLS")
        context.init(null, arrayOf(PinnedTrustManager(serverKeySha256, systemManager)), null)

        return OkHttpClient.Builder()
            .sslSocketFactory(context.socketFactory, PinnedTrustManager(serverKeySha256, systemManager))
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
    }

    /**
     * Whether the backend that answered is not the backend of the code.
     *
     * The phone trusts the key of the code and nothing else, so a certificate
     * that does not carry it belongs to another backend.
     */
    private fun isAnotherIdentity(failure: Throwable): Boolean {
        var cause: Throwable? = failure
        while (cause != null) {
            if (cause is CertificateException || cause is SSLHandshakeException) return true
            cause = cause.cause
        }
        return false
    }

    private companion object {
        val JSON = "application/json".toMediaType()
    }
}

/**
 * Trusts a backend whose key is the one of the code, and nothing else.
 */
internal class PinnedTrustManager(
    private val expectedFingerprint: String,
    private val systemManager: X509TrustManager,
) : X509TrustManager {
    override fun checkClientTrusted(chain: Array<out X509Certificate>, authType: String) {
        throw CertificateException("the backend does not ask for a certificate of the phone.")
    }

    override fun checkServerTrusted(chain: Array<out X509Certificate>, authType: String) {
        val leaf = chain.firstOrNull() ?: throw CertificateException("the backend sent no certificate.")
        if (fingerprintOf(leaf) != expectedFingerprint) {
            throw CertificateException("the key of the backend is not the key of the code.")
        }
    }

    override fun getAcceptedIssuers(): Array<X509Certificate> = systemManager.acceptedIssuers
}

/**
 * The fingerprint of the key of a certificate.
 *
 * It is the fingerprint of the contract: the hash of the public key of the
 * certificate, written as base64 without padding.
 */
internal fun fingerprintOf(certificate: X509Certificate): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(certificate.publicKey.encoded)
    return Base64.encodeToString(digest, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
}
