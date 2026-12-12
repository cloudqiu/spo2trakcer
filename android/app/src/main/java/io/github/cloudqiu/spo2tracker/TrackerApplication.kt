package io.github.cloudqiu.spo2tracker

import android.app.Application
import android.content.Context
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import io.github.cloudqiu.spo2tracker.adapters.notifications.AlarmReminderScheduler
import io.github.cloudqiu.spo2tracker.adapters.pairing.EncryptedPairingRepository
import io.github.cloudqiu.spo2tracker.adapters.pairing.OkHttpPairingClient
import io.github.cloudqiu.spo2tracker.adapters.persistence.DataStoreReminderRepository
import io.github.cloudqiu.spo2tracker.adapters.persistence.RoomPendingUploadRepository
import io.github.cloudqiu.spo2tracker.adapters.persistence.RoomReadingRepository
import io.github.cloudqiu.spo2tracker.adapters.persistence.TrackerDatabase
import io.github.cloudqiu.spo2tracker.adapters.upload.OkHttpReadingUploadClient
import io.github.cloudqiu.spo2tracker.application.PairingUseCases
import io.github.cloudqiu.spo2tracker.application.ReadingClock
import io.github.cloudqiu.spo2tracker.application.ReadingUseCases
import io.github.cloudqiu.spo2tracker.application.ReminderUseCases
import io.github.cloudqiu.spo2tracker.application.UploadUseCases
import io.github.cloudqiu.spo2tracker.domain.Subject
import java.time.Instant
import java.time.ZoneId
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

private val Context.subjectProfile by preferencesDataStore("subject_profile")
private val localSubjectId = stringPreferencesKey("local_subject_id")
private val trackingTimeZone = stringPreferencesKey("tracking_time_zone")

class TrackerApplication : Application() {
    internal val clock = ReadingClock(Instant::now)

    private val database by lazy { TrackerDatabase.open(this) }

    private val pairingRepository by lazy { EncryptedPairingRepository(this) }

    internal val readings by lazy {
        ReadingUseCases(RoomReadingRepository(database), clock)
    }

    internal val pairing by lazy {
        PairingUseCases(pairingRepository, OkHttpPairingClient(), clock)
    }

    internal val uploads by lazy {
        UploadUseCases(
            RoomPendingUploadRepository(database),
            pairingRepository,
            OkHttpReadingUploadClient(),
        )
    }

    internal val reminders by lazy {
        ReminderUseCases(DataStoreReminderRepository(this), AlarmReminderScheduler(this, clock), ::localSubject)
    }

    override fun onCreate() {
        super.onCreate()
        CoroutineScope(SupervisorJob() + Dispatchers.Default).launch {
            try {
                reminders.rescheduleAll()
            } catch (_: Exception) {
                // Changing a reminder in Settings schedules it again.
            }
        }
    }

    internal suspend fun localSubject(): Subject {
        val profile = subjectProfile.edit { values ->
            if (values[localSubjectId] == null) values[localSubjectId] = UUID.randomUUID().toString()
            if (values[trackingTimeZone] == null) {
                val deviceZone = ZoneId.systemDefault().id
                values[trackingTimeZone] = if (deviceZone in ZoneId.getAvailableZoneIds()) deviceZone else "UTC"
            }
        }
        return Subject(
            id = UUID.fromString(checkNotNull(profile[localSubjectId])),
            trackingTimeZone = ZoneId.of(checkNotNull(profile[trackingTimeZone])),
        )
    }
}
