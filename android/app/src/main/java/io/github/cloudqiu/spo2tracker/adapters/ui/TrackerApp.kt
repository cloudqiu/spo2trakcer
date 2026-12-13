package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import io.github.cloudqiu.spo2tracker.R
import io.github.cloudqiu.spo2tracker.domain.CheckpointId
import java.time.LocalDate

private const val ReadingEditorRoutePattern = "reading/{checkpoint}/{date}"
private const val PairingRoute = "pairing"
private const val BackfillRoute = "backfill"

private enum class Destination(@get:StringRes val title: Int, val icon: ImageVector) {
    TODAY(R.string.tab_today, TrackerIcons.today),
    HISTORY(R.string.tab_history, TrackerIcons.history),
    SETTINGS(R.string.tab_settings, TrackerIcons.settings);

    val route: String = name.lowercase()
}

@Composable
internal fun TrackerApp(
    today: TodayState,
    refreshToday: () -> Unit,
    reminderTarget: Pair<CheckpointId, LocalDate>? = null,
    onCheckpointOpened: () -> Unit = {},
    history: @Composable (onBackfill: () -> Unit, openReading: (CheckpointId, LocalDate) -> Unit) -> Unit,
    transfer: TransferState = TransferState(),
    onUpload: () -> Unit = {},
    refreshTransfer: () -> Unit = {},
    settings: @Composable (onPair: () -> Unit) -> Unit = { TrackerHeader(stringResource(Destination.SETTINGS.title)) },
    pairing: @Composable (onBack: () -> Unit) -> Unit = { TrackerHeader(stringResource(R.string.pairing_title)) },
    backfill: @Composable (onBack: () -> Unit, openReading: (CheckpointId, LocalDate) -> Unit) -> Unit = { _, _ -> },
    editor: @Composable (CheckpointId, LocalDate, () -> Unit) -> Unit,
) {
    val navController = rememberNavController()
    val backStackEntry by navController.currentBackStackEntryAsState()
    val currentToday by rememberUpdatedState(today)
    val currentRefresh by rememberUpdatedState(refreshToday)
    val currentReminderTarget by rememberUpdatedState(reminderTarget)
    val currentOpened by rememberUpdatedState(onCheckpointOpened)
    val currentHistory by rememberUpdatedState(history)
    val currentTransfer by rememberUpdatedState(transfer)
    val currentOnUpload by rememberUpdatedState(onUpload)
    val currentRefreshTransfer by rememberUpdatedState(refreshTransfer)
    val currentSettings by rememberUpdatedState(settings)
    val currentPairing by rememberUpdatedState(pairing)
    val currentEditor by rememberUpdatedState(editor)
    val currentBackfill by rememberUpdatedState(backfill)
    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) DarkColors else LightColors) {
        val colors = MaterialTheme.colorScheme
        Scaffold(
            modifier = Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)),
            containerColor = colors.background,
            contentWindowInsets = WindowInsets(0, 0, 0, 0),
            bottomBar = {
                if (backStackEntry?.destination?.route != ReadingEditorRoutePattern &&
                    backStackEntry?.destination?.route != PairingRoute &&
                    backStackEntry?.destination?.route != BackfillRoute
                ) {
                    NavigationBar(containerColor = colors.surface, tonalElevation = 0.dp) {
                        Destination.entries.forEach { destination ->
                            NavigationBarItem(
                                modifier = Modifier.testTag("tab_${destination.route}"),
                                selected = (backStackEntry?.destination?.route ?: Destination.TODAY.route) == destination.route,
                                onClick = {
                                    navController.navigate(destination.route) {
                                        popUpTo(navController.graph.findStartDestination().id) { saveState = true }
                                        launchSingleTop = true
                                        restoreState = true
                                    }
                                },
                                icon = { Icon(destination.icon, contentDescription = null) },
                                label = { Text(stringResource(destination.title)) },
                                colors = NavigationBarItemDefaults.colors(
                                    selectedIconColor = colors.onPrimaryContainer,
                                    selectedTextColor = colors.onSurface,
                                    indicatorColor = colors.primaryContainer,
                                    unselectedIconColor = colors.onSurfaceVariant,
                                    unselectedTextColor = colors.onSurfaceVariant,
                                ),
                            )
                        }
                    }
                }
            },
        ) { padding ->
            val requested = currentReminderTarget
            LaunchedEffect(requested) {
                if (requested != null) {
                    val (checkpoint, date) = requested
                    val current = navController.currentBackStackEntry
                    val sameEditor = current?.destination?.route == ReadingEditorRoutePattern &&
                        current.arguments?.getString("checkpoint") == checkpoint.code &&
                        current.arguments?.getString("date") == date.toString()
                    if (!sameEditor) navController.navigate("reading/${checkpoint.code}/$date")
                    currentOpened()
                }
            }
            NavHost(navController, Destination.TODAY.route, Modifier.fillMaxSize().padding(padding)) {
                composable(Destination.TODAY.route) {
                    LifecycleResumeEffect(Unit) {
                        currentRefresh()
                        currentRefreshTransfer()
                        onPauseOrDispose { }
                    }
                    TodayScreen(currentToday, currentRefresh, { checkpoint, date ->
                        navController.navigate("reading/${checkpoint.code}/$date") { launchSingleTop = true }
                    }, currentTransfer, currentOnUpload)
                }
                composable(Destination.HISTORY.route) {
                    currentHistory(
                        { navController.navigate(BackfillRoute) { launchSingleTop = true } },
                        { checkpoint, date ->
                            navController.navigate("reading/${checkpoint.code}/$date") { launchSingleTop = true }
                        },
                    )
                }
                composable(BackfillRoute) { entry ->
                    currentBackfill(
                        { if (navController.currentBackStackEntry == entry) navController.popBackStack() },
                        { checkpoint, date ->
                            navController.navigate("reading/${checkpoint.code}/$date") { launchSingleTop = true }
                        },
                    )
                }
                composable(Destination.SETTINGS.route) {
                    currentSettings { navController.navigate(PairingRoute) { launchSingleTop = true } }
                }
                composable(PairingRoute) { entry ->
                    currentPairing {
                        if (navController.currentBackStackEntry == entry) navController.popBackStack()
                    }
                }
                composable(ReadingEditorRoutePattern) { entry ->
                    val checkpointCode = entry.arguments?.getString("checkpoint")
                    val checkpoint = CheckpointId.entries.first { it.code == checkpointCode }
                    val date = LocalDate.parse(checkNotNull(entry.arguments?.getString("date")))
                    currentEditor(checkpoint, date) {
                        if (navController.currentBackStackEntry == entry) navController.popBackStack()
                    }
                }
            }
        }
    }
}

