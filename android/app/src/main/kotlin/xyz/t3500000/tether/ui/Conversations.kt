package xyz.t3500000.tether.ui

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.add
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import java.io.ByteArrayOutputStream
import kotlin.math.abs
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.R
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.Updates
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.Hit
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Count
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.LocalPageNow
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Mate
import xyz.t3500000.tether.look.Nothing
import xyz.t3500000.tether.look.PeopleLine
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.RowButton
import xyz.t3500000.tether.look.SearchField
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.SheetHead
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.appendAbout
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.same
import xyz.t3500000.tether.look.whileOpen
import xyz.t3500000.tether.look.writtenInLine
import xyz.t3500000.tether.toast

@Composable
fun Conversations(
    tether: Tether,
    client: TetherClient,
    /** The chat beside the list, on a tablet. */
    selected: String? = null,
    /** Open a chat, at one of its messages if one was searched for. */
    onOpen: (String, String?) -> Unit,
    /** Close the one beside the list. */
    onClose: () -> Unit,
    /** Get into the call going on in a chat. */
    onJoin: (String, String) -> Unit,
    onNew: () -> Unit,
    onAccount: () -> Unit,
) {
    val page = LocalPageNow.current
    val chats by tether.chats.whileOpen()
    var typing by remember { mutableStateOf<Map<String, List<String>>>(emptyMap()) }
    val drafts by tether.drafts.whileOpen()
    val call by tether.calls.activeOrJustLeft.collectAsStateWithLifecycle(remember { tether.calls.active.value })
    var search by rememberSaveable { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    // What's found is there at once, with every letter, and so are all the chats afterwards. They only move when something happens in them.
    val looking = searching || search.isNotEmpty()
    var looked by remember { mutableStateOf(looking) }
    LaunchedEffect(looking) {
        if (!looking) delay(100)
        looked = looking
    }
    /** How high the place with your name is, at the bottom. The keyboard comes up over it. */
    var yours by remember { mutableIntStateOf(0) }
    val list = rememberLazyListState()
    /** The chat held down: what can be done with it. */
    var holding by remember { mutableStateOf<Conversation?>(null) }
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val context = LocalContext.current
    val update by tether.updates.state.collectAsStateWithLifecycle()
    // One that's found while you look at the list waits until you're back at
    // it: the banner would move the chats away from under your finger.
    var updateKnown by remember { mutableStateOf(update != null) }
    val here = page?.onTop != false
    LifecycleStartEffect(client, here) {
        if (here) {
            updateKnown = tether.updates.state.value != null
            tether.updates.check()
        }
        onStopOrDispose { }
    }
    LaunchedEffect(client) {
        // Not under another page, nor while one comes or goes.
        snapshotFlow { page?.rests != false }.collectLatest { rests ->
            if (!rests) return@collectLatest
            typing = withContext(Dispatchers.IO) { tether.chats.value.orEmpty().associate { it.id to client.typing(it.id) } }
            tether.events.collect { if (it is Event.Typing) typing = typing + (it.conversationId to client.typing(it.conversationId)) }
        }
    }
    var muting by remember { mutableStateOf<Conversation?>(null) }
    var deleting by remember { mutableStateOf<Conversation?>(null) }
    fun read(chat: Conversation) {
        scope.launch {
            withContext(Dispatchers.IO) { runCatching { client.markRead(chat.id) } }
            tether.notifications.clearMessages(chat.id)
            tether.readChats()
            runCatching { client.sendReadReceipt(chat.id) }
        }
    }
    fun unread(chat: Conversation) {
        // Open, it would be read again at once.
        if (chat.id == selected) onClose()
        scope.launch(Dispatchers.IO) { runCatching { client.markUnread(chat.id) } }
    }
    fun mute(chat: Conversation) {
        if (chat.muted) runCatching { client.setMuted(chat.id, false, null) } else muting = chat
    }
    var starting by remember { mutableStateOf(false) }
    /** Open the chat with only them, or start it. */
    fun talk(mate: Mate) {
        val chat = chats.orEmpty().firstOrNull { it.kind == ConversationKind.DM && it.members.firstOrNull()?.userId == mate.id }
        if (chat != null) return onOpen(chat.id, null)
        if (starting) return
        starting = true
        scope.launch {
            runCatching { client.startDm(mate.name) }.onSuccess { onOpen(it, null) }.onFailure { toast(context, it.message ?: "That didn't work.") }
            starting = false
        }
    }
    // Held sideways there's little room above each other.
    val low = LocalConfiguration.current.screenHeightDp < 480
    val safe = WindowInsets.safeDrawing
    Column(Modifier.fillMaxSize().background(Shade.side).windowInsetsPadding(safe.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))) {
        val field: @Composable (Modifier) -> Unit = { modifier ->
            SearchField(search, "Search or type a username", modifier.onFocusChanged { searching = it.isFocused }) { search = it }
        }
        val name: @Composable (Dp) -> Unit = { high ->
            Image(painterResource(R.drawable.drawn_name), "Tether", Modifier.height(high).semantics { heading() }, contentScale = ContentScale.FillHeight)
        }
        val newChat: @Composable () -> Unit = { SignButton("New Chat", Sign.SquarePen, across = 22.dp, tint = Shade.dim, onClick = onNew) }
        if (low) {
            Row(
                Modifier.fillMaxWidth().padding(start = 16.dp, end = 10.dp, top = 6.dp, bottom = 6.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) {
                name(28.dp)
                Box(Modifier.weight(1f)) { field(Modifier) }
                newChat()
            }
        } else {
            Row(
                Modifier.fillMaxWidth().padding(start = 16.dp, end = 10.dp).height(62.dp), Arrangement.SpaceBetween, Alignment.CenterVertically,
            ) {
                name(36.dp)
                newChat()
            }
            Box(Modifier.padding(start = 14.dp, end = 14.dp, bottom = 12.dp)) { field(Modifier) }
        }
        OfflineBar(tether)
        update?.takeIf { updateKnown }?.let { UpdateBanner(it, tether.updates) }
        NotificationsBanner()
        val all = chats
        val found = remember(all, search) { matching(all.orEmpty(), search) }
        Box(Modifier.fillMaxWidth().weight(1f)) {
            if (all == null) {
                // Read in a moment.
            } else if (all.isEmpty() && search.isEmpty()) {
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), Arrangement.Center) {
                    Nothing("No Chats Yet", Sign.MessagesSquare, "All you need is someone's username.") { MainButton("Start a Chat", onClick = onNew) }
                }
            } else {
                // Messages with those words, a moment after the chats by that name.
                var hits by remember { mutableStateOf<List<Hit>>(emptyList()) }
                /** What they were searched for. Until then nobody knows that there's nothing. */
                var sought by remember { mutableStateOf("") }
                LaunchedEffect(search, all) {
                    val words = search
                    // One letter is in nearly every message.
                    if (words.trim().length < 2) {
                        hits = emptyList()
                    } else {
                        delay(200)
                        hits = withContext(Dispatchers.IO) { runCatching { client.search(words, null, HITS) }.getOrDefault(emptyList()) }
                    }
                    sought = words
                }
                LazyColumn(
                    Modifier.fillMaxSize(),
                    state = list,
                    contentPadding = (if (searching) safe.only(WindowInsetsSides.Bottom).exclude(WindowInsets(bottom = yours)) else WindowInsets(0))
                        .add(WindowInsets(bottom = 10.dp)).asPaddingValues(),
                ) {
                    if (search.isEmpty()) item(key = "people") {
                        val mates = mates(tether, all, typing)
                        val waits = { page?.rests == false || list.isScrollInProgress }
                        if (mates.isNotEmpty()) PeopleLine(mates, Modifier.padding(bottom = 6.dp), there = looked, waits, ::talk)
                    }
                    items(found, key = { it.id }) { conversation ->
                        val picture = rememberPicture(tether, pictureId(conversation))
                        val left = conversation.state == ConversationState.LEFT
                        val unread = conversation.news > 0u || conversation.markedUnread
                        SwipedRow(
                            Hues.of(conversation.title),
                            // Accepting a request comes first.
                            right = when {
                                conversation.state != ConversationState.ACTIVE -> null
                                unread -> Swipe("Read", Sign.MessageSquareCheck) { read(conversation) }
                                else -> Swipe("Unread", Sign.MessageSquareDot) { unread(conversation) }
                            },
                            left = when {
                                left -> Swipe("Delete", Sign.Trash2) { deleting = conversation }
                                conversation.muted -> Swipe("Unmute", Sign.Bell) { mute(conversation) }
                                else -> Swipe("Mute", Sign.BellOff) { mute(conversation) }
                            },
                            if (looking || looked) Modifier.animateItem(null, null, null) else Modifier.animateItem(),
                        ) {
                            ConversationRow(
                                conversation, picture,
                                typing = typing[conversation.id].orEmpty(),
                                draft = drafts[conversation.id]?.text?.trim()
                                    ?.takeIf { it.isNotEmpty() && conversation.id != selected },
                                selected = conversation.id == selected,
                                joined = conversation.id == call?.conversationId,
                                onJoin = { onJoin(conversation.id, it) },
                                onHold = {
                                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                    holding = conversation
                                },
                            ) { onOpen(conversation.id, null) }
                        }
                    }
                    val username = searchedUsername(search)
                    if (username != null && all.none { it.kind == ConversationKind.DM && it.title == username }) {
                        item(key = "start") { StartWith(client, username) { search = ""; onOpen(it, null) } }
                    } else if (found.isEmpty() && hits.isEmpty() && sought == search) {
                        item(key = "nothing") { Nothing("No Results for “${search.trim()}”", Sign.Search, "Check the spelling or try something else.") }
                    }
                    if (hits.isNotEmpty()) {
                        item(key = "messages") {
                            Text(
                                "Messages",
                                Modifier.padding(start = 18.dp, end = 18.dp, top = 14.dp, bottom = 6.dp).semantics { heading() },
                                Shade.dim, style = look(13.0, FontWeight.SemiBold),
                            )
                        }
                        items(hits, key = { "message ${it.message.id}" }) { hit ->
                            val chat = all.firstOrNull { it.id == hit.message.conversationId } ?: return@items
                            HitRow(tether, hit, chat) { onOpen(chat.id, hit.message.id) }
                        }
                    }
                }
            }
        }
        Box(Modifier.onSizeChanged { yours = it.height }) { You(tether, low, onAccount) }
    }
    muting?.let { chat ->
        MuteFor({ muting = null }) { until -> runCatching { client.setMuted(chat.id, true, until) } }
    }
    holding?.let { held ->
        ChatSheet(
            held, rememberPicture(tether, pictureId(held)),
            onPin = { runCatching { client.setPinned(held.id, !held.pinned) } },
            onMute = { mute(held) },
            onRead = { read(held) },
            onUnread = { unread(held) },
            onDelete = { deleting = held },
            onDone = { holding = null },
        )
    }
    deleting?.let { chat -> DeleteChat(client, chat, { deleting = null }, {}) }
}

