package io.github.cloudqiu.spo2tracker.domain

import java.util.UUID

data class ReadingRevision(
    val readingId: UUID,
    val checkpoint: CheckpointKey,
    val revision: Int,
    val measurement: Measurement,
) {
    init {
        require(revision > 0) { "A reading revision must be positive." }
    }

    fun revise(measurement: Measurement): ReadingRevision {
        check(revision < Int.MAX_VALUE) { "The reading reached the maximum revision number." }
        return copy(revision = revision + 1, measurement = measurement)
    }
}
