package xyz.t3500000.tether.ui

import kotlin.math.abs
import android.Manifest
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import android.provider.Settings
import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Forum
import androidx.compose.material.icons.outlined.MarkChatRead
import androidx.compose.material.icons.outlined.MarkChatUnread
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.NotificationsOff
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.Updates
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.Hit
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.faceOf
import xyz.t3500000.tether.opaque

@OptIn(ExperimentalMaterial3Api::class)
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
    // Null until they've been read.
    var conversations by remember { mutableStateOf(tether.listed) }
    var typing by remember { mutableStateOf<Map<String, List<String>>>(emptyMap()) }
    val drafts by tether.drafts.collectAsStateWithLifecycle()
    val call by tether.calls.active.collectAsStateWithLifecycle()
    var search by rememberSaveable { mutableStateOf("") }
    val list = rememberLazyListState()
    /** The chat held down: what can be done with it. */
    var holding by remember { mutableStateOf<Conversation?>(null) }
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val me = remember(client) { client.account() }
    val update by tether.updates.state.collectAsStateWithLifecycle()
    // One that's found while you look at the list waits until you're back at
    // it: the banner would move the chats away from under your finger.
    var updateKnown by remember { mutableStateOf(update != null) }
    LifecycleStartEffect(client) {
        updateKnown = tether.updates.state.value != null
        tether.updates.check()
        onStopOrDispose { }
    }
    suspend fun reload() {
        conversations = withContext(Dispatchers.IO) { runCatching { client.conversations() }.getOrDefault(conversations) }
        tether.listed = conversations
    }
    LaunchedEffect(client) {
        reload()
        tether.events.collect { event ->
            if (event is Event.Typing) {
                typing = typing + (event.conversationId to client.typing(event.conversationId))
            } else {
                reload()
            }
        }
    }
    var muting by remember { mutableStateOf<Conversation?>(null) }
    var deleting by remember { mutableStateOf<Conversation?>(null) }
    fun read(chat: Conversation) {
        scope.launch {
            withContext(Dispatchers.IO) { runCatching { client.markRead(chat.id) } }
            tether.notifications.clearMessages(chat.id)
            reload()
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
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Tether") },
                actions = {
                    IconButton(onAccount) {
                        Box(Modifier.semantics { contentDescription = "Account" }) {
                            Avatar(me.username, 32.dp, rememberPicture(tether, me.userId))
                        }
                    }
                },
            )
        },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = onNew,
                // The text isn't read out, so the icon says it.
                icon = { Icon(Icons.Outlined.Edit, "New Chat") },
                text = { Text("New Chat") },
                // Out of the way once you're looking further down.
                expanded = !list.canScrollBackward,
            )
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            OfflineBar(tether)
            update?.takeIf { updateKnown }?.let { UpdateBanner(it, tether.updates) }
            NotificationsBanner()
            val all = conversations
            if (all == null) {
                // Read in a moment.
            } else if (all.isEmpty()) {
                NoConversations(Modifier.fillMaxWidth().weight(1f))
            } else {
                SearchBox(search, "Search or type a username") { search = it }
                // Messages with those words, a moment after the chats by that name.
                var hits by remember { mutableStateOf<List<Hit>>(emptyList()) }
                LaunchedEffect(search, all) {
                    // One letter is in nearly every message.
                    if (search.trim().length < 2) { hits = emptyList(); return@LaunchedEffect }
                    delay(200)
                    hits = withContext(Dispatchers.IO) { runCatching { client.search(search, null, HITS) }.getOrDefault(emptyList()) }
                }
                val found = remember(all, search) { matching(all, search) }
                LazyColumn(
                    Modifier.fillMaxWidth().weight(1f),
                    state = list,
                    // The last one can come out from under the button.
                    contentPadding = PaddingValues(bottom = 88.dp),
                ) {
                    items(found, key = { it.id }) { conversation ->
                        val picture = rememberPicture(tether, pictureId(conversation))
                        val left = conversation.state == ConversationState.LEFT
                        val unread = conversation.unread > 0u || conversation.markedUnread
                        SwipedRow(
                            // Accepting a request comes first.
                            right = when {
                                conversation.state != ConversationState.ACTIVE -> null
                                unread -> Swipe("Read", Icons.Outlined.MarkChatRead) { read(conversation) }
                                else -> Swipe("Unread", Icons.Outlined.MarkChatUnread) { unread(conversation) }
                            },
                            left = when {
                                left -> Swipe("Delete", Icons.Outlined.DeleteOutline) { deleting = conversation }
                                conversation.muted -> Swipe("Unmute", Icons.Outlined.Notifications) { mute(conversation) }
                                else -> Swipe("Mute", Icons.Outlined.NotificationsOff) { mute(conversation) }
                            },
                            Modifier.animateItem(),
                        ) {
                            ConversationRow(
                                conversation, picture,
                                typing = typing[conversation.id].orEmpty(),
                                draft = drafts[conversation.id]?.text?.trim()
                                    ?.takeIf { it.isNotEmpty() && conversation.id != selected },
                                selected = conversation.id == selected,
                                joined = conversation.id == call?.conversationId,
                                modifier = Modifier,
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
                    } else if (found.isEmpty() && hits.isEmpty()) {
                        item(key = "nothing") { Nothing("Nothing found.") }
                    }
                    if (hits.isNotEmpty()) {
                        item(key = "messages") { SheetHeading("Messages", start = 16.dp) }
                        items(hits, key = { "message ${it.message.id}" }) { hit ->
                            val chat = all.firstOrNull { it.id == hit.message.conversationId } ?: return@items
                            HitRow(tether, hit, chat) { onOpen(chat.id, hit.message.id) }
                        }
                    }
                }
            }
        }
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

/** What dragging a chat sideways does. */
private class Swipe(val name: String, val icon: ImageVector, val onDone: () -> Unit)

/**
 * A chat that can be dragged to either side: past a point, letting go does
 * what shows there. The menu, by holding it down, has all of it too.
 */
@Composable
private fun SwipedRow(right: Swipe?, left: Swipe?, modifier: Modifier, content: @Composable () -> Unit) {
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
    val colors = MaterialTheme.colorScheme
    Box(
        modifier.draggable(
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
                Modifier.matchParentSize().background(if (ready) colors.primaryContainer else colors.surfaceContainerHigh),
                contentAlignment = if (side > 0) AbsoluteAlignment.CenterLeft else AbsoluteAlignment.CenterRight,
            ) {
                Column(Modifier.width(84.dp), Arrangement.spacedBy(2.dp), Alignment.CenterHorizontally) {
                    val color = if (ready) colors.onPrimaryContainer else colors.onSurfaceVariant
                    Icon(shown.icon, null, tint = color)
                    Text(shown.name, color = color, style = MaterialTheme.typography.labelMedium, maxLines = 1)
                }
            }
        }
        Box(Modifier.graphicsLayer { translationX = moved.value }.background(if (side == 0) Color.Transparent else colors.background)) { content() }
    }
}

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
    BottomSheet(onDone) { close ->
        PersonRow(conversation.title, picture)
        // Accepting a request comes first.
        if (conversation.state == ConversationState.ACTIVE) {
            if (conversation.unread > 0u || conversation.markedUnread) {
                SheetRow("Mark as Read", Icons.Outlined.MarkChatRead) { close(onRead) }
            } else {
                SheetRow("Mark as Unread", Icons.Outlined.MarkChatUnread) { close(onUnread) }
            }
        }
        SheetRow(if (conversation.pinned) "Unpin" else "Pin to Top", Icons.Outlined.PushPin) { close(onPin) }
        // Nothing comes from a group you're out of.
        if (left) SheetRow("Delete Chat", Icons.Outlined.DeleteOutline, MaterialTheme.colorScheme.error) { close(onDelete) }
        if (!left) SheetRow(
            if (conversation.muted) "Unmute" else "Mute…",
            if (conversation.muted) Icons.Outlined.Notifications else Icons.Outlined.NotificationsOff,
        ) { close(onMute) }
        if (!left) Text(
            if (conversation.muted) mutedNote(LocalContext.current, conversation) else "Muted chats don't notify you on this phone. Calls still ring.",
            Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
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
        Surface(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            shape = MaterialTheme.shapes.large,
            color = MaterialTheme.colorScheme.secondaryContainer,
        ) {
            Column(Modifier.padding(start = 16.dp, end = 8.dp, top = 12.dp, bottom = 4.dp)) {
                Text("Notifications are off", style = MaterialTheme.typography.titleSmall)
                Text("You won't hear about new messages or calls.", style = MaterialTheme.typography.bodyMedium)
                Row(Modifier.align(Alignment.End)) {
                    TextButton({ settings.edit().putBoolean("no-notifications", true).apply(); wanted = false }) { Text("Not Now") }
                    TextButton({ ask.launch(Manifest.permission.POST_NOTIFICATIONS) }) { Text("Turn On") }
                }
            }
        }
    }
}