/** You, and the way to everything about you. */
@Composable
private fun You(tether: Tether, low: Boolean, onClick: () -> Unit) {
    val me = tether.me.collectAsStateWithLifecycle().value ?: return
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).clearAndSetSemantics { contentDescription = "Account" }
            .navigationBarsPadding().heightIn(min = if (low) 48.dp else 58.dp).padding(start = 18.dp, end = 20.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        Avatar(me.username, 34.dp, rememberPicture(tether, me.userId))
        Text(me.username, Modifier.weight(1f), style = look(14.5, FontWeight.SemiBold), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Icon(Sign.Settings2, null, tint = Shade.dim)
    }
}

/** How many are on the line over the chats, at most. */
private const val MATES = 40

/** Everybody in these chats who isn't blocked, in the order they had on the line before: nobody should jump to and fro. */
internal fun onTheLine(before: List<String>, chats: List<Conversation>): List<String> {
    val there = chats.filter { it.state == ConversationState.ACTIVE }.flatMap { it.members }
        .filter { !it.blocked }.mapTo(LinkedHashSet()) { it.userId }
    return before.filter(there::contains) + (there - before.toSet())
}

@Composable
private fun mates(tether: Tether, chats: List<Conversation>, typing: Map<String, List<String>>): List<Mate> {
    val order = remember(chats) { onTheLine(tether.mates, chats).also { tether.mates = it }.take(MATES) }
    val names = remember(chats) { chats.flatMap { it.members }.associate { it.userId to it.username } }
    val writing = chats.flatMapTo(HashSet()) { typing[it.id].orEmpty() }
    val version by tether.pictures.version.collectAsStateWithLifecycle()
    return same(
        order.mapNotNull { id ->
            val name = names[id] ?: return@mapNotNull null
            Mate(id, name, Hues.of(name), remember(id, version) { tether.pictures.get(id) }, name in writing)
        },
    )
}

