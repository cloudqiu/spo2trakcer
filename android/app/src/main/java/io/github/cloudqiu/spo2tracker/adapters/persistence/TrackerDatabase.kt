package io.github.cloudqiu.spo2tracker.adapters.persistence

import android.content.Context
import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase

@Database(
    entities = [ReadingRevisionEntity::class, CurrentReadingEntity::class, PendingUploadEntity::class],
    version = 1,
    exportSchema = true,
)
internal abstract class TrackerDatabase : RoomDatabase() {
    abstract fun readingDao(): ReadingDao

    companion object {
        fun open(context: Context, name: String = "spo2-tracker.db"): TrackerDatabase =
            Room.databaseBuilder(context.applicationContext, TrackerDatabase::class.java, name).build()
    }
}