@Composable
private fun NoConversations(modifier: Modifier) {
    Column(modifier.padding(32.dp), Arrangement.Center, Alignment.CenterHorizontally) {
        Icon(Icons.Outlined.Forum, null, Modifier.size(64.dp), tint = MaterialTheme.colorScheme.primary)
        Text("No chats yet", Modifier.padding(top = 16.dp), style = MaterialTheme.typography.titleLarge)
        Text(
            "Start one with New Chat. All you need is someone's username.",
            Modifier.padding(top = 8.dp),
            textAlign = TextAlign.Center,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
internal fun SearchBox(
    text: String,
    prompt: String,
    requester: FocusRequester? = null,
    busy: Boolean = false,
    onGo: (() -> Unit)? = null,
    onText: (String) -> Unit,
) {
    val focus = LocalFocusManager.current
    TextField(
        value = text,
        onValueChange = onText,
        placeholder = { Text(prompt, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        leadingIcon = { Icon(Icons.Default.Search, null) },
        trailingIcon = when {
            busy -> ({ CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) })
            text.isEmpty() -> null
            else -> ({ IconButton({ onText("") }) { Icon(Icons.Default.Close, "Clear") } })
        },
        singleLine = true,
        shape = CircleShape,
        colors = TextFieldDefaults.colors(focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent),
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = if (onGo != null) ImeAction.Go else ImeAction.Search),
        keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }, onGo = { onGo?.invoke() }),
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 8.dp)
            .then(if (requester != null) Modifier.focusRequester(requester) else Modifier),
    )
    // Back clears the search before it leaves.
    BackHandler(text.isNotEmpty()) { onText(""); focus.clearFocus() }
}

