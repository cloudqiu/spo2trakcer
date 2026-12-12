package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import io.github.cloudqiu.spo2tracker.domain.UploadFailure
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/**
 * What the phone tells the caregiver about the readings and the backend.
 */
class TransferSectionTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun showsThePendingAndUploadedCounts() {
        compose.setContent {
            TransferSection(TransferState(pending = 3, uploaded = 12), onUpload = {})
        }

        compose.onNodeWithText("3 readings wait for the backend, 12 are there.").assertIsDisplayed()
    }

    @Test
    fun sendsTheReadingsWhenTheButtonIsTapped() {
        var sent = 0
        compose.setContent {
            TransferSection(TransferState(), onUpload = { sent++ })
        }

        compose.onNodeWithTag("upload_readings").performClick()

        assertEquals(1, sent)
    }

    @Test
    fun tellsThatThePhoneIsNotPaired() {
        compose.setContent {
            TransferSection(TransferState(phase = TransferPhase.NotPaired), onUpload = {})
        }

        compose.onNodeWithText("This phone is not paired with a backend yet.").assertIsDisplayed()
    }

    @Test
    fun tellsThatTheBackendCouldNotBeReached() {
        compose.setContent {
            TransferSection(
                TransferState(phase = TransferPhase.Failed(UploadFailure.Unreachable)),
                onUpload = {},
            )
        }

        compose.onNodeWithText(
            "The backend could not be reached. The readings stay on this phone.",
        ).assertIsDisplayed()
    }
}