/** What dragging a chat sideways does. */
private class Swipe(val name: String, val sign: Sign, val onDone: () -> Unit)

/**
 * A chat that can be dragged to either side: past a point, letting go does
 * what shows there. The menu, by holding it down, has all of it too.
 */
@Composable
private fun SwipedRow(hue: Hue, right: Swipe?, left: Swipe?, modifier: Modifier, content: @Composable () -> Unit) {
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val far = with(LocalDensity.current) { 84.dp.toPx() }
    val moved = remember { Animatable(0f) }
    var ready by remember { mutableStateOf(false) }
    val drag = rememberDraggableState { delta ->
        // Harder to pull the further it goes.
        val next = (moved.value + delta * (1f - abs(moved.value) / (far * 2f)))
            .coerceIn(if (left == null) 0f else -far * 1.4f, if (right == null) 0f else far * 1.4f)
        val now = abs(next) >= far
        if (now != ready) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
        ready = now
        scope.launch { moved.snapTo(next) }
    }
    Box(
        modifier.padding(horizontal = 8.dp).draggable(
            drag, Orientation.Horizontal,
            onDragStopped = {
                val done = if (!ready) null else if (moved.value > 0) right else left
                ready = false
                scope.launch { moved.animateTo(0f) }
                done?.onDone?.invoke()
            },
        ),
    ) {
        // Only while it's dragged, and which side it is.
        val side by remember { derivedStateOf { moved.value.compareTo(0f) } }
        val shown = if (side > 0) right else if (side < 0) left else null
        if (shown != null) {
            Box(
                Modifier.matchParentSize().background(if (ready) hue.high else Shade.up, rowShape),
                contentAlignment = if (side > 0) AbsoluteAlignment.CenterLeft else AbsoluteAlignment.CenterRight,
            ) {
                Column(Modifier.width(84.dp), Arrangement.spacedBy(3.dp), Alignment.CenterHorizontally) {
                    val colour = if (ready) Shade.ink else Shade.dim
                    Icon(shown.sign, null, tint = colour)
                    Text(shown.name, color = colour, style = look(12.5, FontWeight.Medium), maxLines = 1)
                }
            }
        }
        Box(Modifier.graphicsLayer { translationX = moved.value }.background(if (side == 0) Color.Transparent else Shade.side, rowShape)) { content() }
    }
}

