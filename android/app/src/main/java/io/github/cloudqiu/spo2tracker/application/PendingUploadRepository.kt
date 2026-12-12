package io.github.cloudqiu.spo2tracker.application

import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.UploadReceipt

/**
 * The readings of the phone that wait for the backend.
 *
 * A revision stays here until the backend says that it has it. The readings
 * are never lost by a transfer that does not happen.
 */
interface PendingUploadRepository {
    /** The revisions that wait for the backend. */
    suspend fun pending(): List<ReadingRevision>

    /**
     * Forgets the revisions the backend has taken.
     *
     * A refused revision stays on the phone, because the backend did not take
     * it.
     */
    suspend fun acknowledge(receipts: List<UploadReceipt>)

    /** How many readings wait for the backend. */
    suspend fun pendingCount(): Int

    /** How many readings the backend has taken. */
    suspend fun uploadedCount(): Int
}
