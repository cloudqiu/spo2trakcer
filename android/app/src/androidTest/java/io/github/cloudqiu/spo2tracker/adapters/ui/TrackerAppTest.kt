package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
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
import java.util.concurrent.ConcurrentHashMap
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class TrackerAppTest {
    @get:Rule
    val compose = createComposeRule()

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

    @Test
    fun showsReadingsAndReturnsToTodayFromBothTabs() {
        compose.setContent {
            TrackerApp(sample, refreshToday = { }, history = { _, _ -> TrackerHeader("History") }) { _, _, _ -> }
        }

        compose.onNodeWithTag("tab_today").assertIsSelected()
        compose.onNodeWithText("1 of 4 checkpoints logged").assertIsDisplayed()
        compose.onNodeWithText("97.5%").assertIsDisplayed()
        compose.onNodeWithText("67 bpm").assertIsDisplayed()

        compose.onNodeWithTag("tab_history").performClick().assertIsSelected()
        compose.onNodeWithText("Morning quiet").assertDoesNotExist()
        compose.onNodeWithTag("tab_settings").performClick().assertIsSelected()
        compose.onNodeWithTag("tab_today").performClick().assertIsSelected()
        compose.onNodeWithText("Morning quiet").assertIsDisplayed()
    }

    @Test
    fun allCheckpointsRemainReachableAtTwoTimesFontScale() {
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale = 2f)) {
                TrackerApp(sample, refreshToday = { }, history = { _, _ -> }) { _, _, _ -> }
            }
        }

        for (label in listOf("Morning quiet", "Lunchtime", "Movement", "Sleep time")) {
            compose.onNodeWithText(label).performScrollTo().assertIsDisplayed()
        }
        compose.onNodeWithText("97.5%").performScrollTo().assertIsDisplayed()
        compose.onNodeWithTag("tab_today").assertIsDisplayed()
    }

    @Test
    fun transitionsFromLoadingThroughRetryToAnEmptyDay() {
        val state = mutableStateOf<TodayState>(TodayState.Loading)
        var requests = 0
        compose.setContent {
            TrackerApp(
                state.value,
                refreshToday = {
                    requests++
                    if (requests > 1) state.value = TodayState.Ready(date, emptyMap())
                },
                history = { _, _ -> },
            ) { _, _, _ -> }
        }

        compose.onNodeWithText("Loading today’s readings…").assertIsDisplayed()
        compose.runOnIdle { state.value = TodayState.Unavailable }
        compose.onNodeWithText("Couldn’t load today’s readings.").assertIsDisplayed()
        compose.onNodeWithText("Try again").performClick()
        compose.onNodeWithText("0 of 4 checkpoints logged").assertIsDisplayed()
        compose.onNodeWithText("Morning quiet").assertIsDisplayed()
    }

    @Test
    fun eachReminderOpensAnEditorWithItsOwnCheckpointAndDate() {
        val first = CheckpointId.MOVEMENT to date
        val second = CheckpointId.SLEEP_TIME to date.plusDays(1)
        val target = mutableStateOf<Pair<CheckpointId, LocalDate>?>(first)
        val opened = ConcurrentHashMap.newKeySet<Pair<CheckpointId, LocalDate>>()
        var consumed = 0
        compose.setContent {
            TrackerApp(
                TodayState.Loading,
                refreshToday = { },
                reminderTarget = target.value,
                onCheckpointOpened = {
                    consumed++
                    target.value = null
                },
                history = { _, _ -> },
            ) { checkpoint, date, _ ->
                val editor = viewModel<EditorTargetModel>(
                    factory = viewModelFactory { initializer { EditorTargetModel(checkpoint to date) } },
                )
                SideEffect { opened += editor.target }
            }
        }

        compose.waitUntil(timeoutMillis = 5_000) { first in opened }
        compose.runOnIdle { target.value = second }
        compose.waitUntil(timeoutMillis = 5_000) { second in opened }
        compose.runOnIdle { assertEquals(2, consumed) }
    }

    private class EditorTargetModel(val target: Pair<CheckpointId, LocalDate>) : ViewModel()
}
