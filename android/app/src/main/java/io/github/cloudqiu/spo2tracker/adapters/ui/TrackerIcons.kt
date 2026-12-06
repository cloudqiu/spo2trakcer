package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp

internal object TrackerIcons {
    val morning = outline("Morning", "M3 16H21 M5 20H19 M8 16 A4 4 0 0 1 16 16 M12 5V8 M5 9L7 11 M19 9L17 11")
    val lunch = outline(
        "Lunch",
        "M16 12 A4 4 0 1 1 8 12 A4 4 0 1 1 16 12 M12 2V5 M12 19V22 M2 12H5 M19 12H22 " +
            "M5 5L7 7 M17 17L19 19 M19 5L17 7 M7 17L5 19",
    )
    val movement = outline(
        "Movement",
        "M15 5.5 A1.5 1.5 0 1 1 12 5.5 A1.5 1.5 0 1 1 15 5.5 M6 11L9 8L12 9L15 12H19 " +
            "M12 9L10 14L14 16L16 21 M10 14L8 18H4",
    )
    val sleep = outline("Sleep", "M19.6 15.5A8.2 8.2 0 1 1 8.5 4.4A7.6 7.6 0 0 0 19.6 15.5Z")
    val today = outline("Today", "M5 4H19Q21 4 21 6V19Q21 21 19 21H5Q3 21 3 19V6Q3 4 5 4Z M7 2V6 M17 2V6 M3 9H21 M8 13H10 M14 13H16 M8 17H10")
    val history = outline("History", "M4 4V20H21 M7 15L11 11L14 14L20 7 M17 7H20V10")
    val settings = outline(
        "Settings",
        "M4 6H20 M4 12H20 M4 18H20 M8 4V8 M16 10V14 M10 16V20",
    )
    val chevronDown = outline("Chevron down", "M7 10L12 15L17 10")
}

private fun outline(name: String, path: String): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).addPath(
        pathData = PathParser().parsePathString(path).toNodes(),
        stroke = SolidColor(Color.Black),
        strokeLineWidth = 1.7f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ).build()