@Composable
internal fun TrackerHeader(
    title: String,
    date: String? = null,
    progress: String? = null,
    action: (@Composable () -> Unit)? = null,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.inverseSurface)
            .statusBarsPadding()
            .padding(horizontal = 24.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        val textColor = MaterialTheme.colorScheme.inverseOnSurface
        action?.let { it() }
        date?.let { Text(it, color = textColor, style = MaterialTheme.typography.bodyMedium) }
        Text(
            text = title,
            modifier = Modifier.semantics { heading() },
            color = textColor,
            style = MaterialTheme.typography.headlineLarge.copy(fontFamily = FontFamily.Serif),
        )
        progress?.let { Text(it, color = textColor, style = MaterialTheme.typography.bodyMedium) }
    }
}

private val LightColors = lightColorScheme(
    primary = Color(0xFF295843),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFE4EEE4),
    onPrimaryContainer = Color(0xFF295843),
    background = Color(0xFFFAF8F1),
    onBackground = Color(0xFF202D27),
    surface = Color(0xFFFFFDF8),
    onSurface = Color(0xFF202D27),
    onSurfaceVariant = Color(0xFF52635A),
    outlineVariant = Color(0xFFE1E6DA),
    inverseSurface = Color(0xFF254D3C),
    inverseOnSurface = Color(0xFFF6FBF4),
)

private val DarkColors = darkColorScheme(
    primary = Color(0xFFAEE0BC),
    onPrimary = Color(0xFF173726),
    primaryContainer = Color(0xFF354D40),
    onPrimaryContainer = Color(0xFFD9EEE0),
    background = Color(0xFF1C211F),
    onBackground = Color(0xFFEDF3EB),
    surface = Color(0xFF282F2B),
    onSurface = Color(0xFFEDF3EB),
    onSurfaceVariant = Color(0xFFBAC9C0),
    outlineVariant = Color(0xFF404C44),
    inverseSurface = Color(0xFF2F5745),
    inverseOnSurface = Color(0xFFF6FBF4),
)
