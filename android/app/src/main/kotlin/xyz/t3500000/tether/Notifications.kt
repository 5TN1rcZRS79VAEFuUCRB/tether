package xyz.t3500000.tether

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.media.AudioAttributes
import android.media.RingtoneManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.graphics.drawable.IconCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.Message

/**
 * What Tether shows outside the app. Everything here is decrypted on the
 * phone; the push that woke it carried nothing but "check your inbox".
 */
class Notifications(private val context: Context, private val picture: (String) -> Bitmap?) {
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
    fun message(message: Message, conversation: Conversation, late: Boolean = false) {
        if (!allowed()) return
        val title = conversation.title
        val kind = conversation.kind
        val sender = Person.Builder()
            .setName(message.senderUsername)
            .setKey(message.senderUserId)
            .setIcon(IconCompat.createWithBitmap(avatar(message.senderUsername, picture(message.senderUserId))))
            .build()
        val me = Person.Builder().setName("You").build()
        val style = NotificationCompat.MessagingStyle(me)
            .setGroupConversation(kind == ConversationKind.GROUP)
            .addMessage(message.preview, message.sentAt, sender)
        if (kind == ConversationKind.GROUP) style.conversationTitle = title
        val notification = NotificationCompat.Builder(context, MESSAGES)
            .setSmallIcon(R.drawable.ic_launcher_foreground)
            .setStyle(style)
            .setLargeIcon(if (kind == ConversationKind.GROUP) groupAvatar(conversation) else avatar(message.senderUsername, picture(message.senderUserId)))
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setContentIntent(open(message.conversationId))
            .setAutoCancel(true)
            .setWhen(message.sentAt)
            .setSilent(late)
            .build()
        manager.notify(message.conversationId, MESSAGE_ID, notification)
    }

    /** Their picture, round, or a coloured circle with an initial, as in the app. */
    private fun avatar(name: String, picture: Bitmap?): Bitmap {
        val out = Bitmap.createBitmap(AVATAR, AVATAR, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        canvas.clipPath(Path().apply { addCircle(AVATAR / 2f, AVATAR / 2f, AVATAR / 2f, Path.Direction.CW) })
        drawFace(canvas, RectF(0f, 0f, AVATAR.toFloat(), AVATAR.toFloat()), name, picture)
        return out
    }

    /**
     * The group's own picture; without one, two of its members' side by
     * side (their pictures or initials), or the group's initial.
     */
    private fun groupAvatar(conversation: Conversation): Bitmap {
        picture(conversation.id)?.let { return avatar(conversation.title, it) }
        val shown = conversation.members.take(2)
        if (shown.size < 2) return avatar(conversation.title, null)
        val out = Bitmap.createBitmap(AVATAR, AVATAR, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        canvas.clipPath(Path().apply { addCircle(AVATAR / 2f, AVATAR / 2f, AVATAR / 2f, Path.Direction.CW) })
        val half = AVATAR / 2f
        shown.forEachIndexed { index, person ->
            canvas.save()
            canvas.clipRect(index * half, 0f, (index + 1) * half, AVATAR.toFloat())
            // Each face centred in its half.
            drawFace(canvas, RectF(index * half - half / 2, 0f, index * half + half * 1.5f, AVATAR.toFloat()), person.username, picture(person.userId))
            canvas.restore()
        }
        canvas.drawRect(half - 2f, 0f, half + 2f, AVATAR.toFloat(), Paint().apply { color = 0xFFFFFFFF.toInt() })
        return out
    }

    private fun drawFace(canvas: Canvas, area: RectF, name: String, picture: Bitmap?) {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        if (picture != null) {
            val side = minOf(picture.width, picture.height)
            val source = Rect((picture.width - side) / 2, (picture.height - side) / 2, (picture.width + side) / 2, (picture.height + side) / 2)
            canvas.drawBitmap(picture, source, area, paint)
            return
        }
        paint.color = PALETTE[Math.floorMod(name.hashCode(), PALETTE.size)].toInt()
        canvas.drawRect(area, paint)
        paint.color = 0xFFFFFFFF.toInt()
        paint.textSize = area.height() * 0.45f
        paint.typeface = Typeface.DEFAULT_BOLD
        paint.textAlign = Paint.Align.CENTER
        val letter = name.firstOrNull()?.uppercase() ?: "?"
        canvas.drawText(letter, area.centerX(), area.centerY() - (paint.descent() + paint.ascent()) / 2, paint)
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
        private const val AVATAR = 192
        /** The app's avatar colours (ui/Conversations.kt). */
        private val PALETTE = longArrayOf(0xFF2B6CB0, 0xFF9B2C2C, 0xFF2F855A, 0xFFB7791F, 0xFF6B46C1, 0xFFB83280, 0xFF2C7A7B)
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
