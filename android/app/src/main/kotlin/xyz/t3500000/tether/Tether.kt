package xyz.t3500000.tether

import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.compose.ui.AndroidComposeUiFlags
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.consumeEach
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.tasks.await
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.core.Account
import xyz.t3500000.tether.core.ClientConfig
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.Draft
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.EventListener
import xyz.t3500000.tether.core.NotificationContent
import xyz.t3500000.tether.core.OngoingCall
import xyz.t3500000.tether.core.PendingLink
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.accountExists
import xyz.t3500000.tether.core.beginLink as beginLinking
import xyz.t3500000.tether.core.open as openAccount
import xyz.t3500000.tether.core.recover as recoverAccount
import xyz.t3500000.tether.core.register as registerAccount
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.ui.Today
import xyz.t3500000.tether.ui.keeping
import xyz.t3500000.tether.ui.pictureId

/** Older than this when it arrives, a message piled up while Tether was closed. */
private const val PILED_UP_MS = 60_000L

/** How long "Join" on a notification waits to hear whether the call still goes on. */
private const val ASK_FIRST_MS = 3_000L

/** So many people's pictures are read before anybody sees them. */
private const val MOST_FACES = 60

/** Bigger photos (in bytes) aren't fetched for a notification. */
private val PHOTO_LIMIT = 12_000_000uL

class TetherApp : Application() {
    lateinit var tether: Tether
        private set

    @OptIn(ExperimentalComposeUiApi::class)
    override fun onCreate() {
        super.onCreate()
        // With a keyboard in use, a screen reader would jump to where the keyboard is each time something scrolls.
        AndroidComposeUiFlags.isScrollAccessibilityFocusEventEnabled = false
        Looks.open(this)
        Today.open(this)
        tether = Tether(this)
    }
}

/** The signed-in account, if any, and everything that happens to it. */
class Tether(private val app: Application) {
    val serverUrl = "https://t.3500000.xyz"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val clientState = MutableStateFlow<TetherClient?>(null)
    private val startingState = MutableStateFlow(true)
    private val problemState = MutableStateFlow<String?>(null)
    private val eventFlow = MutableSharedFlow<Event>(extraBufferCapacity = 256)
    private val picks = mutableMapOf<String, Picks>()

    /**
     * Chats that became part of another with the same person, as both began one
     * at the same moment, and which that is.
     */
    val partOf = MutableStateFlow<Map<String, String>>(emptyMap())

