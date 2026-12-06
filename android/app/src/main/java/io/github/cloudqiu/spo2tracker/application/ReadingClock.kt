package io.github.cloudqiu.spo2tracker.application

import java.time.Instant

fun interface ReadingClock {
    fun now(): Instant
}
