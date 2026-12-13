package io.github.cloudqiu.spo2tracker.acceptance

import android.content.Context
import android.util.Base64
import androidx.test.core.app.ApplicationProvider
import androidx.test.platform.app.InstrumentationRegistry
import io.github.cloudqiu.spo2tracker.adapters.pairing.EncryptedPairingRepository
import io.github.cloudqiu.spo2tracker.adapters.pairing.OkHttpPairingClient
import io.github.cloudqiu.spo2tracker.adapters.pairing.QrPayloadParser
import io.github.cloudqiu.spo2tracker.adapters.persistence.PendingUploadEntity
import io.github.cloudqiu.spo2tracker.adapters.persistence.RoomPendingUploadRepository
import io.github.cloudqiu.spo2tracker.adapters.persistence.RoomReadingRepository
import io.github.cloudqiu.spo2tracker.adapters.persistence.TrackerDatabase
import io.github.cloudqiu.spo2tracker.adapters.upload.OkHttpReadingUploadClient
import io.github.cloudqiu.spo2tracker.application.PairingUseCases
import io.github.cloudqiu.spo2tracker.application.ReadingClock
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.application.UploadUseCases
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.DeviceRegistration
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.PairingQr
import io.github.cloudqiu.spo2tracker.domain.ReceiptStatus
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.ServerIdentityMismatchException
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
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test

/**
 * The phone side of the two-phone workflow, against the backend of the network.
 *
 * The run needs a backend the phone can reach and a pairing code the operator
 * issued for it. The harness of the acceptance run hands the code over as the
 * base64 of the payload of the contract, so the phone reads it with the very
 * parser it reads a scanned code with:
 *
 * ```text
 * -Pandroid.testInstrumentationRunnerArguments.payload=<base64 of the payload>
 * ```
 *
 * Without the code the tests are skipped, so the suite stays green on a machine
 * that runs no backend.
 */
class LanAcceptanceTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val arguments = InstrumentationRegistry.getArguments()
    private val databaseName = "acceptance-test-${UUID.randomUUID()}.db"
    private val zone = ZoneId.of("Asia/Shanghai")

    private lateinit var database: TrackerDatabase
    private lateinit var code: PairingQr

    @Before
    fun prepare() {
        val encoded = arguments.getString("payload")
        assumeTrue("the acceptance run needs a pairing code", !encoded.isNullOrBlank())
        val payload = String(Base64.decode(encoded, Base64.DEFAULT), Charsets.UTF_8)
        code = QrPayloadParser.parse(payload)
        database = TrackerDatabase.open(context, databaseName)
    }

    @After
    fun closeDatabase() {
        // Without a pairing code the scenario has nothing to claim, so the
        // preparation gave up and the database was never opened.
        if (!this::database.isInitialized) return
        database.close()
        context.deleteDatabase(databaseName)
    }

    @Test
    fun thePhoneClaimsTheCodeAndKeepsTheCredentialInItsKeystore() = runBlocking {
        val registration = registration()

        assertEquals(code.endpoint, registration.endpoint)
        assertEquals(code.serverKeySha256, registration.serverKeySha256)
        assertTrue(registration.uploadToken.isNotBlank())

        // The credential lives in the protected storage of the phone, so a new
        // repository reads the very same registration.
        assertEquals(registration, EncryptedPairingRepository(context).load())
    }

    @Test
    fun thePhoneRefusesTheCodeOfAnotherBackend() = runBlocking {
        registration()

        val other = PairingQr.of(
            version = 1,
            endpoint = code.endpoint,
            serverKeySha256 = "A".repeat(43),
            pairingCode = "a_code_of_another_backend",
            expiresAt = Instant.now().plusSeconds(300),
        )

        val failure = runCatching { pairing().pair(other, PHONE_LABEL) }.exceptionOrNull()

        assertTrue(
            "the code of another backend is refused",
            failure is ServerIdentityMismatchException,
        )
    }

    @Test
    fun aReadingThatWaitsForTheBackendSurvivesTheRestartOfThePhone() = runBlocking {
        val registration = registration()
        val reading = capture(LocalDate.parse("2026-12-07"))

        // The backend is down, so the transfer fails and changes nothing.
        val failure = runCatching {
            OkHttpReadingUploadClient().upload(
                endpoint = "https://127.0.0.1:1/api/v1",
                serverKeySha256 = registration.serverKeySha256,
                uploadToken = registration.uploadToken,
                revisions = listOf(reading),
            )
        }
        assertTrue("the transfer to a backend that is down fails", failure.isFailure)

        assertEquals(1, pending().pendingCount())
        assertEquals(0, pending().uploadedCount())

        // The phone starts again, so the database is opened again.
        reopenDatabase()

        assertEquals(listOf(reading), history(LocalDate.parse("2026-12-07")))
        assertEquals(
            "the reading still waits for the backend",
            1,
            pending().pendingCount(),
        )
        assertEquals(0, pending().uploadedCount())
    }

    @Test
    fun theBackendTakesTheReadingAndARepeatedUploadAddsNoDuplicate() = runBlocking {
        registration()
        val reading = capture(LocalDate.parse("2026-12-08"))

        val report = upload().upload()

        assertEquals(1, report.receipts.size)
        assertEquals(ReceiptStatus.Stored, report.receipts[0].status)
        assertEquals(0, pending().pendingCount())
        assertEquals(1, pending().uploadedCount())

        // The phone did not learn that the batch arrived, so it sends it again.
        database.readingDao().insertPendingUpload(
            PendingUploadEntity(reading.readingId.toString(), reading.revision),
        )
        assertEquals(1, pending().pendingCount())

        val again = upload().upload()

        assertEquals(1, again.receipts.size)
        assertEquals(
            "the very same revision is a duplicate",
            ReceiptStatus.Duplicate,
            again.receipts[0].status,
        )
        assertEquals(0, pending().pendingCount())
        assertEquals(
            "the backend keeps one reading, not two",
            1,
            pending().uploadedCount(),
        )
        assertEquals(listOf(reading), history(LocalDate.parse("2026-12-08")))
    }

    /**
     * The registration of this phone, which it claims once and then keeps.
     */
    private suspend fun registration(): DeviceRegistration {
        val repository = EncryptedPairingRepository(context)
        val stored = repository.load()
        if (stored != null) return stored
        return pairing().pair(code, PHONE_LABEL)
    }

    private fun pairing() = PairingUseCases(
        EncryptedPairingRepository(context),
        OkHttpPairingClient(),
        ReadingClock { Instant.now() },
    )

    private fun upload() = UploadUseCases(
        pending(),
        EncryptedPairingRepository(context),
        OkHttpReadingUploadClient(),
    )

    private fun pending() = RoomPendingUploadRepository(database)

    private fun readings() = ReadingUseCases(RoomReadingRepository(database)) { Instant.now() }

    private suspend fun capture(date: LocalDate): ReadingRevision {
        val measurement = Measurement(
            spo2 = SpO2(975),
            heartRate = HeartRate(67),
            measuredAt = date.atTime(0, 30).atZone(zone).toInstant(),
            enteredTimeZone = zone,
            enteredOffset = ZoneOffset.ofHours(8),
        )
        return readings().capture(subject(), CheckpointId.MORNING_QUIET, measurement, date)
    }

    private suspend fun subject(): Subject =
        Subject(registration().subjectId, zone)

    private suspend fun history(date: LocalDate): List<ReadingRevision> =
        readings().history(subject(), date, date)

    private fun reopenDatabase() {
        database.close()
        database = TrackerDatabase.open(context, databaseName)
    }

    private companion object {
        const val PHONE_LABEL = "Caregiver phone A"
    }
}