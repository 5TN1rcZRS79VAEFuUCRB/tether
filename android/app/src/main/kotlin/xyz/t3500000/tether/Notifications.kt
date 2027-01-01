package xyz.t3500000.tether

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import androidx.compose.ui.graphics.toArgb
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import androidx.core.content.FileProvider
import androidx.core.content.LocusIdCompat
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.core.Announcement
import xyz.t3500000.tether.core.AnnouncementKind
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.look.Hue

/**
 * What Tether shows outside the app. Everything here is decrypted on the
 * phone; the push that woke it carried nothing but "check your inbox".
 *
 * What's worth a notification and what it says is up to the core. This keeps
 * one per chat with its last few messages, and changes them in the
 * background, in order and a few at a time: Android drops what an app sends
 * it faster than that.
 */
class Notifications(
    private val context: Context,
    private val scope: CoroutineScope,
    picture: (String) -> Bitmap?,
    /** Whose colour is which, by name. */
    private val hue: (String) -> Hue,
    private val conversation: (String) -> Conversation?,
    /** A photo of a message, ready to show. */
    private val photo: suspend (Announcement) -> ByteArray?,
) {
    private val manager = NotificationManagerCompat.from(context)
    private val faces = Faces(context, picture, hue)
    private val work = Channel<() -> Unit>(Channel.UNLIMITED)

    /** The chats' notifications, by conversation. Only touched by the work. */
    private val chats = LinkedHashMap<String, Chat>()
    private val photos: MutableSet<Job> = ConcurrentHashMap.newKeySet()
    private var alertedAt = 0L
    /** When a chat was last answered from its notification. */
    private val answered = HashMap<String, Long>()
    /** The groups with a call to join that says so, and what the core calls that. Only touched by the work, too. */
    private val started = HashMap<String, String>()

    private class Chat(
        val key: String,
        val title: String,
        val group: Boolean,
        val canReply: Boolean,
        val lines: MutableList<Line> = mutableListOf(),
    ) {
        /** Not shown as it is now. */
        var changed = false
        /** Something in it hasn't made a sound yet. */
        var news = false
        var postedAt = 0L
    }

    private class Line(
        val id: String,
        val conversation: String,
        val text: String,
        val at: Long,
        /** Null: you. */
        val sender: Person?,
        val photo: Uri? = null,
    ) {
        fun with(photo: Uri) = Line(id, conversation, text, at, sender, photo)
    }

    init {
        val system = context.getSystemService(NotificationManager::class.java)
        system.createNotificationChannels(
            listOf(
                NotificationChannel(MESSAGES, "Messages", NotificationManager.IMPORTANCE_HIGH),
                NotificationChannel(REQUESTS, "Message requests", NotificationManager.IMPORTANCE_DEFAULT).apply {
                    description = "Someone new wants to message you"
                },
                NotificationChannel(REACTIONS, "Reactions", NotificationManager.IMPORTANCE_DEFAULT).apply {
                    description = "Someone reacts to a message of yours"
                },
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
        scope.launch(Dispatchers.Default) {
            recover()
            while (true) {
                run(work.receive())
                // Several messages often come at once: show them together.
                val until = SystemClock.elapsedRealtime() + 1_000
                while (SystemClock.elapsedRealtime() < until) run(withTimeoutOrNull(TOGETHER_MS) { work.receive() } ?: break)
                run(::show)
            }
        }
    }

    private fun run(step: () -> Unit) {
        runCatching(step).onFailure { Log.w("Tether", "a notification went wrong", it) }
    }

    private fun later(step: () -> Unit) {
        work.trySend(step)
    }

    /** Everything asked for so far is showing, photos too. */
    suspend fun settled() {
        // What the core just said is on its way here.
        delay(300)
        while (photos.isNotEmpty()) photos.toList().forEach { it.join() }
        val shown = CompletableDeferred<Unit>()
        later { shown.complete(Unit) }
        shown.await()
        // And this one ends the batch.
        delay(TOGETHER_MS + 200)
    }

    private fun allowed() = manager.areNotificationsEnabled()

    // Messages.

    /** [free]: not in a call, so that another can be joined. */
    fun announce(announcement: Announcement, free: Boolean) {
        when (val kind = announcement.kind) {
            is AnnouncementKind.MissedCall -> missedCall(
                announcement.conversationId,
                announcement.title.takeIf { announcement.senderUserId.isNotEmpty() },
                announcement.text,
                video = kind.video,
                free = free,
                at = announcement.at,
            )
            is AnnouncementKind.CallStarted -> if (announcement.senderUserId.isEmpty()) message(announcement) else started(announcement, free)
            AnnouncementKind.Reaction -> if (announcement.senderUserId.isEmpty()) message(announcement) else reaction(announcement)
            AnnouncementKind.Message, AnnouncementKind.Request -> message(announcement)
            AnnouncementKind.NotSent -> notSent(announcement)
        }
    }

    private fun message(announcement: Announcement) {
        later {
            manager.cancel(BEHIND_ID)
            val hidden = announcement.senderUserId.isEmpty()
            val key = if (hidden) HIDDEN else announcement.conversationId
            // Swiped away since: start over.
            chats[key]?.let { if (!isUp(it)) chats.remove(key) }
            val before = chats.remove(key)?.lines.orEmpty().filter { it.id != announcement.id }
            val lines = (before + line(announcement)).takeLast(LINES).toMutableList()
            val canReply = announcement.canReply && !hidden
            chats[key] = Chat(key, announcement.title, announcement.group, canReply, lines).apply { changed = true; news = true }
        }
        if (announcement.picture == null) return
        val job = scope.launch(Dispatchers.IO) {
            val uri = runCatching { photo(announcement)?.let { keep(announcement.id, it) } }
                .onFailure { Log.w("Tether", "couldn't get a photo for a notification", it) }
                .getOrNull() ?: return@launch
            replace(announcement.conversationId, announcement.id) { it.with(uri) }
        }
        photos += job
        job.invokeOnCompletion { photos -= job }
    }

    /** It was edited: say what it says now, without a sound. */
    fun change(announcement: Announcement) = replace(announcement.conversationId, announcement.id) { before ->
        val now = line(announcement)
        if (before.photo != null) now.with(before.photo) else now
    }

    private fun replace(conversationId: String, id: String, new: (Line) -> Line) = later {
        val chat = chats[conversationId]?.takeIf(::isUp) ?: return@later
        val at = chat.lines.indexOfFirst { it.id == id }
        if (at < 0) return@later
        chat.lines[at] = new(chat.lines[at])
        chat.changed = true
    }

    /** It was deleted or taken back, or it's a call that's over. */
    fun withdraw(conversationId: String, id: String) = later {
        manager.cancel(reactionTag(conversationId, id), REACTION_ID)
        if (started[conversationId] == id) clearStarted(conversationId)
        remove { it.conversation == conversationId && it.id == id }
    }

    /**
     * Answered from the notification. Android holds on to one that was,
     * whatever the app says, until it's posted once more: so it shows the
     * answer for a moment before it goes.
     */
    fun replied(conversationId: String, text: String) = later {
        answered[conversationId] = SystemClock.elapsedRealtime()
        manager.activeNotifications.firstOrNull { it.id == MISSED_ID && it.tag == conversationId }?.let {
            post(conversationId, MISSED_ID, it.notification)
        }
        val chat = chats[conversationId] ?: return@later
        chat.lines += Line("", conversationId, text, System.currentTimeMillis(), null)
        chat.changed = true
        show()
    }

    /** They're in a call there now. */
    fun clearCalls(conversationId: String) = later {
        cancel(conversationId, MISSED_ID)
        clearStarted(conversationId)
    }

    private fun clearStarted(conversationId: String) {
        started -= conversationId
        manager.cancel(conversationId, STARTED_ID)
    }

    /** The chat was opened. */
    fun clearMessages(conversationId: String) = later {
        remove { it.conversation == conversationId }
        cancel(conversationId, MISSED_ID)
        clearStarted(conversationId)
        manager.activeNotifications
            .filter { it.id == REACTION_ID && it.tag.orEmpty().startsWith(reactionTag(conversationId, "")) }
            .forEach { manager.cancel(it.tag, REACTION_ID) }
    }

    /** Read on another device: its notifications here are old news. */
    fun clearRead(isRead: (String) -> Boolean) = later {
        val read = chats.values.flatMap { it.lines }.map { it.conversation }.distinct().filter(isRead)
        if (read.isNotEmpty()) remove { it.conversation in read }
        started.keys.filter(isRead).forEach(::clearStarted)
    }

    /** One was swiped away. */
    fun dismissed() = later { summarize() }

    /** Whether some are up that nobody has looked at yet. */
    fun any() = manager.activeNotifications.any { it.id in MESSAGE_ID..STARTED_ID }

    /** After this, none show what the settings say to hide. */
    fun forget() = later {
        remove { true }
        started.keys.toList().forEach(::clearStarted)
        ShortcutManagerCompat.removeAllDynamicShortcuts(context)
    }

    /** Remove lines, and the notifications left without any. */
    private fun remove(which: (Line) -> Boolean) {
        for (chat in chats.values.toList()) {
            val gone = chat.lines.filter(which)
            if (gone.isEmpty()) continue
            gone.forEach { file(it.id).delete() }
            chat.lines -= gone.toSet()
            chat.changed = true
            // Only your answer is left.
            if (chat.lines.all { it.sender == null && chat.key != HIDDEN }) {
                chats.remove(chat.key)
                cancel(chat.key, MESSAGE_ID)
            }
        }
        summarize()
    }

    /** Take away a chat's notification, once Android lets go of it. */
    private fun cancel(conversationId: String, id: Int) {
        val wait = (answered[conversationId] ?: return manager.cancel(conversationId, id)) + ANSWERED_MS - SystemClock.elapsedRealtime()
        if (wait <= 0) return manager.cancel(conversationId, id)
        scope.launch {
            delay(wait)
            later {
                // Unless something new came meanwhile.
                if (id != MESSAGE_ID || conversationId !in chats) manager.cancel(conversationId, id)
                summarize()
            }
        }
    }

    private fun line(announcement: Announcement): Line {
        val sender = Person.Builder()
            .setName(announcement.senderUsername)
            .setKey(announcement.senderUserId.ifEmpty { null })
            .setIcon(IconCompat.createWithBitmap(faces.of(announcement.senderUserId, announcement.senderUsername)))
            .build()
        return Line(announcement.id, announcement.conversationId, announcement.text, announcement.at, sender)
    }

    /** Whether it still shows. One that was just posted may not say so yet. */
    private fun isUp(chat: Chat) = chat.changed && chat.postedAt == 0L ||
        SystemClock.elapsedRealtime() - chat.postedAt < 2_000 ||
        manager.activeNotifications.any { it.id == MESSAGE_ID && it.tag == chat.key }

    /** Put up what changed. */
    private fun show() {
        chats.values.filterNot(::isUp).forEach { chats.remove(it.key) }
        // One sound for all of it, and not again right after.
        for (chat in chats.values.filter { it.changed }) {
            val now = SystemClock.elapsedRealtime()
            val alert = chat.news && now - alertedAt > QUIET_MS
            if (alert) alertedAt = now
            chat.changed = false
            chat.news = false
            if (!allowed()) continue
            chat.postedAt = now
            post(chat.key, MESSAGE_ID, if (chat.key == HIDDEN) hidden(chat, alert) else shown(chat, alert))
        }
        summarize()
    }

    private fun shown(chat: Chat, alert: Boolean): Notification {
        val conversation = conversation(chat.key)
        val sender = chat.lines.lastOrNull { it.sender != null }?.sender
        val face = { round: Boolean ->
            if (conversation != null) faces.of(conversation, round) else faces.of(sender?.key.orEmpty(), chat.title, round)
        }
        val style = NotificationCompat.MessagingStyle(ME).setGroupConversation(chat.group)
        if (chat.group) style.conversationTitle = chat.title
        for (line in chat.lines) {
            // A photo takes the place of its text, unless that says more:
            // under it then, or Android has no room left for the words.
            if (line.photo != null) style.addMessage(message(line, line.photo))
            if (line.photo == null || line.text != PHOTO) style.addMessage(message(line, null))
        }
        val last = chat.lines.last()
        val request = !chat.canReply
        val notification = builder(if (request) REQUESTS else MESSAGES, alert)
            .setStyle(style)
            .setLargeIcon(face(true))
            .setColor(hue(chat.title).line.toArgb())
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setContentIntent(open(chat.key))
            .setWhen(last.at)
            .setNumber(maxOf(conversation?.unread?.toInt() ?: 0, chat.lines.count { it.sender != null }))
            .setGroup(GROUP)
        // A request has to be accepted first.
        if (!request) notification.addAction(replyAction(chat.key, "Reply")).addAction(readAction(chat.key))
        // Among Android's conversations, where each can have its own sound.
        val shortcut = shortcut(chat.key, chat.title, sender.takeIf { !chat.group }, face(false), chat.canReply)
        if (runCatching { ShortcutManagerCompat.pushDynamicShortcut(context, shortcut) }.getOrDefault(false)) {
            notification.setShortcutId(chat.key).setLocusId(LocusIdCompat(chat.key))
        }
        return notification.build()
    }

    private fun message(line: Line, photo: Uri?) =
        NotificationCompat.MessagingStyle.Message(if (photo == null) line.text else PHOTO, line.at, line.sender).apply {
            if (photo != null) setData("image/jpeg", photo)
            extras.putString(EXTRA_ID, line.id)
            extras.putString(EXTRA_TEXT, line.text)
        }

    /** All of them in one, as the settings say not to tell who wrote. */
    private fun hidden(chat: Chat, alert: Boolean): Notification {
        val lines = chat.lines
        return builder(MESSAGES, alert)
            .setContentTitle(chat.title)
            .setContentText(if (lines.size == 1) lines[0].text else "${lines.size} new messages")
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setContentIntent(open(null))
            .setWhen(lines.last().at)
            .setNumber(lines.size)
            .setGroup(GROUP)
            .addExtras(Bundle().apply {
                putStringArray(EXTRA_ID, lines.map { it.id }.toTypedArray())
                putStringArray(EXTRA_CONVERSATION, lines.map { it.conversation }.toTypedArray())
            })
            .build()
    }

    private fun builder(channel: String, alert: Boolean) = NotificationCompat.Builder(context, channel)
        .setSmallIcon(R.drawable.ic_notification)
        .setColor(COLOR)
        .setAutoCancel(true)
        .setShowWhen(true)
        .setSilent(!alert)
        .setDeleteIntent(
            PendingIntent.getBroadcast(
                context, 5, Intent(context, MessageReceiver::class.java).setAction(ACTION_DISMISSED), PendingIntent.FLAG_IMMUTABLE,
            ),
        )

    private fun shortcut(id: String, title: String, person: Person?, face: Bitmap, canWrite: Boolean, rank: Int = 0) =
        ShortcutInfoCompat.Builder(context, id)
            .setShortLabel(title.ifBlank { "Chat" })
            .setLongLived(true)
            .setLocusId(LocusIdCompat(id))
            .setIcon(IconCompat.createWithAdaptiveBitmap(face))
            .setIntent(openIntent(id))
            .setRank(rank)
            .apply {
                if (person != null) setPerson(person)
                if (canWrite) setCategories(setOf(SHARE_TARGET))
            }
            .build()

    /**
     * The first chats of the list, for Android to offer where other apps
     * share something, and when the app's icon is held down.
     */
    fun suggest(conversations: List<Conversation>) = later {
        val chats = conversations.filter { it.state == ConversationState.ACTIVE }.take(SUGGESTED).mapIndexed { rank, chat ->
            val other = chat.members.singleOrNull().takeIf { chat.kind == ConversationKind.DM }
            val person = other?.let { Person.Builder().setName(it.username).setKey(it.userId).build() }
            shortcut(chat.id, chat.title, person, faces.of(chat, round = false), true, rank)
        }
        runCatching { ShortcutManagerCompat.setDynamicShortcuts(context, chats) }
            .onFailure { Log.w("Tether", "couldn't suggest chats", it) }
    }

    /** One line in the status bar however many chats there are, and one to unfold in the list. */
    private fun summarize() {
        val shown = chats.values.count(::isUp)
        val summarized = manager.activeNotifications.any { it.id == SUMMARY_ID }
        if (shown == 0) return manager.cancel(SUMMARY_ID)
        // Once it's there it stays until the last chat is gone: Android takes
        // the chats that are left down with it.
        if (shown == 1 && !summarized) return
        val summary = NotificationCompat.Builder(context, MESSAGES)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(COLOR)
            .setContentTitle("Tether")
            .setContentText(if (shown == 1) "New messages" else "New messages in $shown chats")
            .setContentIntent(open(null))
            .setGroup(GROUP)
            .setGroupSummary(true)
            // The messages make the sound.
            .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
            .setOnlyAlertOnce(true)
            .setAutoCancel(true)
            .build()
        post(null, SUMMARY_ID, summary)
    }

    @android.annotation.SuppressLint("MissingPermission")
    private fun post(tag: String?, id: Int, notification: Notification) {
        if (allowed()) manager.notify(tag, id, notification)
    }

    /** What was showing when Android ended Tether: new messages go under those. */
    private fun recover() {
        manager.activeNotifications.filter { it.id == STARTED_ID }.forEach {
            started[it.tag.orEmpty()] = it.notification.extras.getString(EXTRA_ID).orEmpty()
        }
        for (up in manager.activeNotifications.filter { it.id == MESSAGE_ID && it.tag != null }) {
            val notification = up.notification
            val at = notification.`when`
            val chat = if (up.tag == HIDDEN) {
                val conversations = notification.extras.getStringArray(EXTRA_CONVERSATION).orEmpty()
                val lines = notification.extras.getStringArray(EXTRA_ID).orEmpty().zip(conversations) { id, conversation ->
                    Line(id, conversation, "New message", at, null)
                }
                Chat(HIDDEN, "Tether", group = false, canReply = false, lines.toMutableList())
            } else {
                val style = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(notification) ?: continue
                val lines = LinkedHashMap<String, Line>()
                style.messages.forEachIndexed { index, message ->
                    val id = message.extras.getString(EXTRA_ID).orEmpty()
                    val key = id.ifEmpty { "$index" }
                    val text = message.extras.getString(EXTRA_TEXT) ?: message.text?.toString().orEmpty()
                    // A photo with words is two of them.
                    val photo = message.dataUri ?: lines[key]?.photo
                    lines[key] = Line(id, up.tag!!, text, message.timestamp, message.person, photo)
                }
                val title = style.conversationTitle ?: lines.values.firstNotNullOfOrNull { it.sender?.name } ?: continue
                val canReply = NotificationCompat.getActionCount(notification) > 0
                Chat(up.tag!!, title.toString(), style.isGroupConversation, canReply, lines.values.toMutableList())
            }
            if (chat.lines.isNotEmpty()) chats[chat.key] = chat
        }
        // Photos of ones that are gone.
        val kept = chats.values.flatMap { it.lines }.map { file(it.id).name }.toSet()
        folder.listFiles()?.filter { it.name !in kept }?.forEach(File::delete)
    }

    // Their photos, only while they show.

    private val folder get() = File(context.cacheDir, "notifications")

    private fun file(id: String) = File(folder, "${id.filter(Char::isLetterOrDigit)}.jpg")

    private fun keep(id: String, photo: ByteArray): Uri {
        val file = file(id)
        file.parentFile?.mkdirs()
        file.writeBytes(photo)
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.camera", file)
        // Newer Androids do this themselves.
        context.grantUriPermission("com.android.systemui", uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return uri
    }

    // Reactions.

    private fun reactionTag(conversationId: String, id: String) = "$conversationId/$id"

    private fun reaction(announcement: Announcement) = later {
        val name = announcement.senderUsername
        val notification = builder(REACTIONS, alert = true)
            .setContentTitle(if (announcement.group) "$name in ${announcement.title}" else name)
            .setContentText(announcement.text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(announcement.text))
            .setLargeIcon(faces.of(announcement.senderUserId, name))
            .setColor(hue(name).line.toArgb())
            .setCategory(NotificationCompat.CATEGORY_SOCIAL)
            .setContentIntent(open(announcement.conversationId))
            .setWhen(announcement.at)
            // Another emoji instead makes no second sound.
            .setOnlyAlertOnce(true)
            .build()
        post(reactionTag(announcement.conversationId, announcement.id), REACTION_ID, notification)
    }

    /** Something you wrote. It goes like a reaction: when the chat is opened, not when it's read elsewhere. */
    private fun notSent(announcement: Announcement) = later {
        val notification = builder(MESSAGES, alert = true)
            .setContentTitle(announcement.title)
            .setContentText(announcement.text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(announcement.text))
            .setCategory(NotificationCompat.CATEGORY_ERROR)
            .setContentIntent(open(announcement.conversationId))
            .setOnlyAlertOnce(true)
            .build()
        post(reactionTag(announcement.conversationId, announcement.id), REACTION_ID, notification)
    }

    // A push came, but not what it was about.

    fun behind() = later {
        val notification = builder(MESSAGES, alert = true)
            .setContentTitle("You may have new messages")
            .setContentText("Tether couldn't fetch them yet.")
            .setContentIntent(open(null))
            .setOnlyAlertOnce(true)
            .build()
        post(null, BEHIND_ID, notification)
    }

    fun caughtUp() = later { manager.cancel(BEHIND_ID) }

    // Calls.

    /** Whether a call can be shown here, and rung for. */
    val canRing get() = allowed() && manager.getNotificationChannelCompat(INCOMING)?.importance != NotificationManager.IMPORTANCE_NONE

    /** Ring with the screen off or Tether in the background, or only show the call if it's to be [quiet]. */
    fun incomingCall(ringing: Ringing, milliseconds: Long, quiet: Boolean) {
        val caller = caller(ringing.caller, faces.of(ringing.callerUserId, ringing.name))
        val ringScreen = PendingIntent.getActivity(
            context, 2,
            // With something in it, Android doesn't show how Tether looked last until it's there: that was a chat. (Over the lock screen it still does.)
            MainActivity.opened(context, ACTION_RINGING).putExtra(EXTRA_CALL, ringing.callId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val answer = PendingIntent.getActivity(
            context, 3,
            MainActivity.opened(context, ACTION_ANSWER)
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
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(hue(ringing.name).line.toArgb())
            .setContentTitle(ringing.caller)
            .setContentText(if (ringing.video) "Incoming video call" else "Incoming call")
            .setStyle(NotificationCompat.CallStyle.forIncomingCall(caller, decline, answer).setIsVideo(ringing.video))
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setFullScreenIntent(ringScreen, true)
            .setContentIntent(ringScreen)
            .setOngoing(true)
            .setTimeoutAfter(milliseconds)
            .setSilent(quiet)
            .build()
        notification.flags = notification.flags or Notification.FLAG_INSISTENT
        // One that rings goes on ringing when it's only changed.
        if (quiet) stopRinging()
        post(null, INCOMING_ID, notification)
    }

    fun stopRinging() = manager.cancel(INCOMING_ID)

    /** Somebody started one in a group, for whoever wants to join. It's there until that's over. */
    private fun started(announcement: Announcement, free: Boolean) = later {
        val group = announcement.conversationId
        val notification = builder(MESSAGES, alert = true)
            .setContentTitle(announcement.title)
            .setContentText(announcement.text)
            .setLargeIcon(faces.of(announcement.senderUserId, announcement.senderUsername))
            .setColor(hue(announcement.title).line.toArgb())
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            // Only its chat: nobody is heard by surprise.
            .setContentIntent(open(group))
            .setWhen(announcement.at)
            // As loud or quiet as Android was told that this chat should be.
            .setShortcutId(group)
            .addExtras(Bundle().apply { putString(EXTRA_ID, announcement.id) })
        if (free) notification.addAction(joinAction(group))
        started[group] = announcement.id
        alertedAt = SystemClock.elapsedRealtime()
        post(group, STARTED_ID, notification.build())
    }

    /** Who a call that's going on is with: that's what its notification shows. [id]: whose picture. */
    fun ongoing(notification: NotificationCompat.Builder, title: String, id: String?): Person {
        notification.setColor(hue(title).line.toArgb())
        return caller(title, faces.of(id.orEmpty(), title))
    }

    private fun caller(name: String, face: Bitmap) =
        Person.Builder().setName(name).setIcon(IconCompat.createWithBitmap(face)).setImportant(true).build()

    /** [who]: null when the settings say not to tell. */
    fun missedCall(
        conversationId: String,
        who: String?,
        text: String,
        video: Boolean,
        free: Boolean,
        at: Long = System.currentTimeMillis(),
    ) = later {
        val conversation = conversation(conversationId)
        val before = manager.activeNotifications.firstOrNull { it.id == MISSED_ID && it.tag == conversationId }?.notification
        val times = (before?.extras?.getInt(EXTRA_TIMES) ?: 0) + 1
        val group = conversation?.kind == xyz.t3500000.tether.core.ConversationKind.GROUP
        val notification = builder(MISSED, alert = true)
            .setContentTitle(who ?: "Tether")
            .setContentText(if (times == 1) text else "$times missed calls")
            .setCategory(NotificationCompat.CATEGORY_MISSED_CALL)
            .setContentIntent(open(conversationId))
            .setWhen(at)
            .setNumber(times)
            .addExtras(Bundle().apply { putInt(EXTRA_TIMES, times) })
        if (who != null && conversation != null) {
            notification.setLargeIcon(faces.of(conversation)).setColor(hue(conversation.title).line.toArgb())
            if (!group) {
                val call = MainActivity.opened(context, ACTION_CALL)
                    .putExtra(EXTRA_CONVERSATION, conversationId)
                    .putExtra(EXTRA_VIDEO, video)
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                notification.addAction(R.drawable.ic_notification, "Call Back", PendingIntent.getActivity(context, conversationId.hashCode(), call, flags))
                notification.addAction(replyAction(conversationId, "Message"))
            } else if (free && conversation.ongoingCall != null) {
                // It's still going on without them.
                notification.addAction(joinAction(conversationId))
            }
        }
        post(conversationId, MISSED_ID, notification.build())
    }

    // What can be done from them.

    private fun replyAction(conversationId: String, name: String): NotificationCompat.Action {
        val intent = PendingIntent.getBroadcast(
            context, conversationId.hashCode(),
            Intent(context, MessageReceiver::class.java).setAction(ACTION_REPLY).putExtra(EXTRA_CONVERSATION, conversationId),
            // Android puts the answer in it.
            PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0,
        )
        return NotificationCompat.Action.Builder(R.drawable.ic_notification, name, intent)
            .addRemoteInput(RemoteInput.Builder(EXTRA_TEXT).setLabel("Message").build())
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
            .setShowsUserInterface(false)
            .setAllowGeneratedReplies(true)
            // Not by whoever picked the phone up.
            .setAuthenticationRequired(true)
            .build()
    }

    private fun joinAction(conversationId: String): NotificationCompat.Action {
        val intent = PendingIntent.getActivity(
            context, conversationId.hashCode(),
            MainActivity.opened(context, ACTION_JOIN).putExtra(EXTRA_CONVERSATION, conversationId),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Action.Builder(R.drawable.ic_notification, "Join", intent)
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_CALL)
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
        return NotificationCompat.Action.Builder(R.drawable.ic_notification, "Mark as Read", intent)
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ)
            .setShowsUserInterface(false)
            .build()
    }

    /** Null: Tether itself. */
    private fun openIntent(conversationId: String?) = MainActivity.opened(context, ACTION_OPEN)
        .apply { if (conversationId != null) putExtra(EXTRA_CONVERSATION, conversationId) }

    private fun open(conversationId: String?) = PendingIntent.getActivity(
        context, conversationId.hashCode(), openIntent(conversationId),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    companion object {
        /** Messages a chat's notification shows. */
        private const val LINES = 8
        /** Messages this close together are shown in one go. */
        private const val TOGETHER_MS = 150L
        /** No second sound within this. */
        private const val QUIET_MS = 3_000L
        /** How long the answer shows. Android needs some of it to take the update in. */
        private const val ANSWERED_MS = 1_000L
        /** The icon's line: for what isn't about anybody. */
        const val COLOR = 0xFFD9824F.toInt()
        /** What the core says of one without a caption. */
        private const val PHOTO = "📷 Photo"
        /** Stands for the chat when the settings say to show none. */
        private const val HIDDEN = "hidden"
        private const val GROUP = "messages"
        /** As in shortcuts.xml. */
        private const val SHARE_TARGET = "xyz.t3500000.tether.CHAT"
        /** Android wants no more than it can show; that's at least this many. */
        private const val SUGGESTED = 4
        private val ME: Person = Person.Builder().setName("You").build()
        const val MESSAGES = "messages"
        private const val REQUESTS = "requests"
        private const val REACTIONS = "reactions"
        private const val INCOMING = "incoming-call"
        private const val MISSED = "missed-calls"
        private const val MESSAGE_ID = 10
        private const val MISSED_ID = 11
        private const val INCOMING_ID = 12
        private const val REACTION_ID = 13
        private const val SUMMARY_ID = 14
        private const val BEHIND_ID = 15
        private const val STARTED_ID = 16
        const val ACTION_OPEN = "xyz.t3500000.tether.OPEN"
        const val ACTION_CALL = "xyz.t3500000.tether.CALL"
        const val ACTION_JOIN = "xyz.t3500000.tether.JOIN"
        const val ACTION_RINGING = "xyz.t3500000.tether.RINGING"
        const val ACTION_ANSWER = "xyz.t3500000.tether.ANSWER"
        const val ACTION_SHOW_CALL = "xyz.t3500000.tether.SHOW_CALL"
        const val ACTION_REPLY = "xyz.t3500000.tether.REPLY"
        const val ACTION_READ = "xyz.t3500000.tether.READ"
        const val ACTION_DISMISSED = "xyz.t3500000.tether.DISMISSED"
        const val EXTRA_TEXT = "text"
        const val EXTRA_CONVERSATION = "conversation"
        const val EXTRA_CALL = "call"
        const val EXTRA_VIDEO = "video"
        private const val EXTRA_ID = "id"
        private const val EXTRA_TIMES = "times"
    }
}