private val rowShape = RoundedCornerShape(14.dp)

/** What can be done with a chat from the list, by holding it down. */
@Composable
private fun ChatSheet(
    conversation: Conversation,
    picture: ImageBitmap?,
    onPin: () -> Unit,
    onMute: () -> Unit,
    onRead: () -> Unit,
    onUnread: () -> Unit,
    onDelete: () -> Unit,
    onDone: () -> Unit,
) {
    val left = conversation.state == ConversationState.LEFT
    Sheet(onDone) { close ->
        SheetHead(conversation.title, picture)
        val note = when {
            // Nothing comes from a group you're out of.
            left -> null
            conversation.muted -> mutedNote(LocalContext.current, conversation)
            else -> "Muted chats don't notify you on this phone. Calls still ring."
        }
        Bunch(note = note) {
            // Accepting a request comes first.
            if (conversation.state == ConversationState.ACTIVE) {
                if (conversation.news > 0u || conversation.markedUnread) {
                    RowButton("Mark as Read", Sign.MessageSquareCheck) { close(onRead) }
                } else {
                    RowButton("Mark as Unread", Sign.MessageSquareDot) { close(onUnread) }
                }
            }
            if (conversation.pinned) RowButton("Unpin", Sign.PinOff) { close(onPin) }
            else RowButton("Pin to Top", Sign.Pin) { close(onPin) }
            when {
                left -> RowButton("Delete Chat", Sign.Trash2, colour = Shade.bad) { close(onDelete) }
                conversation.muted -> RowButton("Unmute", Sign.Bell) { close(onMute) }
                else -> RowButton("Mute…", Sign.BellOff) { close(onMute) }
            }
        }
    }
}

