package io.github.cloudqiu.spo2tracker.adapters.persistence

import androidx.room.Dao
import androidx.room.Insert
import androidx.room.Query
import androidx.room.Upsert

@Dao
internal interface ReadingDao {
    @Query(
        """
        SELECT * FROM current_readings
        WHERE subject_id = :subjectId
          AND tracking_epoch_day = :trackingEpochDay
          AND checkpoint_id = :checkpointId
        """,
    )
    suspend fun currentReading(
        subjectId: String,
        trackingEpochDay: Long,
        checkpointId: String,
    ): CurrentReadingEntity?

    @Query(
        """
        SELECT revisions.*
        FROM current_readings AS active
        JOIN reading_revisions AS revisions
          ON revisions.reading_id = active.reading_id AND revisions.revision = active.revision
        WHERE active.subject_id = :subjectId
          AND active.tracking_epoch_day BETWEEN :fromEpochDay AND :throughEpochDay
          AND (:checkpointId IS NULL OR active.checkpoint_id = :checkpointId)
        """,
    )
    suspend fun currentRevisions(
        subjectId: String,
        fromEpochDay: Long,
        throughEpochDay: Long,
        checkpointId: String?,
    ): List<ReadingRevisionEntity>

    @Insert
    suspend fun insertRevision(revision: ReadingRevisionEntity)

    @Upsert
    suspend fun setCurrentReading(reading: CurrentReadingEntity)

    @Insert
    suspend fun insertPendingUpload(upload: PendingUploadEntity)

    @Query(
        """
        SELECT revisions.*
        FROM pending_uploads AS pending
        JOIN reading_revisions AS revisions
          ON revisions.reading_id = pending.reading_id AND revisions.revision = pending.revision
        ORDER BY pending.reading_id, pending.revision
        """,
    )
    suspend fun pendingRevisions(): List<ReadingRevisionEntity>

    @Query("DELETE FROM pending_uploads WHERE reading_id = :readingId AND revision = :revision")
    suspend fun deletePendingUpload(readingId: String, revision: Int)

    @Query("SELECT COUNT(DISTINCT reading_id) FROM pending_uploads")
    suspend fun pendingReadingCount(): Int

    @Query(
        """
        SELECT COUNT(DISTINCT reading_id) FROM reading_revisions
        WHERE reading_id NOT IN (SELECT reading_id FROM pending_uploads)
        """,
    )
    suspend fun uploadedReadingCount(): Int
}