/** The chats whose name, or someone in them, has what's searched for: the best matches first. */
internal fun matching(all: List<Conversation>, search: String): List<Conversation> {
    val wanted = search.trim().removePrefix("@").lowercase()
    if (wanted.isEmpty()) return all
    fun rank(conversation: Conversation) = when {
        conversation.title.lowercase().startsWith(wanted) -> 0
        conversation.title.lowercase().contains(wanted) -> 1
        conversation.members.any { it.username.contains(wanted) } -> 2
        else -> 3
    }
    return all.filter { rank(it) < 3 }.sortedBy(::rank)
}

/** What's searched for, if it could be someone's username. */
internal fun searchedUsername(search: String): String? =
    search.trim().removePrefix("@").lowercase().takeIf { Regex("[a-z][a-z0-9_.]{2,31}").matches(it) }

/** Nobody you've talked to by that name: offer to. */
@Composable
private fun StartWith(client: TetherClient, username: String, onStarted: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    var busy by remember(username) { mutableStateOf(false) }
    var error by remember(username) { mutableStateOf<String?>(null) }
    Row(
        Modifier.fillMaxWidth().clickable(enabled = !busy) {
            busy = true
            error = null
            scope.launch {
                runCatching { client.startDm(username) }.onSuccess(onStarted).onFailure { error = it.message }
                busy = false
            }
        }.padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(username, 52.dp)
        Column(Modifier.padding(start = 16.dp)) {
            Text("Message @$username", style = MaterialTheme.typography.bodyLarge)
            Text(
                error ?: if (busy) "Looking…" else "Start a new chat",
                style = MaterialTheme.typography.bodyMedium,
                color = if (error != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** A newer Tether is out: get and install it. */
@Composable
private fun UpdateBanner(update: Updates.State, updates: Updates) {
    val version = update.release.version
    val percent = update.percent
    Column(
        Modifier.fillMaxWidth().padding(bottom = 8.dp)
            .background(MaterialTheme.colorScheme.secondaryContainer).animateContentSize(),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 16.dp, end = 8.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                update.problem ?: when {
                    percent != null -> "Getting Tether $version…"
                    update.file != null -> "Tether $version is ready."
                    else -> "Tether $version is out."
                },
                Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
            if (percent != null) {
                Text("$percent%", Modifier.padding(end = 8.dp), color = MaterialTheme.colorScheme.onSecondaryContainer)
            } else {
                TextButton({ updates.go() }) {
                    Text(if (update.problem != null) "Try Again" else if (update.file != null) "Install" else "Update")
                }
            }
        }
        if (percent != null) LinearProgressIndicator({ percent / 100f }, Modifier.fillMaxWidth())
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
    modifier: Modifier,
    onJoin: (String) -> Unit,
    onHold: () -> Unit,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val unread = conversation.unread > 0u || conversation.markedUnread
    Row(
        modifier.fillMaxWidth()
            .background(if (selected) colors.secondaryContainer else Color.Transparent)
            .combinedClickable(onLongClickLabel = "open its menu", onLongClick = onHold, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(conversation.title, 52.dp, picture)
        Column(Modifier.weight(1f).padding(start = 16.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        conversation.title,
                        Modifier.weight(1f, fill = false),
                        style = MaterialTheme.typography.bodyLarge,
                        fontWeight = if (unread) FontWeight.SemiBold else FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (conversation.muted) {
                        Icon(Icons.Outlined.NotificationsOff, "Muted", Modifier.padding(start = 6.dp).size(16.dp), tint = colors.onSurfaceVariant)
                    }
                }
                Text(
                    briefTime(LocalContext.current, conversation.lastActivity),
                    Modifier.padding(start = 8.dp),
                    style = MaterialTheme.typography.labelMedium,
                    color = if (unread) colors.primary else colors.onSurfaceVariant,
                )
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                val active = conversation.state == ConversationState.ACTIVE
                val last = conversation.lastMessage
                val text = buildAnnotatedString {
                    when {
                        conversation.state == ConversationState.REQUEST -> withStyle(SpanStyle(colors.primary)) {
                            append(if (conversation.kind == ConversationKind.GROUP) "You were added" else "Wants to message you")
                        }
                        !active -> append("You're no longer in it")
                        typing.isNotEmpty() -> withStyle(SpanStyle(colors.primary)) {
                            append(if (conversation.kind == ConversationKind.GROUP) "${typing.first()} is typing…" else "typing…")
                        }
                        draft != null -> {
                            withStyle(SpanStyle(colors.error)) { append("Draft: ") }
                            append(draft.replace('\n', ' '))
                        }
                        last == null -> append("No messages yet")
                        conversation.lastUnsent -> {
                            withStyle(SpanStyle(colors.error)) { append("Not sent: ") }
                            append(last)
                        }
                        else -> append(conversation.lastSender?.let { "$it: $last" } ?: last)
                    }
                }
                Text(
                    text,
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (unread) colors.onSurface else colors.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (conversation.pinned) {
                    Icon(Icons.Outlined.PushPin, "Pinned", Modifier.padding(start = 8.dp).size(16.dp), tint = colors.onSurfaceVariant)
                }
                if (conversation.mentioned) {
                    Badge(Modifier.padding(start = 8.dp), containerColor = colors.primary, contentColor = colors.onPrimary) {
                        Text("@", Modifier.semantics { contentDescription = "Someone mentioned you" }.padding(horizontal = 1.dp))
                    }
                }
                if (unread) {
                    // Quieter for a muted chat.
                    val (behind, on) = if (conversation.muted) colors.outline to colors.surface else colors.primary to colors.onPrimary
                    if (conversation.unread == 0u) {
                        Box(
                            Modifier.padding(start = 8.dp, end = 2.dp).size(12.dp).background(behind, CircleShape)
                                .semantics { contentDescription = "Marked as unread" },
                        )
                    } else Badge(Modifier.padding(start = 8.dp), containerColor = behind, contentColor = on) {
                        val count = if (conversation.unread > 99u) "99+" else conversation.unread.toString()
                        Text(count, Modifier.semantics { contentDescription = "$count unread" }.padding(horizontal = 2.dp))
                    }
                }
            }
        }
        val call = conversation.ongoingCall
        if (call != null && conversation.state == ConversationState.ACTIVE) {
            Button(
                { onJoin(call) },
                Modifier.padding(start = 12.dp).height(36.dp),
                colors = ButtonDefaults.buttonColors(containerColor = CallGreen, contentColor = Color.White),
                contentPadding = PaddingValues(horizontal = 14.dp),
            ) {
                Icon(Icons.Default.Call, null, Modifier.padding(end = 6.dp).size(16.dp))
                Text(if (joined) "Return" else "Join")
            }
        }
    }
}

/** The recovery key: set one up, replace it, or turn it off. */
@Composable
internal fun RecoverySection(client: TetherClient, enabled: Boolean) {
    val scope = rememberCoroutineScope()
    // null while checking.
    var on by remember { mutableStateOf<Boolean?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var key by remember { mutableStateOf<String?>(null) }
    var asking by remember { mutableStateOf<String?>(null) }
    var unchecked by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(client) {
        runCatching { client.recoveryEnabled() }
            .onSuccess { on = it }
            .onFailure { unchecked = "Couldn't check whether it's on: ${it.message}" }
    }
    fun makeKey() {
        busy = true
        error = null
        scope.launch {
            runCatching { client.setUpRecovery() }
                .onSuccess { key = it; on = true }
                .onFailure { error = "Couldn't set up a recovery key: ${it.message}" }
            busy = false
        }
    }
    fun turnOff() {
        busy = true
        error = null
        scope.launch {
            runCatching { client.turnOffRecovery() }
                .onSuccess { on = false }
                .onFailure { error = "Couldn't turn it off: ${it.message}" }
            busy = false
        }
    }
    Text(
        when (on) {
            null -> unchecked ?: "Checking…"
            true -> "On. With your username and recovery key you can restore your account and conversations on a new device if you lose all of yours."
            false -> "Off. If you lose every device with Tether on it, your account and conversations are gone. A recovery key lets you restore them on a new device."
        },
        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 4.dp),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    val ready = on != null && enabled && !busy
    if (on == true) {
        OutlinedButton({ asking = "replace" }, enabled = ready) { Text("Make a New Recovery Key") }
        TextButton({ asking = "off" }, enabled = ready) { Text("Turn Off") }
    } else {
        Button(::makeKey, enabled = ready) { Text("Set Up Recovery Key") }
    }
    error?.let { Text(it, color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center) }
    when (asking) {
        "replace" -> AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text("Make a New Recovery Key?") },
            text = { Text("Your current recovery key stops working.") },
            confirmButton = { TextButton({ asking = null; makeKey() }) { Text("Make New Key") } },
            dismissButton = { TextButton({ asking = null }) { Text("Cancel") } },
        )
        "off" -> AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text("Turn Off the Recovery Key?") },
            text = { Text("If you then lose every device with Tether on it, your account and conversations can't be restored.") },
            confirmButton = { TextButton({ asking = null; turnOff() }) { Text("Turn Off") } },
            dismissButton = { TextButton({ asking = null }) { Text("Cancel") } },
        )
    }
    key?.let { shown -> RecoveryKeyDialog(shown) { key = null } }
}

/** A new recovery key, shown once, until it's been saved. */
@Composable
private fun RecoveryKeyDialog(key: String, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboard.current
    var copied by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = {},
        title = { Text("Your Recovery Key") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    "Write it down, or keep it in a password manager: it's shown only this once. With it and your username, anyone can take over your account, so keep it private.",
                )
                Surface(
                    Modifier.fillMaxWidth().semantics { contentDescription = "Recovery key" },
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    shape = MaterialTheme.shapes.medium,
                ) {
                    SelectionContainer {
                        Text(
                            // Two lines of four groups, rather than wherever it happens to wrap.
                            key.split("-").chunked(4).joinToString("\n") { it.joinToString("-") },
                            Modifier.fillMaxWidth().padding(16.dp),
                            fontFamily = FontFamily.Monospace,
                            style = MaterialTheme.typography.titleMedium,
                            textAlign = TextAlign.Center,
                        )
                    }
                }
                TextButton({
                    scope.launch {
                        val clip = ClipData.newPlainText("Tether recovery key", key)
                        // Keeps it out of the clipboard preview on Android 13 and later.
                        clip.description.extras = PersistableBundle().apply {
                            putBoolean("android.content.extra.IS_SENSITIVE", true)
                        }
                        clipboard.setClipEntry(ClipEntry(clip))
                        copied = true
                    }
                }) { Text(if (copied) "Copied" else "Copy") }
            }
        },
        confirmButton = { TextButton(onDone) { Text("I've Saved It") } },
    )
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

/** Their picture, or their initials on a colour that goes with the name. */
@Composable
fun Avatar(name: String, size: Dp, picture: ImageBitmap? = null) {
    if (picture != null) {
        Image(picture, null, Modifier.size(size).clip(CircleShape), contentScale = ContentScale.Crop)
        return
    }
    val face = remember(name) { faceOf(name) }
    val colours = remember(face) { Brush.verticalGradient(listOf(Color(opaque(face.top)), Color(opaque(face.bottom)))) }
    // Their name is next to it, for screen readers.
    Box(Modifier.size(size).clip(CircleShape).background(colours).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
        // As large as the circle asks for, whatever size text has.
        val height = with(LocalDensity.current) { (size * 0.42f).toSp() }
        Text(face.initials, color = Color(opaque(face.letters)), maxLines = 1, softWrap = false, style = TextStyle(fontSize = height, fontWeight = FontWeight.Bold))
    }
}