/** Android asks before an app may notify; without it, messages come in silence. */
@Composable
private fun NotificationsBanner() {
    if (Build.VERSION.SDK_INT < 33) return
    val context = LocalContext.current
    val settings = remember { context.getSharedPreferences("ui", Context.MODE_PRIVATE) }
    var wanted by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED &&
                !settings.getBoolean("no-notifications", false),
        )
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) {
            wanted = false
        } else {
            // Android stops asking after a while: its settings always work.
            runCatching {
                context.startActivity(
                    Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
                )
            }
        }
    }
    LifecycleResumeEffect(Unit) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) wanted = false
        onPauseOrDispose {}
    }
    AnimatedVisibility(wanted) {
        Banner {
            Text("Notifications Are Off", style = look(15.0, FontWeight.SemiBold))
            Text("You won't hear about new messages or calls.", color = Shade.dim, style = look(14.0))
            Row(Modifier.align(Alignment.End).padding(top = 9.dp), Arrangement.spacedBy(8.dp)) {
                QuietButton("Not Now", small = true) { settings.edit().putBoolean("no-notifications", true).apply(); wanted = false }
                MainButton("Turn On", small = true) { ask.launch(Manifest.permission.POST_NOTIFICATIONS) }
            }
        }
    }
}

/** The chats whose name, or someone in them, has what's searched for: the best matches first. */
internal fun matching(all: List<Conversation>, search: String): List<Conversation> {
    val wanted = tidy(search)
    if (wanted.isEmpty()) return all
    fun rank(conversation: Conversation) = when {
        conversation.title.lowercase().startsWith(wanted) -> 0
        conversation.title.lowercase().contains(wanted) -> 1
        conversation.members.any { it.username.contains(wanted) } -> 2
        else -> 3
    }
    return all.filter { rank(it) < 3 }.sortedBy(::rank)
}

/** What was typed to find someone, as usernames are written. */
internal fun tidy(typed: String): String = typed.trim().removePrefix("@").lowercase()

/** What's searched for, if it could be someone's username. */
internal fun searchedUsername(search: String): String? = tidy(search).takeIf { Regex("[a-z][a-z0-9_.]{2,31}").matches(it) }

/** Nobody you've talked to by that name: offer to. */
@Composable
private fun StartWith(client: TetherClient, username: String, onStarted: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    var busy by remember(username) { mutableStateOf(false) }
    var error by remember(username) { mutableStateOf<String?>(null) }
    Row(
        Modifier.padding(horizontal = 8.dp).fillMaxWidth().clip(rowShape).clickable(enabled = !busy) {
            busy = true
            error = null
            scope.launch {
                runCatching { client.startDm(username) }.onSuccess(onStarted).onFailure { error = it.message }
                busy = false
            }
        }.heightIn(min = 66.dp).padding(horizontal = 10.dp, vertical = 6.dp),
        Arrangement.spacedBy(13.dp),
        Alignment.CenterVertically,
    ) {
        Avatar(username, 46.dp)
        Column {
            Text("Message @$username", style = look(16.0, FontWeight.SemiBold))
            Text(
                error ?: if (busy) "Looking…" else "Start a new chat",
                color = if (error != null) Shade.bad else Shade.dim, style = look(14.0),
            )
        }
    }
}

/** Something to know, over the chats. */
@Composable
private fun Banner(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(start = 14.dp, end = 14.dp, bottom = 10.dp).background(Shade.up, rowShape)
            .animateContentSize().padding(start = 14.dp, end = 10.dp, top = 9.dp, bottom = 9.dp),
        content = content,
    )
}

