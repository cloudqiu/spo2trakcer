package io.github.cloudqiu.spo2tracker.adapters.upload

import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.CheckpointKey
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.MalformedUploadAnswerException
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.ReceiptStatus
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.SpO2
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.UUID
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UploadPayloadTest {
    private val readingId = UUID.fromString("30000000-0000-4000-8000-000000000001")
    private val revision = ReadingRevision(
        readingId = readingId,
        checkpoint = CheckpointKey(
            subjectId = UUID.fromString("10000000-0000-4000-8000-000000000001"),
            trackingDate = LocalDate.parse("2026-12-06"),
            checkpointId = CheckpointId.SLEEP_TIME,
        ),
        revision = 2,
        measurement = Measurement(
            spo2 = SpO2(975),
            heartRate = HeartRate(67),
            measuredAt = Instant.parse("2026-12-06T16:20:00Z"),
            enteredTimeZone = ZoneId.of("Asia/Shanghai"),
            enteredOffset = ZoneOffset.ofHours(8),
        ),
    )

    @Test
    fun writesTheRevisionAsTheContractWantsIt() {
        val json = revision.toJson()

        assertEquals(readingId.toString(), json.getString("reading_id"))
        assertEquals(2, json.getInt("revision"))
        assertEquals("2026-12-06", json.getString("tracking_date"))
        assertEquals("sleep_time", json.getString("checkpoint_id"))

        val measurement = json.getJSONObject("measurement")
        assertEquals(97.5, measurement.getDouble("spo2_percent"), 0.0001)
        assertEquals(67, measurement.getInt("heart_rate_bpm"))
        assertEquals("2026-12-06T16:20:00Z", measurement.getString("measured_at"))
        assertEquals("Asia/Shanghai", measurement.getString("entered_time_zone"))
        assertEquals(480, measurement.getInt("entered_offset_minutes"))
    }

    @Test
    fun writesNoFieldThatTheContractDoesNotKnow() {
        val json = revision.toJson()

        assertEquals(
            setOf("reading_id", "revision", "tracking_date", "checkpoint_id", "measurement"),
            json.keys().asSequence().toSet(),
        )
    }

    @Test
    fun readsTheReceiptsOfTheAnswer() {
        val receipt = receiptOf(
            JSONObject(
                """
                {
                  "reading_id": "30000000-0000-4000-8000-000000000001",
                  "revision": 2,
                  "status": "stored"
                }
                """.trimIndent(),
            ),
        )

        assertEquals(readingId, receipt.readingId)
        assertEquals(2, receipt.revision)
        assertEquals(ReceiptStatus.Stored, receipt.status)
        assertTrue(receipt.isAcknowledged)
        assertNull(receipt.error)
    }

    @Test
    fun readsARefusedReceiptWithItsReason() {
        val receipt = receiptOf(
            JSONObject(
                """
                {
                  "reading_id": "30000000-0000-4000-8000-000000000001",
                  "revision": 2,
                  "status": "rejected",
                  "error": { "code": "invalid_measurement", "detail": "the heart rate is too low" }
                }
                """.trimIndent(),
            ),
        )

        assertEquals(ReceiptStatus.Rejected, receipt.status)
        assertTrue(!receipt.isAcknowledged)
        assertEquals("invalid_measurement", receipt.error?.code)
        assertEquals("the heart rate is too low", receipt.error?.detail)
    }

    @Test
    fun refusesAReceiptWithAnUnknownOutcome() {
        val failure = runCatching {
            receiptOf(
                JSONObject(
                    """
                    {
                      "reading_id": "30000000-0000-4000-8000-000000000001",
                      "revision": 2,
                      "status": "teleported"
                    }
                    """.trimIndent(),
                ),
            )
        }.exceptionOrNull()

        assertTrue(failure is MalformedUploadAnswerException)
    }
}
