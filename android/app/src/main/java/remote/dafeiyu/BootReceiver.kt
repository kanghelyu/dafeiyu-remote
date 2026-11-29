package remote.dafeiyu

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build

/** Only posts an opt-in reminder; it never restarts capture or a remote session. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        if (intent?.action != Intent.ACTION_BOOT_COMPLETED || !HostPreferences.bootReminder(context)) return
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return
        val app = context.applicationContext
        val manager = app.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(
                NotificationChannel(
                    REMINDER_CHANNEL,
                    app.getString(R.string.host_boot_notification_channel),
                    NotificationManager.IMPORTANCE_DEFAULT,
                ).apply { description = app.getString(R.string.host_boot_notification_body) },
            )
        }
        val open = Intent(app, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra(MainActivity.EXTRA_BOOT_REMINDER, true)
        }
        val pending = PendingIntent.getActivity(
            app,
            1,
            open,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification.Builder(app, REMINDER_CHANNEL)
            .setSmallIcon(android.R.drawable.ic_menu_compass)
            .setContentTitle(app.getString(R.string.host_boot_notification_title))
            .setContentText(app.getString(R.string.host_boot_notification_body))
            .setContentIntent(pending)
            .setAutoCancel(true)
            .setCategory(Notification.CATEGORY_REMINDER)
            .build()
        try {
            manager.notify(REMINDER_ID, notification)
        } catch (_: SecurityException) {
            // A user may revoke notification access between boot and delivery.
        }
    }

    private companion object {
        const val REMINDER_CHANNEL = "boot_share_reminder"
        const val REMINDER_ID = 72
    }
}
