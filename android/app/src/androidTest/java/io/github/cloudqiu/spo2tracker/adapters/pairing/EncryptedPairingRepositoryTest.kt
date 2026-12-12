package io.github.cloudqiu.spo2tracker.adapters.pairing

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import io.github.cloudqiu.spo2tracker.domain.DeviceRegistration
import java.io.File
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test

class EncryptedPairingRepositoryTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private lateinit var repository: EncryptedPairingRepository

    private val registration = DeviceRegistration(
        endpoint = "https://192.168.1.42:8443/api/v1",
        serverKeySha256 = "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o",
        subjectId = UUID.fromString("10000000-0000-4000-8000-000000000001"),
        deviceId = UUID.fromString("20000000-0000-4000-8000-000000000001"),
        uploadToken = "a_token_of_the_device",
    )

    @Before
    fun openRepository() {
        repository = EncryptedPairingRepository(context)
        runBlocking { repository.clear() }
    }

    @After
    fun closeRepository() {
        runBlocking { repository.clear() }
    }

    @Test
    fun keepsTheRegistrationAndGivesItBack() = runBlocking {
        repository.save(registration)

        assertEquals(registration, repository.load())
    }

    @Test
    fun theCredentialDoesNotLieInPlainTextOnTheDisk() = runBlocking {
        repository.save(registration)

        val file = File(context.applicationInfo.dataDir, "shared_prefs/pairing_registration.xml")
        val content = file.readText()
        assertFalse(content.contains(registration.uploadToken))
        assertFalse(content.contains(registration.endpoint))
    }

    @Test
    fun forgetsTheRegistration() = runBlocking {
        repository.save(registration)

        repository.clear()

        assertNull(repository.load())
    }
}
