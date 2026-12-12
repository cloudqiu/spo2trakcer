package io.github.cloudqiu.spo2tracker.adapters.localization

import android.content.Context
import android.content.res.Configuration
import android.os.LocaleList
import androidx.appcompat.app.AppCompatDelegate
import androidx.core.os.LocaleListCompat

/**
 * The language the app shows.
 *
 * The caregiver may follow the language of the phone or choose one of the
 * languages of the app. The choice belongs to the phone, so it survives a
 * restart, and the app is started again in the new language.
 */
enum class AppLanguage(val tag: String?) {
    /** The language of the phone. */
    System(null),

    /** English. */
    English("en"),

    /** Simplified Chinese. */
    Chinese("zh-CN"),
}

/**
 * The language the app shows now.
 */
fun currentLanguage(): AppLanguage {
    val locales = AppCompatDelegate.getApplicationLocales()
    if (locales.isEmpty) return AppLanguage.System
    return when (locales[0]?.language) {
        "en" -> AppLanguage.English
        "zh" -> AppLanguage.Chinese
        else -> AppLanguage.System
    }
}

/**
 * Shows the app in the given language.
 *
 * The phone keeps the choice, and the app starts again in the new language.
 */
fun applyLanguage(language: AppLanguage) {
    val locales = language.tag
        ?.let { LocaleListCompat.forLanguageTags(it) }
        ?: LocaleListCompat.getEmptyLocaleList()
    AppCompatDelegate.setApplicationLocales(locales)
}

/**
 * The context that carries the given language.
 */
fun Context.contextForLanguage(language: AppLanguage): Context {
    val tag = language.tag ?: return this
    val configuration = Configuration(resources.configuration)
    configuration.setLocales(LocaleList.forLanguageTags(tag))
    return createConfigurationContext(configuration)
}

/**
 * The context that carries the language the caregiver chose.
 *
 * The reminders are built outside of an activity, so they need a context that
 * knows the language of the app.
 */
fun Context.localizedContext(): Context =
    contextForLanguage(currentLanguage())
