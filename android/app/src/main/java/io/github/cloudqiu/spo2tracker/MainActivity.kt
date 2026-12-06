package io.github.cloudqiu.spo2tracker

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import io.github.cloudqiu.spo2tracker.adapters.ui.HistoryRoute
import io.github.cloudqiu.spo2tracker.adapters.ui.HistoryViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.ReadingEditorRoute
import io.github.cloudqiu.spo2tracker.adapters.ui.ReadingEditorViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.TodayViewModel
import io.github.cloudqiu.spo2tracker.adapters.ui.TrackerApp

class MainActivity : ComponentActivity() {
    private val todayModel by viewModels<TodayViewModel> {
        val tracker = application as TrackerApplication
        viewModelFactory {
            initializer { TodayViewModel(tracker.readings, tracker.clock, tracker::localSubject) }
        }
    }
    private val historyModel by viewModels<HistoryViewModel> {
        val tracker = application as TrackerApplication
        viewModelFactory {
            initializer { HistoryViewModel(tracker.readings, tracker.clock, tracker::localSubject) }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT))

        val tracker = application as TrackerApplication
        setContent {
            TrackerApp(
                today = todayModel.state.collectAsStateWithLifecycle().value,
                refreshToday = todayModel::refresh,
                history = { HistoryRoute(historyModel) },
            ) { checkpoint, date, close ->
                val model = viewModel<ReadingEditorViewModel>(
                    factory = viewModelFactory {
                        initializer {
                            ReadingEditorViewModel(checkpoint, date, tracker.readings, tracker.clock, tracker::localSubject)
                        }
                    },
                )
                ReadingEditorRoute(checkpoint, model, close)
            }
        }
    }
}
