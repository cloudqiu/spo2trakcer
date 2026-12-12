package io.github.cloudqiu.spo2tracker.adapters.pairing

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import io.github.cloudqiu.spo2tracker.adapters.persistence.RoomReadingRepository
import io.github.cloudqiu.spo2tracker.adapters.persistence.TrackerDatabase
import io.github.cloudqiu.spo2tracker.application.DeviceEnrollment
import io.github.cloudqiu.spo2tracker.application.PairingClaim
import io.github.cloudqiu.spo2tracker.application.PairingClient
import io.github.cloudqiu.spo2tracker.application.PairingRepository
import io.github.cloudqiu.spo2tracker.application.PairingUseCases
import io.github.cloudqiu.spo2tracker.application.ReadingClock
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.DeviceRegistration
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.PairingQr
import io.github.cloudqiu.spo2tracker.domain.SpO2
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test

/**
 * A fresh code of the same backend takes the new address and leaves the
 * readings of the phone alone.
 */
class PairingKeepsQueuedReadingsTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val databaseName = "pairing-test-${UUID.randomUUID()}.db"
    private val fingerprint = "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o"
    private val device = UUID.fromString("20000000-0000-4000-8000-000000000001")
    private val subject = Subject(UUID.randomUUID(), ZoneId.of("Asia/Shanghai"))
    private val trackingDate = LocalDate.parse("2026-12-06")
    private val bedtime = Measurement(
        spo2 = SpO2(975),
        heartRate = HeartRate(67),
        measuredAt = Instant.parse("2026-12-06T16:20:00Z"),
        enteredTimeZone = ZoneId.of("Asia/Shanghai"),
        enteredOffset = ZoneOffset.ofHours(8),
    )

    private lateinit var database: TrackerDatabase
    private val repository = MemoryPairingRepository()
    private val client = EchoingClient()

    @Before
    fun openDatabase() {
        database = TrackerDatabase.open(context, databaseName)
    }

    @After
    fun closeDatabase() {
        database.close()
        context.deleteDatabase(databaseName)
    }

    @Test
    fun aFreshCodeTakesTheNewAddressAndKeepsTheDeviceAndTheReadings() = runBlocking {
        val reading = readings().capture(subject, CheckpointId.SLEEP_TIME, bedtime, trackingDate)
        val pairing = pairing()

        val first = pairing.pair(code("https://192.168.1.42:8443/api/v1"), "Caregiver phone A")
        assertEquals(device, first.deviceId)
        assertEquals(listOf(reading.readingId to 1), pendingRevisions())

        val second = pairing.pair(code("https://192.168.1.99:8443/api/v1"), "Caregiver phone A")

        assertEquals("https://192.168.1.99:8443/api/v1", second.endpoint)
        assertEquals(device, second.deviceId)
        assertEquals(device, client.lastClaim?.deviceId)
        assertEquals(listOf(reading.readingId to 1), pendingRevisions())
        assertEquals(listOf(reading), readings().history(subject, trackingDate, trackingDate))
        assertEquals(second, repository.stored)
    }

    private fun pairing() = PairingUseCases(repository, client, ReadingClock { bedtime.measuredAt })

    private fun readings() = ReadingUseCases(RoomReadingRepository(database)) { bedtime.measuredAt }

    private fun code(endpoint: String) = PairingQr.of(
        version = 1,
        endpoint = endpoint,
        serverKeySha256 = fingerprint,
        pairingCode = "a_pairing_code",
        expiresAt = Instant.parse("2026-12-09T06:05:00Z"),
    )

    private fun pendingRevisions(): List<Pair<UUID, Int>> =
        database.openHelper.readableDatabase.query(
            "SELECT reading_id, revision FROM pending_uploads ORDER BY reading_id, revision",
        ).use { cursor ->
            buildList {
                while (cursor.moveToNext()) {
                    add(UUID.fromString(cursor.getString(0)) to cursor.getInt(1))
                }
            }
        }

    private class MemoryPairingRepository : PairingRepository {
        var stored: DeviceRegistration? = null

        override suspend fun load(): DeviceRegistration? = stored

        override suspend fun save(registration: DeviceRegistration) {
            stored = registration
        }

        override suspend fun clear() {
            stored = null
        }
    }

    /**
     * A backend that gives the device of the phone back with a fresh credential.
     */
    private class EchoingClient : PairingClient {
        var lastClaim: PairingClaim? = null

        override suspend fun claim(
            endpoint: String,
            serverKeySha256: String,
            claim: PairingClaim,
        ): DeviceEnrollment {
            lastClaim = claim
            return DeviceEnrollment(
                subjectId = UUID.fromString("10000000-0000-4000-8000-000000000001"),
                subjectTimeZone = "Asia/Shanghai",
                deviceId = claim.deviceId ?: UUID.fromString("20000000-0000-4000-8000-000000000001"),
                uploadToken = "a_token_of_the_device",
            )
        }
    }
}
