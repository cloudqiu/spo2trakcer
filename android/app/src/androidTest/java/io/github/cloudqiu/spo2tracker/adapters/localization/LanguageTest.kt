package io.github.cloudqiu.spo2tracker.adapters.localization

import android.content.Context
import android.content.res.Configuration
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.adapters.ui.TodayState
import io.github.cloudqiu.spo2tracker.adapters.ui.TrackerApp
import io.github.cloudqiu.spo2tracker.adapters.ui.checkpointTitleRes
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import io.github.cloudqiu.spo2tracker.domain.CheckpointKey
import io.github.cloudqiu.spo2tracker.domain.HeartRate
import io.github.cloudqiu.spo2tracker.domain.Measurement
import io.github.cloudqiu.spo2tracker.domain.ReadingRevision
import io.github.cloudqiu.spo2tracker.domain.SpO2
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.UUID
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The language of the app: the texts of the caregiver and the ids of the checkpoints.
 */
class LanguageTest {
    @get:Rule
    val compose = createComposeRule()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val date = LocalDate.parse("2026-12-06")
    private val morning = ReadingRevision(
        readingId = UUID.randomUUID(),
        checkpoint = CheckpointKey(UUID.randomUUID(), date, CheckpointId.MORNING_QUIET),
        revision = 1,
        measurement = Measurement(
            SpO2(975), HeartRate(67), Instant.parse("2026-12-05T23:16:00Z"),
            ZoneId.of("Asia/Shanghai"), ZoneOffset.ofHours(8),
        ),
    )
    private val sample = TodayState.Ready(date, mapOf(CheckpointId.MORNING_QUIET to morning))

    /**
     * The texts that are the same in every language: the name of the app, the
     * unit of a value and the names the languages give themselves.
     */
    private val unchanged = setOf(
        "app_name",
        "spo2_readout",
        "history_date_span",
        "language_english",
        "language_chinese",
    )

    @Test
    fun everyStringHasAChineseTranslation() {
        val english = context.resources
        val chinese = context.contextForLanguage(AppLanguage.Chinese).resources

        val strings = R.string::class.java.fields.associate { it.name to it.getInt(null) }

        for ((name, id) in strings) {
            val translation = chinese.getString(id)
            assertTrue("the translation of " + name + " is missing", translation.isNotBlank())
            if (name !in unchanged) {
                assertNotEquals(
                    "the translation of " + name + " is the English text",
                    english.getString(id),
                    translation,
                )
            }
        }
    }

    @Test
    fun theTextsOfTheRemindersFollowTheLanguage() {
        val chinese = context.contextForLanguage(AppLanguage.Chinese)
        val title = chinese.getString(checkpointTitleRes(CheckpointId.MORNING_QUIET))

        assertEquals("晨间静息", title)
        assertEquals("晨间静息读数", chinese.getString(R.string.reminder_notification_title, title))
        assertEquals("点击以记录血氧饱和度和心率。", chinese.getString(R.string.reminder_notification_body))
    }

    @Test
    fun theCheckpointIdsDoNotChangeWithTheLanguage() {
        val chinese = context.contextForLanguage(AppLanguage.Chinese)

        assertEquals(
            listOf("morning_quiet", "lunchtime", "movement", "sleep_time"),
            CheckpointId.entries.map { it.code },
        )
        assertNotEquals(
            context.getString(checkpointTitleRes(CheckpointId.MORNING_QUIET)),
            chinese.getString(checkpointTitleRes(CheckpointId.MORNING_QUIET)),
        )
    }

    @Test
    fun theChineseTextsFitANarrowPhoneWithLargeText() {
        showAtNarrowWidth(context.contextForLanguage(AppLanguage.Chinese))

        compose.onNodeWithText("晨间静息").performScrollTo().assertIsDisplayed()
        compose.onAllNodesWithText("今日")[0].assertIsDisplayed()
    }

    @Test
    fun theEnglishTextsFitANarrowPhoneWithLargeText() {
        showAtNarrowWidth(context.contextForLanguage(AppLanguage.English))

        compose.onNodeWithText("Morning quiet").performScrollTo().assertIsDisplayed()
        compose.onAllNodesWithText("Today")[0].assertIsDisplayed()
    }

    /**
     * Shows the app in the given language on a narrow phone with large text.
     */
    private fun showAtNarrowWidth(language: Context) {
        val configuration = Configuration(language.resources.configuration)
        compose.setContent {
            CompositionLocalProvider(
                LocalContext provides language,
                LocalConfiguration provides configuration,
                LocalDensity provides Density(density = 1f, fontScale = 2f),
            ) {
                Box(Modifier.width(320.dp)) {
                    TrackerApp(sample, refreshToday = { }, history = { _, _ -> }) { _, _, _ -> }
                }
            }
        }
    }
}
