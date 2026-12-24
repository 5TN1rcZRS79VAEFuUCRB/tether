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
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import androidx.core.graphics.drawable.IconCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import xyz.t3500000.tether.core.ConversationState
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
        // The ones before it that are still up stay above it.
        val style = NotificationCompat.MessagingStyle(ME).setGroupConversation(kind == ConversationKind.GROUP)
        shownFor(message.conversationId)?.messages?.takeLast(KEPT)?.forEach(style::addMessage)
        style.addMessage(message.preview, message.sentAt, sender)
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
        // A request has to be accepted first.
        if (conversation.state == ConversationState.ACTIVE) {
            notification.addAction(replyAction(message.conversationId)).addAction(readAction(message.conversationId))
        }
        manager.notify(message.conversationId, MESSAGE_ID, notification.build())
    }

    private fun upFor(conversationId: String) =
        manager.activeNotifications.firstOrNull { it.id == MESSAGE_ID && it.tag == conversationId }?.notification

    private fun shownFor(conversationId: String) =
        upFor(conversationId)?.let(NotificationCompat.MessagingStyle::extractMessagingStyleFromNotification)

    private fun replyAction(conversationId: String): NotificationCompat.Action {
        val intent = PendingIntent.getBroadcast(
            context, conversationId.hashCode(),
            Intent(context, MessageReceiver::class.java).setAction(ACTION_REPLY).putExtra(EXTRA_CONVERSATION, conversationId),
            // Android puts the answer in it.
            PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0,
        )
        return NotificationCompat.Action.Builder(R.drawable.ic_launcher_foreground, "Reply", intent)
            .addRemoteInput(RemoteInput.Builder(EXTRA_TEXT).setLabel("Message").build())
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
            .setShowsUserInterface(false)
            .setAllowGeneratedReplies(true)
            // Not by whoever picked the phone up.
            .setAuthenticationRequired(true)
            .build()
    }

    private fun readAction(conversationId: String): NotificationCompat.Action {
        val intent = PendingIntent.getBroadcast(
            context, conversationId.hashCode(),
            Intent(context, MessageReceiver::class.java).setAction(ACTION_READ).putExtra(EXTRA_CONVERSATION, conversationId),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Action.Builder(R.drawable.ic_launcher_foreground, "Mark as Read", intent)
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ)
            .setShowsUserInterface(false)
            .build()
    }

    /** Answered from the notification: it shows the answer, which also tells Android it was taken. */
    @android.annotation.SuppressLint("MissingPermission")
    fun replied(conversationId: String, text: String) {
        val up = upFor(conversationId) ?: return
        val style = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(up) ?: return
        style.addMessage(text, System.currentTimeMillis(), null as Person?)
        manager.notify(conversationId, MESSAGE_ID, NotificationCompat.Builder(context, up).setStyle(style).setSilent(true).build())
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
        /** Earlier messages a chat's notification still shows. */
        private const val KEPT = 5
        private val ME: Person = Person.Builder().setName("You").build()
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
        const val ACTION_REPLY = "xyz.t3500000.tether.REPLY"
        const val ACTION_READ = "xyz.t3500000.tether.READ"
        const val EXTRA_TEXT = "text"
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

/** Reply and Mark as Read, from a message's notification without opening Tether. */
class MessageReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val conversation = intent.getStringExtra(Notifications.EXTRA_CONVERSATION) ?: return
        val tether = (context.applicationContext as TetherApp).tether
        val done = goAsync()
        CoroutineScope(Dispatchers.Main).launch {
            try {
                // Android allows about ten seconds. What isn't sent by then waits, and goes later.
                withTimeoutOrNull(9_000) {
                    when (intent.action) {
                        Notifications.ACTION_REPLY -> {
                            val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(Notifications.EXTRA_TEXT)?.trim()
                            if (!text.isNullOrEmpty()) tether.reply(conversation, text.toString())
                        }
                        Notifications.ACTION_READ -> {
                            tether.notifications.clearMessages(conversation)
                            tether.read(conversation)
                        }
                    }
                }
            } finally {
                done.finish()
            }
        }
    }
}
