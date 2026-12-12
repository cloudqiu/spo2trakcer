package io.github.cloudqiu.spo2tracker.adapters.network

import android.util.Base64
import java.security.KeyStore
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager
import okhttp3.OkHttpClient

/**
 * The trust of the phone for the backend.
 *
 * The backend has its own certificate, so the phone trusts the key of the
 * code it paired with and nothing else. Every request to that backend keeps
 * that trust, so the phone cannot be led to another backend.
 */
internal fun pinnedHttpClient(serverKeySha256: String): OkHttpClient {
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
