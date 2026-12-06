package io.github.cloudqiu.spo2tracker.adapters.persistence

import androidx.room.ColumnInfo
import androidx.room.Entity
import androidx.room.ForeignKey
import androidx.room.Index

@Entity(
    tableName = "reading_revisions",
    primaryKeys = ["reading_id", "revision"],
)
internal data class ReadingRevisionEntity(
    @ColumnInfo(name = "reading_id") val readingId: String,
    val revision: Int,
    @ColumnInfo(name = "subject_id") val subjectId: String,
    @ColumnInfo(name = "tracking_epoch_day") val trackingEpochDay: Long,
    @ColumnInfo(name = "checkpoint_id") val checkpointId: String,
    @ColumnInfo(name = "spo2_tenths_percent") val spo2TenthsPercent: Int,
    @ColumnInfo(name = "heart_rate_bpm") val heartRateBpm: Int,
    @ColumnInfo(name = "measured_at") val measuredAt: String,
    @ColumnInfo(name = "entered_time_zone") val enteredTimeZone: String,
    @ColumnInfo(name = "entered_offset_minutes") val enteredOffsetMinutes: Int,
)

@Entity(
    tableName = "current_readings",
    primaryKeys = ["subject_id", "tracking_epoch_day", "checkpoint_id"],
    foreignKeys = [
        ForeignKey(
            entity = ReadingRevisionEntity::class,
            parentColumns = ["reading_id", "revision"],
            childColumns = ["reading_id", "revision"],
        ),
    ],
    indices = [Index(value = ["reading_id", "revision"], unique = true)],
)
internal data class CurrentReadingEntity(
    @ColumnInfo(name = "subject_id") val subjectId: String,
    @ColumnInfo(name = "tracking_epoch_day") val trackingEpochDay: Long,
    @ColumnInfo(name = "checkpoint_id") val checkpointId: String,
    @ColumnInfo(name = "reading_id") val readingId: String,
    val revision: Int,
)

@Entity(
    tableName = "pending_uploads",
    primaryKeys = ["reading_id", "revision"],
    foreignKeys = [
        ForeignKey(
            entity = ReadingRevisionEntity::class,
            parentColumns = ["reading_id", "revision"],
            childColumns = ["reading_id", "revision"],
        ),
    ],
)
internal data class PendingUploadEntity(
    @ColumnInfo(name = "reading_id") val readingId: String,
    val revision: Int,
)
