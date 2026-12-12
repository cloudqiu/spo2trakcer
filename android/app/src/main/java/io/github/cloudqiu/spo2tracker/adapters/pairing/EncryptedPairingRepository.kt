package io.github.cloudqiu.spo2tracker.adapters.pairing

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import io.github.cloudqiu.spo2tracker.application.PairingRepository
import io.github.cloudqiu.spo2tracker.domain.DeviceRegistration
import io.github.cloudqiu.spo2tracker.domain.PairingStorageException
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps the registration of this phone in the protected storage of the phone.
 *
 * The credential of the device is a secret, so it never lies in plain text on
 * the disk. Every value is encrypted with a key of the keystore of the phone,
 * and the key itself never leaves the phone.
 */
class EncryptedPairingRepository(context: Context) : PairingRepository {
    private val application = context.applicationContext

    private val preferences by lazy {
        application.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
    }

    private val key: SecretKey by lazy { keyOfThePhone() }

    override suspend fun load(): DeviceRegistration? {
        val stored = read(endpointKey) ?: return null
        val fingerprint = read(fingerprintKey) ?: return null
        val subject = read(subjectKey) ?: return null
        val device = read(deviceKey) ?: return null
        val token = read(tokenKey) ?: return null
        return try {
            DeviceRegistration(
                endpoint = stored,
                serverKeySha256 = fingerprint,
                subjectId = UUID.fromString(subject),
                deviceId = UUID.fromString(device),
                uploadToken = token,
            )
        } catch (failure: IllegalArgumentException) {
            throw PairingStorageException("the stored registration is not usable")
        }
    }

    override suspend fun save(registration: DeviceRegistration) {
        try {
            val written = preferences.edit()
                .putString(endpointKey, write(registration.endpoint))
                .putString(fingerprintKey, write(registration.serverKeySha256))
                .putString(subjectKey, write(registration.subjectId.toString()))
                .putString(deviceKey, write(registration.deviceId.toString()))
                .putString(tokenKey, write(registration.uploadToken))
                .commit()
            if (!written) {
                throw PairingStorageException("the registration could not be written")
            }
        } catch (failure: PairingStorageException) {
            throw failure
        } catch (failure: Exception) {
            throw PairingStorageException(failure.message ?: "the registration could not be written")
        }
    }

    override suspend fun clear() {
        preferences.edit().clear().commit()
    }

    /** The value of a field, in plain text. */
    private fun read(field: String): String? {
        val stored = preferences.getString(field, null) ?: return null
        return try {
            decrypt(stored)
        } catch (failure: Exception) {
            throw PairingStorageException(failure.message ?: "the stored registration cannot be read")
        }
    }

    /** The value of a field, encrypted for the keystore of the phone. */
    private fun write(value: String): String = try {
        encrypt(value)
    } catch (failure: Exception) {
        throw PairingStorageException(failure.message ?: "the registration cannot be encrypted")
    }

    /**
     * The key of this phone for the registration.
     *
     * The key lives in the keystore of the phone, so it is gone when the app is
     * removed and it never lies on the disk of the phone.
     */
    private fun keyOfThePhone(): SecretKey {
        try {
            val store = KeyStore.getInstance(ANDROID_KEY_STORE).apply { load(null) }
            (store.getKey(keyAlias, null) as? SecretKey)?.let { return it }

            val generator = KeyGenerator.getInstance(
                KeyProperties.KEY_ALGORITHM_AES,
                ANDROID_KEY_STORE,
            )
            generator.init(
                KeyGenParameterSpec.Builder(
                    keyAlias,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            return generator.generateKey()
        } catch (failure: Exception) {
            throw PairingStorageException(failure.message ?: "the keystore of the phone is not available")
        }
    }

    /** Encrypts a value with the key of the phone. */
    private fun encrypt(value: String): String {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key)
        val encrypted = cipher.doFinal(value.toByteArray(Charsets.UTF_8))
        val combined = ByteArray(cipher.iv.size + encrypted.size)
        cipher.iv.copyInto(combined, 0)
        encrypted.copyInto(combined, cipher.iv.size)
        return Base64.encodeToString(combined, Base64.NO_WRAP)
    }

    /** Reads a value that the key of the phone encrypted. */
    private fun decrypt(stored: String): String {
        val combined = Base64.decode(stored, Base64.DEFAULT)
        if (combined.size <= IV_LENGTH) {
            throw PairingStorageException("the stored registration is not usable")
        }
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(
            Cipher.DECRYPT_MODE,
            key,
            GCMParameterSpec(TAG_LENGTH_BITS, combined, 0, IV_LENGTH),
        )
        return String(cipher.doFinal(combined, IV_LENGTH, combined.size - IV_LENGTH), Charsets.UTF_8)
    }

    private companion object {
        const val preferencesName = "pairing_registration"
        const val keyAlias = "spo2_tracker_pairing"
        const val ANDROID_KEY_STORE = "AndroidKeyStore"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_LENGTH = 12
        const val TAG_LENGTH_BITS = 128

        const val endpointKey = "endpoint"
        const val fingerprintKey = "server_key_sha256"
        const val subjectKey = "subject_id"
        const val deviceKey = "device_id"
        const val tokenKey = "upload_token"
    }
}
