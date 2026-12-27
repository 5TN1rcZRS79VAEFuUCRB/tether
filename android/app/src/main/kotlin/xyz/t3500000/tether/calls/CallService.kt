package xyz.t3500000.tether.calls

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import xyz.t3500000.tether.MainActivity
import xyz.t3500000.tether.Notifications
import xyz.t3500000.tether.R
import xyz.t3500000.tether.TetherApp

/**
 * Keeps a call going while Tether is in the background or the screen is off,
 * with an ongoing notification to get back to it or hang up.
 */
class CallService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val tether = (application as TetherApp).tether
        val calls = tether.calls
        if (intent?.action == ACTION_HANG_UP) {
            calls.hangUp()
            return START_NOT_STICKY
        }
        if (intent?.action == ACTION_STOP_SHARING) {
            calls.stopScreenShare()
            return START_NOT_STICKY
        }
        val call = calls.active.value
        if (call == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, "Ongoing calls", NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java)
                .setAction(Notifications.ACTION_SHOW_CALL)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val hangUp = PendingIntent.getService(
            this, 1, Intent(this, CallService::class.java).setAction(ACTION_HANG_UP), PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(call.title)
            .setContentText(if (call.video) "Video call" else "Call")
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            .setContentIntent(open)
            .apply {
                val person = tether.notifications.ongoing(this, call.title, calls.pictureId(call))
                // Android keeps the status bar up for calls in this style, even in full screen.
                if (call.fullScreen) {
                    addAction(0, "Hang Up", hangUp)
                } else {
                    setStyle(NotificationCompat.CallStyle.forOngoingCall(person, hangUp))
                }
                val since = call.since.value ?: return@apply
                setWhen(System.currentTimeMillis() - (SystemClock.elapsedRealtime() - since))
                setShowWhen(true)
                setUsesChronometer(true)
            }
            .build()
        var types = 0
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            types = ServiceInfo.FOREGROUND_SERVICE_TYPE_PHONE_CALL
            // Android only lets a call keep using these in the background if
            // the service says so, and only says so if they're allowed.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                if (granted(Manifest.permission.RECORD_AUDIO)) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
                if (call.camera.value && granted(Manifest.permission.CAMERA)) {
                    types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
                }
            }
        }
        ServiceCompat.startForeground(this, NOTIFICATION, notification, types)
        return START_NOT_STICKY
    }

    private fun granted(permission: String) =
        ContextCompat.checkSelfPermission(this, permission) == PackageManager.PERMISSION_GRANTED

    companion object {
        private const val CHANNEL = "call"
        private const val NOTIFICATION = 1
        private const val ACTION_HANG_UP = "xyz.t3500000.tether.HANG_UP"
        private const val ACTION_STOP_SHARING = "xyz.t3500000.tether.STOP_SHARING"

        /** Shown while the screen is shared (Android insists on one). */
        fun sharingNotification(context: Context, title: String): Notification {
            val open = PendingIntent.getActivity(
                context,
                0,
                Intent(context, MainActivity::class.java)
                    .setAction(Notifications.ACTION_SHOW_CALL)
                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE,
            )
            val stop = PendingIntent.getService(
                context, 2, Intent(context, CallService::class.java).setAction(ACTION_STOP_SHARING),
                PendingIntent.FLAG_IMMUTABLE,
            )
            return NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setColor(Notifications.COLOR)
                .setContentTitle("Sharing your screen")
                .setContentText("With $title")
                .setOngoing(true)
                .setContentIntent(open)
                .addAction(0, "Stop Sharing", stop)
                .build()
        }

        /** Start, or show the call as it is now (e.g. once the camera is on). */
        fun show(context: Context) {
            ContextCompat.startForegroundService(context, Intent(context, CallService::class.java))
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, CallService::class.java))
        }
    }
}
