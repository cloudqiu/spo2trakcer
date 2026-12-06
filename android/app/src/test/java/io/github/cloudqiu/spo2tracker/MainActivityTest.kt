package io.github.cloudqiu.spo2tracker

import androidx.activity.ComponentActivity
import org.junit.Assert.assertTrue
import org.junit.Test

class MainActivityTest {
    @Test
    fun launcherActivityProvidesAComposeHost() {
        assertTrue(ComponentActivity::class.java.isAssignableFrom(MainActivity::class.java))
    }
}
