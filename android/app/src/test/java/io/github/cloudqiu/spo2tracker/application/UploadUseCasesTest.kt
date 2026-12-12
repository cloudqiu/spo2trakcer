package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.CheckpointKey
import io.github.cloudqiu.spo2tracker.domain.DeviceRegistration
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.NotPairedException
import io.github.cloudqiu.spo2tracker.domain.ReceiptStatus
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.SpO2
import io.github.cloudqiu.spo2tracker.domain.UploadReceipt
import io.github.cloudqiu.spo2tracker.domain.UploadUnreachableException
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class UploadUseCasesTest {
    private val fingerprint = "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o"
    private val subject = UUID.fromString("10000000-0000-4000-8000-000000000001")
    private val device = UUID.fromString("20000000-0000-4000-8000-000000000001")
    private val trackingDate = LocalDate.parse("2026-12-06")
    private val measurement = Measurement(
        spo2 = SpO2(975),
        heartRate = HeartRate(67),
        measuredAt = Instant.parse("2026-12-06T16:20:00Z"),
        enteredTimeZone = ZoneId.of("Asia/Shanghai"),
        enteredOffset = ZoneOffset.ofHours(8),
    )

    private fun revision(number: Int) = ReadingRevision(
        readingId = UUID.fromString("30000000-0000-4000-8000-" + number.toString().padStart(12, '0')),
        checkpoint = CheckpointKey(subject, trackingDate, CheckpointId.SLEEP_TIME),
        revision = 1,
        measurement = measurement,
    )

    private class MemoryPendingRepository(
        var stored: List<ReadingRevision> = emptyList(),
        var uploaded: Int = 0,
    ) : PendingUploadRepository {
        val acknowledged = mutableListOf<UploadReceipt>()

        override suspend fun pending(): List<ReadingRevision> = stored

        override suspend fun acknowledge(receipts: List<UploadReceipt>) {
            acknowledged += receipts
            stored = stored.filter { revision ->
                receipts.none { it.readingId == revision.readingId && it.revision == revision.revision }
            }
        }

        override suspend fun pendingCount(): Int = stored.size

        override suspend fun uploadedCount(): Int = uploaded
    }

    private class MemoryPairingRepository(var stored: DeviceRegistration? = null) : PairingRepository {
        override suspend fun load(): DeviceRegistration? = stored

        override suspend fun save(registration: DeviceRegistration) {
            stored = registration
        }

        override suspend fun clear() {
            stored = null
        }
    }

    private class FakeClient(
        private val answer: (List<ReadingRevision>) -> List<UploadReceipt>,
    ) : ReadingUploadClient {
        val batches = mutableListOf<List<ReadingRevision>>()
        var endpoint: String? = null
        var token: String? = null

        override suspend fun upload(
            endpoint: String,
            serverKeySha256: String,
            uploadToken: String,
            revisions: List<ReadingRevision>,
        ): List<UploadReceipt> {
            this.endpoint = endpoint
            this.token = uploadToken
            batches += revisions
            return answer(revisions)
        }
    }

    private fun registration() = DeviceRegistration(
        endpoint = "https://192.168.1.42:8443/api/v1",
        serverKeySha256 = fingerprint,
        subjectId = subject,
        deviceId = device,
        uploadToken = "a_token_of_the_device",
    )

    private fun useCases(
        pending: PendingUploadRepository,
        pairing: PairingRepository,
        client: ReadingUploadClient,
    ) = UploadUseCases(pending, pairing, client)

    @Test
    fun sendsTheReadingsThatWaitAndForgetsTheAcknowledgedOnes() = runBlocking {
        val first = revision(1)
        val second = revision(2)
        val pending = MemoryPendingRepository(stored = listOf(first, second))
        val client = FakeClient { revisions ->
            revisions.map { UploadReceipt(it.readingId, it.revision, ReceiptStatus.Stored) }
        }
        val useCases = useCases(pending, MemoryPairingRepository(registration()), client)

        val report = useCases.upload()

        assertEquals(listOf(first, second), client.batches.single())
        assertEquals("https://192.168.1.42:8443/api/v1", client.endpoint)
        assertEquals("a_token_of_the_device", client.token)
        assertEquals(2, pending.acknowledged.size)
        assertEquals(emptyList<ReadingRevision>(), pending.stored)
        assertEquals(0, report.status.pending)
        assertEquals(0, report.refused)
    }

    @Test
    fun keepsTheRefusedReadingsOnThePhone() = runBlocking {
        val first = revision(1)
        val second = revision(2)
        val pending = MemoryPendingRepository(stored = listOf(first, second))
        val client = FakeClient { revisions ->
            revisions.map { revision ->
                if (revision.readingId == first.readingId) {
                    UploadReceipt(revision.readingId, revision.revision, ReceiptStatus.Stored)
                } else {
                    UploadReceipt(revision.readingId, revision.revision, ReceiptStatus.Rejected)
                }
            }
        }
        val useCases = useCases(pending, MemoryPairingRepository(registration()), client)

        val report = useCases.upload()

        assertEquals(listOf(first.readingId to 1), pending.acknowledged.map { it.readingId to it.revision })
        assertEquals(listOf(second), pending.stored)
        assertEquals(1, report.status.pending)
        assertEquals(1, report.refused)
    }

    @Test
    fun keepsEveryReadingWhenTheBackendCannotBeReached() = runBlocking {
        val pending = MemoryPendingRepository(stored = listOf(revision(1)))
        val client = FakeClient { throw UploadUnreachableException("the network failed") }
        val useCases = useCases(pending, MemoryPairingRepository(registration()), client)

        val failure = runCatching { useCases.upload() }.exceptionOrNull()

        assertTrue(failure is UploadUnreachableException)
        assertEquals(listOf(revision(1)), pending.stored)
        assertTrue(pending.acknowledged.isEmpty())
    }

    @Test
    fun refusesToSendWithoutAPairing() = runBlocking {
        val pending = MemoryPendingRepository(stored = listOf(revision(1)))
        val client = FakeClient { emptyList() }
        val useCases = useCases(pending, MemoryPairingRepository(), client)

        val failure = runCatching { useCases.upload() }.exceptionOrNull()

        assertTrue(failure is NotPairedException)
        assertTrue(client.batches.isEmpty())
        assertEquals(listOf(revision(1)), pending.stored)
    }

    @Test
    fun needsNoPairingWhenThereIsNothingToSend() = runBlocking {
        val pending = MemoryPendingRepository(stored = emptyList(), uploaded = 4)
        val client = FakeClient { emptyList() }
        val useCases = useCases(pending, MemoryPairingRepository(), client)

        val report = useCases.upload()

        assertTrue(client.batches.isEmpty())
        assertEquals(0, report.status.pending)
        assertEquals(4, report.status.uploaded)
    }

    @Test
    fun sendsTheReadingsInBatchesOfOneHundred() = runBlocking {
        val revisions = (1..101).map { revision(it) }
        val pending = MemoryPendingRepository(stored = revisions)
        val client = FakeClient { batch ->
            batch.map { UploadReceipt(it.readingId, it.revision, ReceiptStatus.Stored) }
        }
        val useCases = useCases(pending, MemoryPairingRepository(registration()), client)

        useCases.upload()

        assertEquals(listOf(100, 1), client.batches.map { it.size })
    }

    @Test
    fun reportsThePendingAndUploadedCounts() = runBlocking {
        val pending = MemoryPendingRepository(stored = listOf(revision(1)), uploaded = 7)
        val client = FakeClient { emptyList() }
        val useCases = useCases(pending, MemoryPairingRepository(registration()), client)

        val status = useCases.status()

        assertEquals(1, status.pending)
        assertEquals(7, status.uploaded)
    }
}
