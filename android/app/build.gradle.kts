import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.androidx.room)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.ksp)
}

// The key that signs a release build.
//
// The key never comes with the repository. Its settings are read from
// android/keystore.properties when that file is there, and from the
// environment otherwise, so a clone of the repository builds everywhere. A
// build without them stays unsigned and says so.
val signingSettings = Properties()
val signingFile = rootProject.file("keystore.properties")
if (signingFile.exists()) {
    signingFile.inputStream().use { stream -> signingSettings.load(stream) }
}

// The value of a setting of the key, from the file or from the environment.
fun signingSetting(name: String): String? =
    (signingSettings.getProperty(name) ?: System.getenv(name))?.takeIf { it.isNotBlank() }

// The settings of the key, when every one of them is at hand.
val releaseKey = listOf(
    "SPO2_KEYSTORE_PATH",
    "SPO2_KEYSTORE_PASSWORD",
    "SPO2_KEY_ALIAS",
    "SPO2_KEY_PASSWORD",
).mapNotNull { name -> signingSetting(name)?.let { name to it } }.toMap().takeIf { it.size == 4 }

if (signingSetting("SPO2_KEYSTORE_PATH") != null && releaseKey == null) {
    logger.warn("The settings of the signing key are incomplete, so the release build stays unsigned.")
}

android {
    namespace = "io.github.cloudqiu.spo2tracker"
    compileSdk = 36
    buildToolsVersion = "36.1.0"

    defaultConfig {
        applicationId = "io.github.cloudqiu.spo2tracker"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildFeatures {
        compose = true
    }

    signingConfigs {
        // The release build is signed only when the key is at hand. Without
        // it the build stays unsigned, which is what a clone of the
        // repository does.
        if (releaseKey != null) {
            create("release") {
                storeFile = rootProject.file(releaseKey.getValue("SPO2_KEYSTORE_PATH"))
                storePassword = releaseKey.getValue("SPO2_KEYSTORE_PASSWORD")
                keyAlias = releaseKey.getValue("SPO2_KEY_ALIAS")
                keyPassword = releaseKey.getValue("SPO2_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        getByName("release") {
            signingConfig = signingConfigs.findByName("release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

room {
    schemaDirectory("$projectDir/schemas")
}

dependencies {
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.appcompat)
    implementation(libs.androidx.camera.camera2)
    implementation(libs.androidx.camera.core)
    implementation(libs.androidx.camera.lifecycle)
    implementation(libs.androidx.camera.view)
    implementation(libs.mlkit.barcode.scanning)
    implementation(libs.okhttp)
    implementation(libs.androidx.compose.foundation.layout)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.datastore.preferences)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.androidx.room.runtime)
    implementation(libs.kotlinx.coroutines.core)
    ksp(libs.androidx.room.compiler)

    testImplementation(libs.junit)
    // The JSON of the platform is a stub in the unit tests, so the real one is
    // used there to read the payload of a pairing code.
    testImplementation(libs.json)
    debugImplementation(libs.androidx.compose.ui.test.manifest)
    androidTestImplementation(platform(libs.androidx.compose.bom))
    androidTestImplementation(libs.androidx.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.test.core)
    androidTestImplementation(libs.androidx.test.espresso.core)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.junit)
}
