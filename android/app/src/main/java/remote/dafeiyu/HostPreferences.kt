package remote.dafeiyu

import android.content.Context

internal object HostPreferences {
    private const val NAME = "host_preferences"
    private const val BOOT_REMINDER = "boot_reminder"

    fun bootReminder(context: Context): Boolean =
        context.applicationContext.getSharedPreferences(NAME, Context.MODE_PRIVATE)
            .getBoolean(BOOT_REMINDER, false)

    fun setBootReminder(context: Context, enabled: Boolean) {
        context.applicationContext.getSharedPreferences(NAME, Context.MODE_PRIVATE)
            .edit().putBoolean(BOOT_REMINDER, enabled).apply()
    }
}
