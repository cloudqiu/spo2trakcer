package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.NotPairedException
import io.github.cloudqiu.spo2tracker.domain.Upload
import io.github.cloudqiu.spo2tracker.domain.UploadReceipt

/**
 * How many readings wait for the backend and how many it has taken.
 */
data class TransferStatus(
    val pending: Int,
    val uploaded: Int,
)

/**
 * What one upload did.
 */
data class TransferReport(
    val status: TransferStatus,
    val receipts: List<UploadReceipt>,
) {
    /** The revisions the backend refused. */
    val refused: Int
        get() = receipts.count { !it.isAcknowledged }
}

/**
 * The upload of the readings of the phone.
 *
 * The phone sends the readings that wait for the backend and forgets only the
 * ones the backend has taken. A transfer that does not happen leaves every
 * reading on the phone, so nothing is lost and the next try sends the same
 * readings with the same ids.
 */
class UploadUseCases(
    private val pending: PendingUploadRepository,
    private val pairing: PairingRepository,
    private val client: ReadingUploadClient,
) {
    /** What the phone knows about its readings and the backend. */
    suspend fun status(): TransferStatus =
        TransferStatus(pending.pendingCount(), pending.uploadedCount())

    /**
     * Sends the readings that wait for the backend.
     */
    suspend fun upload(): TransferReport {
        val revisions = pending.pending()
        if (revisions.isEmpty()) return TransferReport(status(), emptyList())

        val registration = pairing.load() ?: throw NotPairedException()
        val receipts = mutableListOf<UploadReceipt>()
        for (batch in revisions.chunked(Upload.MAXIMUM_BATCH_SIZE)) {
            val answer = client.upload(
                endpoint = registration.endpoint,
                serverKeySha256 = registration.serverKeySha256,
                uploadToken = registration.uploadToken,
                revisions = batch,
            )
            // The receipts arrive after the backend has written the batch, so
            // only now may the phone forget the revisions it has.
            pending.acknowledge(answer.filter { it.isAcknowledged })
            receipts += answer
        }
        return TransferReport(status(), receipts)
    }
}