    val client: StateFlow<TetherClient?> = clientState
    /** Still opening the account on this phone. */
    val starting: StateFlow<Boolean> = startingState
    /** The account on this phone couldn't be opened. */
    val problem: StateFlow<String?> = problemState
    /** This phone was removed from the account: what's on it is out of sight until it's erased. */
    val signedOut = MutableStateFlow(false)
    val events: SharedFlow<Event> = eventFlow
    val calls = Calls(app, this, scope)
    val updates = Updates(app, scope, this)
    val pictures = Pictures { clientState.value }
    val emojis = Emojis(scope) { clientState.value }
    // Straight from the core, not the cache: notifications aren't made on the main thread.
    val notifications = Notifications(
        app, scope,
        picture = { id ->
            runCatching {
                clientState.value?.picture(id)?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size) }
            }.getOrNull()
        },
        hue = { name ->
            // Somebody new may write before their chat has been read.
            if (!Hues.knows(name)) clientState.value?.let { runCatching { Hues.give(it, it.conversations()) } }
            Hues.of(name)
        },
        conversation = { id -> runCatching { clientState.value?.conversation(id) }.getOrNull() },
        photo = { announcement ->
            announcement.picture?.takeIf { it.size <= PHOTO_LIMIT }
                ?.let { clientState.value?.downloadAttachment(it) }
                ?.let(Photos::small)
        },
    )

    /** The conversation that's open, and not under a call. While Tether is in front it needs no notifications. */
    val visibleConversation = MutableStateFlow<String?>(null)

    /** You, */
    val me = MutableStateFlow<Account?>(null)

    /** and your chats, the one with something new first. Null until they've been read. */
    val chats = MutableStateFlow<List<Conversation>?>(null)

    /** Who's typing in them. */
    val typing = MutableStateFlow<Map<String, List<String>>>(emptyMap())
    private val somethingNew = Channel<Unit>(Channel.CONFLATED)

    /** Who's on the line over the chats, by their ids. */
    var mates = emptyList<String>()

    /** Whether the recovery key is on, as the server said last. Null if it hasn't been asked yet. */
    var recoveryOn: Boolean? = null

    /** Read them again, and give whoever is new, or has a new picture, their colour. */
    suspend fun readChats() {
        val client = clientState.value ?: return
        // First, and shown with them: what somebody has written takes the place of the word that they're typing.
        val types = withContext(Dispatchers.IO) { chats.value.orEmpty().associate { it.id to client.typing(it.id) } }
        val read = read(client) ?: return
        pictures.look(client, faces(read))
        // Not those of an account that was erased meanwhile.
        if (clientState.value !== client) return
        chats.value = read.keeping(chats.value.orEmpty()) { it.id }
        typing.value = types
    }

    /** Whose pictures the list shows, and the line over it. */
    private fun faces(chats: List<Conversation>) = chats.mapNotNull(::pictureId) + chats.flatMap { it.members }.take(MOST_FACES).map { it.userId }

    private suspend fun read(client: TetherClient): List<Conversation>? = withContext(Dispatchers.IO) {
        runCatching {
            client.conversations().also { chats ->
                runCatching { Hues.give(client, chats) }.onFailure { Log.w("Tether", "couldn't give out the colours", it) }
            }
        }.onFailure { Log.w("Tether", "couldn't read the chats", it) }.getOrNull()
    }

    /** What's written in each chat but not sent. */
    val drafts = MutableStateFlow<Map<String, Draft>>(emptyMap())
    private val draftWriter = Dispatchers.IO.limitedParallelism(1)

    /** Keep what's being written, for when the chat is opened again: also after Android has ended Tether. */
    fun keepDraft(chat: String, text: String, replyTo: String?) {
        val conversationId = partOf.value[chat] ?: chat
        val draft = Draft(conversationId, text, replyTo).takeIf { text.isNotBlank() || replyTo != null }
        if (drafts.value[conversationId] == draft) return
        drafts.value = if (draft == null) drafts.value - conversationId else drafts.value + (conversationId to draft)
        val client = clientState.value ?: return
        scope.launch(draftWriter) {
            runCatching { client.keepDraft(draft ?: Draft(conversationId, "", null)) }
                .onFailure { Log.w("Tether", "couldn't keep a draft", it) }
        }
    }

    /** The chat became part of that one: what's being written in it, and picked to send, goes along. */
    fun goOnIn(kept: String, chat: String) {
        partOf.value += chat to kept
        drafts.value[chat]?.let { drafts.value = drafts.value - chat + (kept to it.copy(conversationId = kept)) }
        picks.remove(chat)?.takeIf { it.any }?.let { picks[kept] = it }
    }

    /** Left a chat with something written: stop saying you're typing. */
    fun stopTyping(conversationId: String) {
        scope.launch { runCatching { clientState.value?.setTyping(conversationId, false) } }
    }

    /** A notification asked to open this conversation. */
    val openRequest = MutableStateFlow<String?>(null)

    /** Text or files another app shared, until a chat is chosen for them, */
    val shareRequest = MutableStateFlow<Shared?>(null)

    /** and then until that chat has taken them. */
    val sharing = MutableStateFlow<Pair<String, Shared>?>(null)

    data class Shared(val text: String, val files: List<Uri>, val chat: String? = null)

    /** The phone has some connection. */
    val online = MutableStateFlow(true)

    /** "Answer" was pressed on a ringing notification. */
    val answerRequest = MutableStateFlow<Answer?>(null)

    /** "Call Back" was, on a missed one: the conversation, and whether with video. */
    val callRequest = MutableStateFlow<Pair<String, Boolean>?>(null)

    /** "Join" was, on one that somebody started in this group. */
    val joinRequest = MutableStateFlow<String?>(null)

    data class Answer(val conversationId: String, val callId: String, val video: Boolean)

    val foreground: Boolean
        get() = ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    /** Open the account on this phone, if there is one: at the start, and again after it couldn't be. */
    fun open() {
        startingState.value = true
        problemState.value = null
        scope.launch {
            try {
                val config = withContext(Dispatchers.IO) { config() }
                if (accountExists(config)) signedIn(openAccount(config))
            } catch (error: Exception) {
                Log.w("Tether", "couldn't open the account", error)
                problemState.value = error.message ?: error.toString()
            }
            startingState.value = false
        }
    }

    init {
        open()
        app.getSystemService(ConnectivityManager::class.java).let { connectivity ->
            online.value = connectivity.activeNetwork != null
            connectivity.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) { online.value = true }
                override fun onLost(network: Network) { online.value = false }
            })
        }
        // Live while the app is open; push wakes it otherwise.
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) {
                clientState.value?.let { client ->
                    client.setInUse(true)
                    client.connect()
                    clearRead(client)
                    scope.launch {
                        runCatching { client.sync() }.onSuccess { notifications.caughtUp() }
                        clearRead(client)
                    }
                }
            }

            override fun onStop(owner: LifecycleOwner) {
                calls.left()
                sendLater()
                suggestChats()
                // A call needs to hear about key changes and hang-ups.
                if (calls.active.value == null) {
                    clientState.value?.setInUse(false)
                    clientState.value?.disconnect()
                }
            }
        })
        scope.launch { eventFlow.collect(calls::onEvent) }
        // Copies of files that were opened in other apps last time.
        scope.launch(Dispatchers.IO) { Files.clear(app); Picked.clear(app) }
        scope.launch {
            eventFlow.collect {
                when (it) {
                    is Event.PictureChanged -> pictures.changed(it.id)
                    is Event.EmojiChanged -> emojis.changed(it.id)
                    is Event.OwnEmojisChanged -> clientState.value?.let { client -> scope.launch { emojis.readOwn(client) } }
                    else -> Unit
                }
                somethingNew.trySend(Unit)
            }
        }
        // Once for all that came in meanwhile.
        scope.launch { somethingNew.consumeEach { readChats() } }
    }

    /** What's picked to send in a chat. */
    fun picks(conversationId: String): Picks = picks.getOrPut(conversationId) { Picks(app, scope) }

    /** Offer the chats at the top of the list where other apps share things, unless notifications may not name anyone. */
    private fun suggestChats() {
        val client = clientState.value ?: return
        scope.launch(Dispatchers.IO) {
            runCatching {
                val hidden = client.notificationSettings().content == NotificationContent.NOTHING
                notifications.suggest(if (hidden) emptyList() else client.conversations())
            }.onFailure { Log.w("Tether", "couldn't suggest chats", it) }
        }
    }

    /** Notifications for chats with nothing unread: read here or elsewhere. */
    private fun clearRead(client: TetherClient) {
        notifications.clearRead { id -> runCatching { client.conversation(id).unread == 0u }.getOrDefault(false) }
    }

    private fun notify(event: Event) {
        when (event) {
            is Event.Announced -> {
                val announcement = event.announcement
                if (showing(announcement.conversationId)) return
                // Opening Tether fetches what piled up; the list shows that already.
                if (foreground && System.currentTimeMillis() - announcement.at >= PILED_UP_MS) return
                notifications.announce(announcement, free = calls.active.value == null)
            }
            is Event.AnnouncementChanged -> notifications.change(event.announcement)
            is Event.AnnouncementGone -> notifications.withdraw(event.conversationId, event.id)
            is Event.ConversationsChanged -> clientState.value?.let {
                clearRead(it)
                // The server can have been wrong about that.
                if (signedOut.value) signedOut.value = it.signedOut()
            }
            is Event.SignedOut -> {
                signedOut.value = true
                calls.hangUp()
                notifications.forget()
            }
            else -> Unit
        }
    }

    /** Answered from its notification. Without a connection it waits like any other message. */
    suspend fun reply(conversationId: String, text: String) {
        val client = awaitClient() ?: return
        notifications.replied(conversationId, text)
        runCatching { client.sendReply(conversationId, text, null) }
            .onFailure { Log.w("Tether", "couldn't send a reply from a notification", it) }
        // It may be gone from memory before there's a connection.
        sendLater()
        read(conversationId)
    }

    /** Somebody has this chat in front of them. */
    private fun showing(conversationId: String) = foreground && visibleConversation.value == conversationId

    /** What's in this chat is read now, if it's really on the screen, and the others may hear that. */
    suspend fun seen(conversationId: String) {
        val client = clientState.value ?: return
        if (!showing(conversationId)) return
        withContext(Dispatchers.IO) { runCatching { client.markRead(conversationId) } }
        // The list counts anew.
        somethingNew.trySend(Unit)
        // Nothing waits for that: on a bad connection it takes a while.
        scope.launch { runCatching { client.sendReadReceipt(conversationId) } }
    }

    /** Read without opening it: from its notification. */
    suspend fun read(conversationId: String) {
        val client = awaitClient() ?: return
        withContext(Dispatchers.IO) { runCatching { client.markRead(conversationId) } }
        eventFlow.tryEmit(Event.ConversationsChanged)
        clearRead(client)
        runCatching { client.sendReadReceipt(conversationId) }
        sendLater()
    }

    /** Not open (any more), with something still to send: Android has it sent, now or once there's a connection. */
    private fun sendLater() {
        val client = clientState.value ?: return
        if (foreground) return
        scope.launch(Dispatchers.IO) {
            if (runCatching { client.anythingToSend() }.getOrDefault(false)) CatchUp.schedule(app)
        }
    }

    /** Fetch and send everything that's waiting. Whether that's all done. */
    suspend fun finish(): Boolean {
        val client = awaitClient() ?: return true
        val fetched = wake()
        return try {
            client.finishSending() && fetched
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            Log.w("Tether", "couldn't send everything yet", error)
            false
        }
    }

    /** The call to join in this group. Tether may have slept, and it be over: that's found out first, unless it takes long. */
    suspend fun callIn(conversationId: String): OngoingCall? {
        val client = awaitClient() ?: return null
        val asked = scope.launch { runCatching { client.sync() } }
        withTimeoutOrNull(ASK_FIRST_MS) { asked.join() }
        return runCatching { client.conversation(conversationId).ongoingCall }.getOrNull()
    }

    /** Several things to do one after another: all of them, also when the screen that asked is left meanwhile. */
    fun <T> finishing(work: suspend () -> T): Deferred<T> = scope.async { work() }

    /** The account, once it's open (or null if there is none). */
    suspend fun awaitClient(): TetherClient? {
        startingState.first { !it }
        return clientState.value
    }

    /** A push arrived: fetch what's waiting. Whether that worked. */
    suspend fun wake(): Boolean {
        val client = awaitClient() ?: return true
        return runCatching { client.sync() }
            .onSuccess { notifications.caughtUp() }
            .onFailure {
                if (it is CancellationException) throw it
                Log.w("Tether", "couldn't sync after a push", it)
            }
            .isSuccess
    }

    /** Fetch people's new names and pictures, in the background. A live connection sees to them by itself. */
    suspend fun fetchLooks() {
        val client = awaitClient() ?: return
        runCatching { client.fetchLooks() }.onFailure {
            if (it is CancellationException) throw it
            Log.i("Tether", "couldn't fetch names and pictures", it)
        }
    }

    /** Tell the server where to push, if this build has Firebase. */
    fun registerPush(token: String? = null) {
        val client = clientState.value ?: return
        if (FirebaseApp.getApps(app).isEmpty()) return
        scope.launch {
            try {
                val current = token ?: FirebaseMessaging.getInstance().token.await()
                // Another server may not have this app's keys, and then needs to know whose they are.
                client.registerPush("fcm", current, null, FirebaseApp.getInstance().options.projectId)
                Log.i("Tether", "registered for push")
            } catch (error: Exception) {
                Log.w("Tether", "couldn't register for push", error)
            }
        }
    }

    /** A call ended: drop the live connection too if Tether is in the background. */
    fun callFinished() {
        if (!foreground) {
            clientState.value?.setInUse(false)
            clientState.value?.disconnect()
        }
    }

    /** An account that's here already stays on the server it's on. */
    private fun config(server: String = serverUrl): ClientConfig {
        val account = File(app.filesDir, "account")
        // Copied here from another phone, where the key stayed.
        if (account.exists() && !DbKey.exists(app)) account.deleteRecursively()
        return ClientConfig(server, account.path, DbKey.get(app))
    }

    private val deviceName: String
        get() = listOf(Build.MANUFACTURER.replaceFirstChar { it.uppercase() }, Build.MODEL)
            .distinct()
            .joinToString(" ")

    /** Some servers want an invite code for it. */
    suspend fun signUp(server: String, username: String, inviteCode: String?) {
        val config = withContext(Dispatchers.IO) { config(server) }
        signedIn(registerAccount(config, username.trim(), deviceName, "android", inviteCode))
    }

    suspend fun startLinking(server: String): PendingLink {
        val config = withContext(Dispatchers.IO) { config(server) }
        return beginLinking(config, deviceName, "android")
    }

    suspend fun finishLinking(pending: PendingLink) = signedIn(pending.wait())

    /** Restore an account with its recovery key; its other devices are signed out. */
    suspend fun restore(server: String, username: String, recoveryKey: String) {
        val config = withContext(Dispatchers.IO) { config(server) }
        signedIn(recoverAccount(config, username.trim(), recoveryKey, deviceName, "android"))
    }

    /** Another username for you. */
    suspend fun rename(username: String) {
        val client = clientState.value ?: return
        client.changeUsername(username)
        me.value = client.account()
        // It has a colour of its own.
        readChats()
    }

    /** Delete the account, everywhere, and everything of it on this phone. */
    suspend fun deleteAccount(username: String) {
        clientState.value?.deleteAccount(username)
        erase()
    }

    /** Take this phone out of the account, and erase it. */
    suspend fun signOut() {
        clientState.value?.signOut()
        erase()
    }

    /** Everything of the account on this phone goes. */
    suspend fun erase() {
        calls.hangUp()
        clientState.value?.disconnect()
        clientState.value = null
        signedOut.value = false
        chats.value = null
        typing.value = emptyMap()
        mates = emptyList()
        recoveryOn = null
        me.value = null
        Hues.forget()
        emojis.forget()
        drafts.value = emptyMap()
        partOf.value = emptyMap()
        picks.values.forEach(Picks::clear)
        picks.clear()
        notifications.forget()
        withContext(Dispatchers.IO) {
            File(app.filesDir, "account").deleteRecursively()
            DbKey.delete(app)
            Files.clear(app)
            Picked.clear(app)
        }
        problemState.value = null
    }

    private suspend fun signedIn(client: TetherClient) {
        drafts.value = withContext(Dispatchers.IO) { runCatching { client.drafts() }.getOrDefault(emptyList()) }
            .associateBy { it.conversationId }
        client.listen(object : EventListener {
            override fun onEvent(event: Event) {
                notify(event)
                eventFlow.tryEmit(event)
            }
        })
        signedOut.value = client.signedOut()
        me.value = client.account()
        // So the list is there at once, not a moment after its page.
        val read = read(client)
        pictures.look(client, faces(read.orEmpty()) + client.account().userId)
        emojis.readOwn(client)
        chats.value = read
        clientState.value = client
        if (foreground) {
            client.setInUse(true)
            client.connect()
        }
        registerPush()
    }
}
