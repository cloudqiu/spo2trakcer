package io.github.cloudqiu.spo2tracker.adapters.persistence

import androidx.room.withTransaction
import io.github.cloudqiu.spo2tracker.application.PendingUploadRepository
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.UploadReceipt

/**
 * The readings of the phone that wait for the backend.
 *
 * The row of a revision leaves this table only when the backend says that it
 * has the revision. A refused revision stays, so the phone can offer it again
 * and no reading is lost by a transfer that does not happen.
 */
internal class RoomPendingUploadRepository(
    private val database: TrackerDatabase,
) : PendingUploadRepository {
    private val dao = database.readingDao()

    override suspend fun pending(): List<ReadingRevision> =
        dao.pendingRevisions().map(ReadingRevisionEntity::toDomain)

    override suspend fun acknowledge(receipts: List<UploadReceipt>) {
        val taken = receipts.filter { it.isAcknowledged }
        if (taken.isEmpty()) return
        database.withTransaction {
            for (receipt in taken) {
                dao.deletePendingUpload(receipt.readingId.toString(), receipt.revision)
            }
        }
    }

    override suspend fun pendingCount(): Int = dao.pendingReadingCount()

    override suspend fun uploadedCount(): Int = dao.uploadedReadingCount()
}
