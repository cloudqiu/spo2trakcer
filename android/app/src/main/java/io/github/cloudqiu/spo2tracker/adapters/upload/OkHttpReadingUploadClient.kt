package io.github.cloudqiu.spo2tracker.adapters.upload

import io.github.cloudqiu.spo2tracker.adapters.network.pinnedHttpClient
import io.github.cloudqiu.spo2tracker.application.ReadingUploadClient
import io.github.cloudqiu.spo2tracker.domain.CredentialRefusedException
import io.github.cloudqiu.spo2tracker.domain.MalformedUploadAnswerException
import io.github.cloudqiu.spo2tracker.domain.ReceiptStatus
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.UploadError
import io.github.cloudqiu.spo2tracker.domain.UploadReceipt
import io.github.cloudqiu.spo2tracker.domain.UploadRefusedException
import io.github.cloudqiu.spo2tracker.domain.UploadUnreachableException
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * Sends the readings of a phone to the backend.
 *
 * The credential of the phone proves that it may send the readings of the
 * subject. The address and the key of the backend come from the code the
 * phone paired with, so the readings cannot go to another backend.
 */
class OkHttpReadingUploadClient : ReadingUploadClient {
    override suspend fun upload(
        endpoint: String,
        serverKeySha256: String,
        uploadToken: String,
        revisions: List<ReadingRevision>,
    ): List<UploadReceipt> = withContext(Dispatchers.IO) {
        val body = JSONObject()
            .put("readings", JSONArray().apply { revisions.forEach { put(it.toJson()) } })
            .toString()
            .toRequestBody(JSON)

        val request = Request.Builder()
            .url(endpoint + "/reading-batches")
            .header(AUTHORIZATION, "Bearer " + uploadToken)
            .post(body)
            .build()

        try {
            pinnedHttpClient(serverKeySha256).newCall(request).execute().use { response ->
                read(response.body.string(), response.code)
            }
        } catch (failure: IOException) {
            throw UploadUnreachableException(failure.message ?: "the network failed")
        }
    }

    /**
     * The receipts of the answer of the backend.
     */
    private fun read(body: String, status: Int): List<UploadReceipt> {
        if (status !in 200..299) {
            when (status) {
                400, 413 -> throw UploadRefusedException("the backend answered " + status)
                401, 403 -> throw CredentialRefusedException()
                else -> throw UploadUnreachableException("the backend answered " + status)
            }
        }
        val json = try {
            JSONObject(body)
        } catch (failure: JSONException) {
            throw MalformedUploadAnswerException("the answer is not a JSON object")
        }
        val receipts = json.optJSONArray("receipts")
            ?: throw MalformedUploadAnswerException("the answer carries no receipts")
        return try {
            buildList {
                for (index in 0 until receipts.length()) {
                    add(receiptOf(receipts.getJSONObject(index)))
                }
            }
        } catch (failure: JSONException) {
            throw MalformedUploadAnswerException("the answer carries no receipts of the revisions")
        } catch (failure: IllegalArgumentException) {
            throw MalformedUploadAnswerException("the answer carries no receipts of the revisions")
        }
    }

    private companion object {
        const val AUTHORIZATION = "Authorization"
        val JSON = "application/json".toMediaType()
    }
}

/**
 * One receipt of the answer of the backend.
 */
internal fun receiptOf(json: JSONObject): UploadReceipt {
    val status = when (json.getString("status")) {
        "stored" -> ReceiptStatus.Stored
        "duplicate" -> ReceiptStatus.Duplicate
        "superseded" -> ReceiptStatus.Superseded
        "rejected" -> ReceiptStatus.Rejected
        else -> throw MalformedUploadAnswerException("a receipt carries an unknown outcome")
    }
    val error = json.optJSONObject("error")?.let {
        UploadError(it.getString("code"), it.getString("detail"))
    }
    return UploadReceipt(
        readingId = UUID.fromString(json.getString("reading_id")),
        revision = json.getInt("revision"),
        status = status,
        error = error,
    )
}

/**
 * The revision as the contract wants it.
 */
internal fun ReadingRevision.toJson(): JSONObject = JSONObject()
    .put("reading_id", readingId.toString())
    .put("revision", revision)
    .put("tracking_date", checkpoint.trackingDate.toString())
    .put("checkpoint_id", checkpoint.checkpointId.code)
    .put(
        "measurement",
        JSONObject()
            .put("spo2_percent", measurement.spo2.tenthsOfPercent / 10.0)
            .put("heart_rate_bpm", measurement.heartRate.beatsPerMinute)
            .put("measured_at", measurement.measuredAt.toString())
            .put("entered_time_zone", measurement.enteredTimeZone.id)
            .put("entered_offset_minutes", measurement.enteredOffset.totalSeconds / 60),
    )
