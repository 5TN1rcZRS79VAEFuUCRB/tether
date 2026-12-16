package xyz.t3500000.tether

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.RingtoneManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.Message

/**
 * What Tether shows outside the app. Everything here is decrypted on the
 * phone; the push that woke it carried nothing but "check your inbox".
 */
class Notifications(private val context: Context) {
    private val manager = NotificationManagerCompat.from(context)

    init {
        val system = context.getSystemService(NotificationManager::class.java)
        system.createNotificationChannels(
            listOf(
                NotificationChannel(MESSAGES, "Messages", NotificationManager.IMPORTANCE_HIGH),
                NotificationChannel(INCOMING, "Incoming calls", NotificationManager.IMPORTANCE_HIGH).apply {
                    setSound(
                        RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE),
                        AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
                            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                            .build(),
                    )
                    enableVibration(true)
                    vibrationPattern = longArrayOf(0, 800, 800)
                },
                NotificationChannel(MISSED, "Missed calls", NotificationManager.IMPORTANCE_DEFAULT),
            ),
        )
    }

    private fun allowed() = manager.areNotificationsEnabled()

    /** A new message, unless that conversation is on screen. */
    @android.annotation.SuppressLint("MissingPermission")
    /** [late]: it waited while the phone kept Tether asleep; it updates the chat's notification without a sound. */
    fun message(message: Message, title: String, kind: ConversationKind, late: Boolean = false) {
        if (!allowed()) return
        val sender = Person.Builder().setName(message.senderUsername).setKey(message.senderUserId).build()
        val me = Person.Builder().setName("You").build()
        val style = NotificationCompat.MessagingStyle(me)
            .setGroupConversation(kind == ConversationKind.GROUP)
            .addMessage(message.preview, message.sentAt, sender)
        if (kind == ConversationKind.GROUP) style.conversationTitle = title
        val notification = NotificationCompat.Builder(context, MESSAGES)
            .setSmallIcon(R.drawable.ic_launcher_foreground)
            .setStyle(style)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setContentIntent(open(message.conversationId))
            .setAutoCancel(true)
            .setWhen(message.sentAt)
            .setSilent(late)
            .build()
        manager.notify(message.conversationId, MESSAGE_ID, notification)
    }

    fun clearMessages(conversationId: String) = manager.cancel(conversationId, MESSAGE_ID)

    /** Read on another device: its notifications here are old news. */
    fun clearRead(isRead: (String) -> Boolean) {
        manager.activeNotifications
            .filter { it.id == MESSAGE_ID && it.tag != null && isRead(it.tag) }
            .forEach { manager.cancel(it.tag, MESSAGE_ID) }
    }

    /** Ring with the screen off or Tether in the background. */
    @android.annotation.SuppressLint("MissingPermission")
    fun incomingCall(ringing: Ringing, seconds: Long) {
        if (!allowed()) return
        val caller = Person.Builder().setName(ringing.caller).setImportant(true).build()
        val ringScreen = PendingIntent.getActivity(
            context, 2, Intent(context, MainActivity::class.java).setAction(ACTION_RINGING),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val answer = PendingIntent.getActivity(
            context, 3,
            Intent(context, MainActivity::class.java)
                .setAction(ACTION_ANSWER)
                .putExtra(EXTRA_CONVERSATION, ringing.conversationId)
                .putExtra(EXTRA_CALL, ringing.callId)
                .putExtra(EXTRA_VIDEO, ringing.video),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val decline = PendingIntent.getBroadcast(
            context, 4,
            Intent(context, DeclineReceiver::class.java)
                .putExtra(EXTRA_CONVERSATION, ringing.conversationId)
                .putExtra(EXTRA_CALL, ringing.callId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, INCOMING)
            .setSmallIcon(R.drawable.ic_launcher_foreground)
            .setContentTitle(ringing.caller)
            .setContentText(if (ringing.video) "Incoming video call" else "Incoming call")
            .setStyle(NotificationCompat.CallStyle.forIncomingCall(caller, decline, answer).setIsVideo(ringing.video))
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setFullScreenIntent(ringScreen, true)
            .setContentIntent(ringScreen)
            .setOngoing(true)
            .setTimeoutAfter(seconds * 1000)
            .build()
        notification.flags = notification.flags or android.app.Notification.FLAG_INSISTENT
        manager.notify(INCOMING_ID, notification)
    }

    fun stopRinging() = manager.cancel(INCOMING_ID)

    @android.annotation.SuppressLint("MissingPermission")
    fun missedCall(text: String, conversationId: String) {
        if (!allowed()) return
        val notification = NotificationCompat.Builder(context, MISSED)
            .setSmallIcon(R.drawable.ic_launcher_foreground)
            .setContentTitle(text)
            .setCategory(NotificationCompat.CATEGORY_MISSED_CALL)
            .setContentIntent(open(conversationId))
            .setAutoCancel(true)
            .build()
        manager.notify(conversationId, MISSED_ID, notification)
    }

    private fun open(conversationId: String) = PendingIntent.getActivity(
        context, conversationId.hashCode(),
        Intent(context, MainActivity::class.java)
            .setAction(ACTION_OPEN)
            .putExtra(EXTRA_CONVERSATION, conversationId)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    companion object {
        private const val MESSAGES = "messages"
        private const val INCOMING = "incoming-call"
        private const val MISSED = "missed-calls"
        private const val MESSAGE_ID = 10
        private const val MISSED_ID = 11
        private const val INCOMING_ID = 12
        const val ACTION_OPEN = "xyz.t3500000.tether.OPEN"
        const val ACTION_RINGING = "xyz.t3500000.tether.RINGING"
        const val ACTION_ANSWER = "xyz.t3500000.tether.ANSWER"
        const val ACTION_SHOW_CALL = "xyz.t3500000.tether.SHOW_CALL"
        const val EXTRA_CONVERSATION = "conversation"
        const val EXTRA_CALL = "call"
        const val EXTRA_VIDEO = "video"
    }
}

/** Decline from the notification without opening Tether. */
class DeclineReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val conversation = intent.getStringExtra(Notifications.EXTRA_CONVERSATION) ?: return
        val call = intent.getStringExtra(Notifications.EXTRA_CALL) ?: return
        val tether = (context.applicationContext as TetherApp).tether
        val done = goAsync()
        CoroutineScope(Dispatchers.Main).launch {
            try {
                tether.calls.decline(conversation, call)
            } finally {
                done.finish()
            }
        }
    }
}