/** A newer Tether is out: get and install it. */
@Composable
private fun UpdateBanner(update: Updates.State, updates: Updates) {
    val version = update.release.version
    val percent = update.percent
    Banner {
        Row(Modifier.fillMaxWidth().heightIn(min = 34.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Text(
                update.problem ?: when {
                    percent != null -> "Getting Tether $version…"
                    update.file != null -> "Tether $version is ready."
                    else -> "Tether $version is out."
                },
                Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                style = look(15.0),
            )
            if (percent != null) {
                Text("$percent%", Modifier.padding(end = 4.dp), Shade.dim, style = look(15.0))
            } else {
                MainButton(if (update.problem != null) "Try Again" else if (update.file != null) "Install" else "Update", small = true) { updates.go() }
            }
        }
        if (percent != null) {
            LinearProgressIndicator(
                { percent / 100f }, Modifier.fillMaxWidth().padding(top = 8.dp, end = 4.dp), LocalMine.current.line, Shade.highest,
                gapSize = 0.dp, drawStopIndicator = {},
            )
        }
    }
}

@Composable
private fun ConversationRow(
    conversation: Conversation,
    picture: ImageBitmap?,
    typing: List<String>,
    draft: String?,
    selected: Boolean,
    /** You're in the call that's going on in it. */
    joined: Boolean,
    onJoin: (String) -> Unit,
    onHold: () -> Unit,
    onClick: () -> Unit,
) {
    val hue = Hues.of(conversation.title)
    val news = conversation.news
    val unread = news > 0u || conversation.markedUnread
    val call = conversation.callNow
    val lit = call != null || selected
    val quiet = if (lit) hue.soft else Shade.faint
    // Beside very large text nothing else fits.
    val large = LocalDensity.current.fontScale >= 1.6f
    val time: @Composable () -> Unit = {
        if (call != null) CallTime(call.since, quiet)
        else Text(briefTime(LocalContext.current, conversation.lastActivity), color = quiet, style = look(12.0), maxLines = 1)
    }
    Row(
        Modifier.fillMaxWidth().clip(rowShape).background(if (lit) hue.middle else Color.Transparent)
            .combinedClickable(onLongClickLabel = "open its menu", onLongClick = onHold, onClick = onClick)
            .heightIn(min = 66.dp).padding(horizontal = 10.dp, vertical = 6.dp),
        Arrangement.spacedBy(13.dp),
        Alignment.CenterVertically,
    ) {
        Avatar(conversation.title, 46.dp, picture)
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
                    Text(
                        conversation.title, Modifier.weight(1f, fill = false),
                        style = look(16.0, FontWeight.SemiBold).writtenInLine, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                    if (conversation.muted) Icon(Sign.BellOff, "Muted", tint = quiet, across = 14.dp)
                    if (!large && call != null) time()
                }
                if (!large && call == null) Box(Modifier.padding(start = 8.dp)) { time() }
            }
            Row(Modifier.heightIn(min = 20.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
                if (call != null) {
                    val says = if (joined) "You're in this call" else call.words ?: "There's a call"
                    Text(says, Modifier.weight(1f), hue.line, style = look(14.0), maxLines = 2, overflow = TextOverflow.Ellipsis)
                } else {
                    val colour = if (unread) Shade.ink else if (lit) hue.soft else Shade.dim
                    val (text, signs) = lastWords(conversation, typing, draft, hue, colour)
                    Text(
                        text, Modifier.weight(1f), colour,
                        style = look(14.0).writtenInLine, maxLines = if (large) 2 else 1, overflow = TextOverflow.Ellipsis, inlineContent = signs,
                    )
                }
                if (conversation.pinned) Icon(Sign.Pin, "Pinned", tint = quiet, across = 14.dp)
                // Quieter for a muted chat.
                val loud = hue.takeIf { !conversation.muted }
                if (conversation.mentioned) Count("@", hue, "Someone mentioned you")
                if (news > 0u) {
                    val count = if (news > 99u) "99+" else news.toString()
                    Count(count, loud, "$count unread")
                } else if (conversation.markedUnread) {
                    Box(
                        Modifier.size(11.dp).background(loud?.line ?: Shade.highest, CircleShape)
                            .semantics { contentDescription = "Marked as unread" },
                    )
                }
            }
            if (large) time()
        }
        if (call != null) MainButton(if (joined) "Return" else "Join", hue = hue, small = true) { onJoin(call.callId) }
    }
}

