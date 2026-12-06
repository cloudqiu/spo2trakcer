package io.github.cloudqiu.spo2tracker.adapters.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.cloudqiu.spo2tracker.R
import java.text.NumberFormat
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

@Composable
internal fun ReadingTrendChart(
    title: String,
    series: HistorySeries,
    bounds: ClosedFloatingPointRange<Double>,
    from: LocalDate,
    through: LocalDate,
) {
    val colors = MaterialTheme.colorScheme
    val locale = LocalConfiguration.current.locales[0]
    val format = NumberFormat.getIntegerInstance(locale).apply { isGroupingUsed = false }
    val dateFormat = DateTimeFormatter.ofLocalizedDate(FormatStyle.SHORT).withLocale(locale)
    val description = stringResource(R.string.history_chart_description, title, series.points.size, series.dayCount)
    val chartHeight = 104.dp
    Surface(shape = RoundedCornerShape(16.dp), color = colors.surface) {
        Column(Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(
                    modifier = Modifier.height(chartHeight),
                    verticalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(format.format(bounds.endInclusive), style = MaterialTheme.typography.labelSmall)
                    Text(format.format(bounds.start), style = MaterialTheme.typography.labelSmall)
                }
                Column(Modifier.weight(1f)) {
                    Canvas(
                        Modifier.fillMaxWidth().height(chartHeight).semantics {
                            role = Role.Image
                            contentDescription = description
                        },
                    ) {
                        val inset = 4.dp.toPx()
                        val innerWidth = (size.width - 2 * inset).coerceAtLeast(0f)
                        val innerHeight = (size.height - 2 * inset).coerceAtLeast(0f)
                        val daySpan = (series.dayCount - 1).coerceAtLeast(1)
                        val valueSpan = bounds.endInclusive - bounds.start
                        fun position(point: HistoryPoint) = Offset(
                            x = inset + innerWidth * point.dayIndex / daySpan,
                            y = inset + innerHeight * ((bounds.endInclusive - point.value) / valueSpan).toFloat(),
                        )
                        for (index in 0..2) {
                            val y = inset + innerHeight * index / 2
                            drawLine(colors.outlineVariant, Offset(inset, y), Offset(inset + innerWidth, y), 1.dp.toPx())
                        }
                        series.segments.forEach { segment ->
                            drawLine(colors.primary, position(segment.from), position(segment.through), 2.dp.toPx(), StrokeCap.Round)
                        }
                        series.points.forEach { point ->
                            drawCircle(colors.primary, radius = 3.dp.toPx(), center = position(point))
                        }
                    }
                    Row(Modifier.fillMaxWidth()) {
                        Text(dateFormat.format(from), Modifier.weight(1f), style = MaterialTheme.typography.labelSmall)
                        Text(
                            dateFormat.format(through),
                            Modifier.weight(1f),
                            style = MaterialTheme.typography.labelSmall,
                            textAlign = TextAlign.End,
                        )
                    }
                }
            }
        }
    }
}
