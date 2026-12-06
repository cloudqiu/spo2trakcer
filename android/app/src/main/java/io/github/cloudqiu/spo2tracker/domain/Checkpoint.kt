package io.github.cloudqiu.spo2tracker.domain

import java.time.LocalDate
import java.util.UUID

enum class CheckpointId(val code: String) {
    MORNING_QUIET("morning_quiet"),
    LUNCHTIME("lunchtime"),
    MOVEMENT("movement"),
    SLEEP_TIME("sleep_time"),
}

data class CheckpointKey(
    val subjectId: UUID,
    val trackingDate: LocalDate,
    val checkpointId: CheckpointId,
)
