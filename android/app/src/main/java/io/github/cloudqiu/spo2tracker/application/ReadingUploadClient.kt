package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.UploadReceipt

/**
 * The backend a phone sends its readings to.
 *
 * The fingerprint of the key of the backend belongs to the phone, because the
 * phone knows the backend it is paired with.
 */
interface ReadingUploadClient {
    /**
     * Sends a batch of revisions and returns one receipt per revision.
     */
    suspend fun upload(
        endpoint: String,
        serverKeySha256: String,
        uploadToken: String,
        revisions: List<ReadingRevision>,
    ): List<UploadReceipt>
}