/** The call that's going on in it, if it's yours to join. */
private val Conversation.callNow get() = ongoingCall.takeIf { state == ConversationState.ACTIVE }

/** How much is unread. That a call began isn't counted while it goes on: the list says so by itself. */
private val Conversation.news get() = if (callNow?.unread == true && unread > 0u) unread - 1u else unread

/** For how long a call has been going on, minute by minute. */
@Composable
private fun CallTime(since: Long, colour: Color) {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(since, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                now = System.currentTimeMillis()
                delay(60_050 - (now - since).mod(60_000L))
            }
        }
    }
    val lasts = (now - since).coerceAtLeast(0)
    val says = minutesSoFar(lasts)?.let { "for $it" } ?: "just now"
    Text(goingFor(lasts), Modifier.clearAndSetSemantics { text = AnnotatedString(says) }, colour, style = look(13.0), maxLines = 1)
}

/** The second line of a chat in the list: what's going on in it, or what was said last. */
@Composable
private fun lastWords(
    conversation: Conversation, typing: List<String>, draft: String?, hue: Hue, colour: Color,
): Pair<AnnotatedString, Map<String, InlineTextContent>> {
    val group = conversation.kind == ConversationKind.GROUP
    val last = conversation.lastMessage
    var signs = emptyMap<String, InlineTextContent>()
    val text = buildAnnotatedString {
        when {
            conversation.state == ConversationState.REQUEST ->
                withStyle(SpanStyle(hue.line)) { append(if (group) "You were added" else "Wants to message you") }
            conversation.state == ConversationState.LEFT -> append("You're no longer in it")
            typing.isNotEmpty() ->
                withStyle(SpanStyle(Hues.of(typing.first()).line)) { append(if (group) "${typing.first()} is typing…" else "typing…") }
            draft != null -> {
                withStyle(SpanStyle(Shade.warned)) { append("Draft: ") }
                append(draft.replace('\n', ' '))
            }
            last == null -> append("No messages yet")
            else -> {
                if (conversation.lastUnsent) withStyle(SpanStyle(Shade.bad)) { append("Not sent: ") }
                else conversation.lastSender?.let { append("$it: ") }
                signs = appendAbout(last, colour)
            }
        }
    }
    return text to signs
}

/** Whose picture a conversation shows: the group's own, or the other person's in a DM. */
fun pictureId(conversation: Conversation): String? =
    if (conversation.kind == ConversationKind.GROUP) conversation.id else conversation.members.firstOrNull()?.userId

/** The middle square of a picture, upright and at most 256 pixels across: JPEG, or PNG if it's see-through. */
fun squarePicture(context: Context, uri: Uri): Pair<ByteArray, String> {
    val decoded = if (Build.VERSION.SDK_INT >= 28) {
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val side = minOf(info.size.width, info.size.height)
            if (side > 1024) decoder.setTargetSampleSize(side / 1024)
        }
    } else {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        context.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it, null, bounds) }
        val options = BitmapFactory.Options().apply {
            inSampleSize = (minOf(bounds.outWidth, bounds.outHeight) / 1024).coerceAtLeast(1)
        }
        context.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it, null, options) }
            ?: error("not a picture")
    }
    val side = minOf(decoded.width, decoded.height)
    val square = Bitmap.createBitmap(decoded, (decoded.width - side) / 2, (decoded.height - side) / 2, side, side)
    val target = minOf(side, 256)
    val scaled = Bitmap.createScaledBitmap(square, target, target, true)
    val png = scaled.hasAlpha()
    val bytes = ByteArrayOutputStream().use { out ->
        scaled.compress(if (png) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG, 90, out)
        out.toByteArray()
    }
    return bytes to (if (png) "image/png" else "image/jpeg")
}

/** Someone's profile picture (or a group's, by its id), once this phone has it; redrawn when it changes. */
@Composable
fun rememberPicture(tether: Tether, userId: String?): ImageBitmap? {
    val version by tether.pictures.version.collectAsStateWithLifecycle()
    return remember(userId, version) { userId?.let(tether.pictures::get) }
}
