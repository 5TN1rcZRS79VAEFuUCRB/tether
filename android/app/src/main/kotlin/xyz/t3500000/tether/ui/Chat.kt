package xyz.t3500000.tether.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.view.ContextThemeWrapper
import android.view.MotionEvent
import android.widget.FrameLayout
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.content.ReceiveContentListener
import androidx.compose.foundation.content.consume
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.CallMissed
import androidx.compose.material.icons.automirrored.filled.Reply
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.automirrored.outlined.Forward
import androidx.compose.material.icons.automirrored.outlined.InsertDriveFile
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.TextFields
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isAltPressed
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.emoji2.emojipicker.EmojiPickerView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.text.DateFormat
import java.util.Calendar
import java.util.Date
import java.util.UUID
import kotlin.math.abs
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import xyz.t3500000.tether.Files
import xyz.t3500000.tether.Outgoing
import xyz.t3500000.tether.Photos
import xyz.t3500000.tether.Picks
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.MessageStatus
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.toast

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Chat(
    tether: Tether,
    client: TetherClient,
    conversationId: String,
    /** A message to show, wherever in the chat it is, */
    goTo: String?,
    /** and it's been shown. */
    onThere: () -> Unit,
    onBack: () -> Unit,
    onDetails: () -> Unit,
    onForward: (List<String>) -> Unit,
    onCall: (Boolean) -> Unit,
    onJoin: (String, Boolean) -> Unit,
) {
    // As the list has it, so its name and picture are there at once.
    var conversation by remember { mutableStateOf(tether.listed?.firstOrNull { it.id == conversationId }) }
    /** Its messages have been read. */
    var loadedOnce by remember(conversationId) { mutableStateOf(false) }
    val cameIn = remember(conversationId) { System.currentTimeMillis() }
    var messages by remember { mutableStateOf<List<Message>>(emptyList()) }
    /** How many messages to show: more load as you scroll up to the oldest. */
    var limit by remember(conversationId) { mutableStateOf(PAGE) }
    /** What's being written. */
    val field = remember(conversationId) { TextFieldState(tether.drafts.value[conversationId]?.text ?: "") }
    var error by remember { mutableStateOf<String?>(null) }
    var typing by remember { mutableStateOf<List<String>>(emptyList()) }
    var replyingTo by remember(conversationId) { mutableStateOf<Message?>(null) }
    /** What the draft answers, until it's been looked up. */
    var draftAnswers by remember(conversationId) { mutableStateOf(tether.drafts.value[conversationId]?.replyTo) }
    /** How many times Reply was chosen. */
    var replies by remember(conversationId) { mutableIntStateOf(0) }
    fun keepDraft() = tether.keepDraft(conversationId, field.text.toString(), replyingTo?.id ?: draftAnswers)
    /** The message being changed, where it is in the chat. */
    var editing by remember(conversationId) { mutableStateOf<Message?>(null) }
    /** To delete for everyone, once that's been confirmed: a message, or all of an album. */
    var deleting by remember(conversationId) { mutableStateOf<List<Message>>(emptyList()) }
    /** The picture or video on the whole screen, and those to swipe to. */
    var viewing by remember(conversationId) { mutableStateOf<Pair<List<Sight>, Sight>?>(null) }
    /** The first message you hadn't read when you came in: the line over it stays while you're here. */
    var newFrom by remember(conversationId) { mutableStateOf<String?>(null) }
    /** The newest message when you were last at the bottom: what came after it is counted on the way down. */
    var lastSeen by remember(conversationId) { mutableStateOf<String?>(null) }
    var recorder by remember { mutableStateOf<VoiceRecorder?>(null) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val picks = remember(conversationId) { tether.picks(conversationId) }
    /** Shown big, from the row of picked ones. */
    var looking by remember(conversationId) { mutableStateOf<Outgoing?>(null) }
    // Shared from another app: here to look over and send.
    val sharing by tether.sharing.collectAsStateWithLifecycle()
    LaunchedEffect(conversationId, sharing) {
        val (chat, shared) = sharing ?: return@LaunchedEffect
        if (chat != conversationId) return@LaunchedEffect
        tether.sharing.value = null
        if (shared.text.isNotBlank()) {
            field.setTextAndPlaceCursorAtEnd(listOf(field.text, shared.text).filter { it.isNotBlank() }.joinToString("\n"))
        }
        picks.add(shared.files)
    }
    /** The message that what's being sent answers; the next one doesn't. */
    fun answered(): String? = replyingTo?.id.also { replyingTo = null }

    // Sent encrypted, in the order they were picked and shown together; the
    // caption goes with the last, right under them all.
    fun sendOutgoing(picked: List<Outgoing>, caption: String, reply: String?) {
        scope.launch {
            try {
                client.sendFiles(conversationId, picked.map(Outgoing::toSend), caption.takeIf { it.isNotEmpty() }, reply)
            } catch (stopped: CancellationException) {
                // They go on without this screen.
                throw stopped
            } catch (failure: Exception) {
                error = failure.message ?: "Couldn't send the file."
            }
        }
    }
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents(), picks::add)
    val pickMedia = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MAX_PICKED), picks::add)
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken ->
        if (!taken) {
            Photos.discard(context)
            return@rememberLauncherForActivityResult
        }
        picks.addPhoto()
    }
    fun openCamera() {
        try {
            camera.launch(Photos.target(context))
        } catch (failure: Exception) {
            error = "Couldn't open the camera."
        }
    }
    // Android wants this even for the camera app, since Tether uses the camera in calls.
    val askCamera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) openCamera() else error = "Tether needs the camera to take photos."
    }
    fun startRecording() {
        recorder = try {
            VoiceRecorder(context)
        } catch (failure: Exception) {
            error = "Couldn't record: ${failure.message}"
            null
        }
    }
    val askMicrophone = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) startRecording() else error = "Tether needs the microphone to record."
    }
    DisposableEffect(conversationId) {
        // Several voice messages in a row play one after another.
        Playback.following = { fileId ->
            fun voiceOf(message: Message?) = (message?.body as? MessageBody.Attachment)?.attachment?.takeIf { it.voice }
            val at = messages.indexOfFirst { voiceOf(it)?.fileId == fileId }
            messages.getOrNull(at - 1)?.takeIf { it.senderUserId == messages[at].senderUserId }.let(::voiceOf)
        }
        onDispose {
            recorder?.cancel()
            // A voice message plays while its chat is open.
            Playback.following = { null }
            Playback.stopVoice()
        }
    }
    val list = rememberLazyListState()
    /** The message just jumped to from a reply, outlined for a moment. */
    var highlighted by remember { mutableStateOf<String?>(null) }

    DisposableEffect(conversationId) {
        tether.visibleConversation.value = conversationId
        tether.notifications.clearMessages(conversationId)
        onDispose {
            if (tether.visibleConversation.value == conversationId) tether.visibleConversation.value = null
            keepDraft()
            if (field.text.isNotEmpty()) tether.stopTyping(conversationId)
        }
    }
    LaunchedEffect(conversationId) {
        draftAnswers?.let { id ->
            val answered = withContext(Dispatchers.IO) { runCatching { client.message(conversationId, id) }.getOrNull() }
            if (replyingTo == null) replyingTo = answered?.takeUnless { it.body is MessageBody.Deleted }
            draftAnswers = null
        }
        snapshotFlow { field.text.toString() to replyingTo?.id }.drop(1).collectLatest {
            delay(500)
            keepDraft()
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { keepDraft() }
    LaunchedEffect(conversationId) {
        snapshotFlow { field.text.toString() }.drop(1).collect {
            if (it.isNotEmpty()) { error = null; picks.error = null }
            launch { runCatching { client.setTyping(conversationId, it.isNotEmpty()) } }
        }
    }
    val albums = remember(messages) { albumsOf(messages) }
    val gone = remember(messages, newFrom) { deletedRuns(messages, newFrom) }
    // The rest of an album, and of several deleted in a row, takes no room.
    val third by rememberUpdatedState(
        messages.indices.asSequence().filter { albums[messages[it].id]?.isEmpty() != true && gone[messages[it].id] != 0 }.elementAtOrNull(2) ?: messages.size,
    )
    /** On the way down to what just came in. */
    var following by remember { mutableStateOf(false) }
    // Well up from the newest message: past a few of them, or half a screen into a tall one.
    val away by remember {
        derivedStateOf {
            !following && (list.firstVisibleItemIndex > third || list.firstVisibleItemScrollOffset > list.layoutInfo.viewportSize.height / 2)
        }
    }
    var opened by remember(conversationId) { mutableStateOf(false) }
    val screen = context.resources.displayMetrics.heightPixels
    val density = LocalDensity.current
    LaunchedEffect(conversationId, limit) {
        suspend fun reload() {
            val opening = !loadedOnce
            val (loaded, newest) = withContext(Dispatchers.IO) {
                runCatching {
                    // From where you left off, unless that's very far.
                    if (opening) {
                        newFrom = client.firstUnread(conversationId)
                        val depth = newFrom?.let { client.depth(conversationId, it) } ?: 0u
                        if (depth in limit..MOST_UNREAD) limit = depth + 50u
                    }
                    client.conversation(conversationId) to client.messages(conversationId, null, limit).asReversed()
                }.getOrNull()
            } ?: return
            if (opening) {
                val first = newest.indexOfFirst { it.id == newFrom }
                // Where you left off, with what's new under it. When that all
                // fits on the screen, the list is at its end all the same.
                if (first > 0 && goTo == null) {
                    val room = list.layoutInfo.viewportSize.height.takeIf { it > 0 } ?: screen
                    list.requestScrollToItem(first, -(room - with(density) { 160.dp.roundToPx() }))
                }
                lastSeen = newest.getOrNull(first + 1)?.id
            }
            // Before they're in the list: several at once push it well up.
            if (opened && !away && newest.isNotEmpty() && newest.first().id != messages.firstOrNull()?.id) following = true
            conversation = loaded
            messages = newest
            loadedOnce = true
            withContext(Dispatchers.IO) { runCatching { client.markRead(conversationId) } }
            // On screen, so the others may hear it was read. Nothing waits
            // for that: on a bad connection it takes a while.
            launch { runCatching { client.sendReadReceipt(conversationId) } }
        }
        reload()
        typing = client.typing(conversationId)
        tether.events.collect { event ->
            val mine = when (event) {
                is Event.Message -> event.message.conversationId == conversationId
                is Event.MessageChanged -> event.conversationId == conversationId
                is Event.Seen -> event.conversationId == conversationId
                is Event.ConversationsChanged -> true
                else -> false
            }
            if (event is Event.Typing && event.conversationId == conversationId) typing = client.typing(conversationId)
            if (mine) reload()
        }
    }
    // Near the oldest message shown, the ones before it load.
    LaunchedEffect(conversationId) {
        snapshotFlow { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index to messages.size }
            .collect { (oldestVisible, shown) ->
                if (oldestVisible != null && shown >= limit.toInt() && oldestVisible >= shown - 20) limit += PAGE
            }
    }
    // Pictures and videos further up are here before you scroll to them.
    LaunchedEffect(conversationId) { runCatching { client.fetchMedia(conversationId) } }
    LaunchedEffect(messages.firstOrNull()?.id) {
        val newest = messages.firstOrNull() ?: return@LaunchedEffect
        // It opens where it should by itself.
        if (!opened) {
            opened = true
            return@LaunchedEffect
        }
        // Not while reading further up, unless you sent it.
        if (newest.outgoing) {
            newFrom = null
            following = true
        }
        if (!following) return@LaunchedEffect
        try {
            list.animateScrollToItem(0)
        } finally {
            // Not when another one came in meanwhile: then it goes on.
            if (isActive) following = false
        }
    }
    LaunchedEffect(away, messages.firstOrNull()?.id) { if (!away) lastSeen = messages.firstOrNull()?.id }
    // The message being changed comes into view, so its box can take the cursor.
    LaunchedEffect(editing?.id) {
        val index = messages.indexOfFirst { it.id == editing?.id }
        if (index >= 0) list.animateScrollToItem(index)
    }
    // Any of its messages, however far back: what's between is loaded.
    val inCall = tether.calls.active.collectAsStateWithLifecycle().value?.callId
    suspend fun show(id: String) {
        if (messages.none { it.id == id }) {
            val depth = withContext(Dispatchers.IO) { runCatching { client.depth(conversationId, id) }.getOrNull() }
            if (depth == null) {
                toast(context, "That message isn't on this phone any more.")
                return
            }
            if (depth + 50u > limit) limit = depth + 50u
            withTimeoutOrNull(10_000) { snapshotFlow { messages }.first { loaded -> loaded.any { it.id == id } } } ?: return
        }
        // One of an album is shown with the first of it.
        val shown = albumsOf(messages).entries.firstOrNull { (_, members) -> members.any { it.id == id } }?.key ?: id
        val index = messages.indexOfFirst { it.id == shown }
        if (index < 0) return
        // The list has it once it's laid out again.
        snapshotFlow { list.layoutInfo.totalItemsCount }.first { it > index }
        // Some way up, with what came before and after it around it.
        val room = list.layoutInfo.viewportSize.height.takeIf { it > 0 } ?: screen
        if (abs(index - list.firstVisibleItemIndex) > 40) list.scrollToItem(index, -room / 3) else list.animateScrollToItem(index, -room / 3)
        highlighted = shown
        delay(1800)
        if (highlighted == shown) highlighted = null
    }
    LaunchedEffect(goTo) {
        if (goTo != null) {
            // Not the moment it takes to come into view.
            launch { show(goTo) }.join()
            onThere()
        }
    }
    val save = rememberSaver(client)
    fun share(attachments: List<Attachment>) {
        scope.launch { runCatching { Files.share(context, client, attachments) }.onFailure { toast(context, "Couldn't share it.") } }
    }
    fun stopEditing() {
        editing = null
    }
    fun saveEdit(message: Message, text: String) {
        stopEditing()
        val changed = text.trim()
        if (changed.isEmpty() || changed == (message.body as? MessageBody.Text)?.text) return
        scope.launch {
            runCatching { client.editMessage(conversationId, message.id, changed) }.onFailure { error = it.message }
        }
    }
    looking?.let { item -> PickedPreview(item) { looking = null } }
    viewing?.let { (all, one) ->
        val active = conversation?.state == ConversationState.ACTIVE
        Viewer(client, all, one, save, onForward = if (active) ({ viewing = null; onForward(listOf(it.id)) }) else null) { viewing = null }
    }
    if (deleting.isNotEmpty()) {
        AlertDialog(
            onDismissRequest = { deleting = emptyList() },
            title = { Text(if (deleting.size > 1) "Delete all ${deleting.size} for everyone?" else "Delete for everyone?") },
            text = { Text("${if (deleting.size > 1) "They disappear" else "It disappears"} for everyone in this conversation.") },
            dismissButton = { TextButton({ deleting = emptyList() }) { Text("Cancel") } },
            confirmButton = {
                TextButton({
                    val ids = deleting.map { it.id }
                    deleting = emptyList()
                    if (editing?.id in ids) stopEditing()
                    if (replyingTo?.id in ids) replyingTo = null
                    tether.finishing {
                        ids.forEach { id -> runCatching { client.deleteMessage(conversationId, id) }.onFailure { error = it.message } }
                    }
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            },
        )
    }
    val current = conversation
    val group = current?.kind == ConversationKind.GROUP
    val me = remember(client) { client.account().username }
    val names = remember(current?.members, me) { Names(if (group) current!!.members.map { it.username } + me else emptyList(), me) }
    CompositionLocalProvider(
        LocalNames provides names,
        LocalViewer provides { sight ->
            // A link's picture isn't among the chat's own.
            viewing = (if (sight.message == null) listOf(sight) else sightsIn(messages.asReversed())) to sight
        },
    ) {
    Scaffold(
        // Nobody touches it while they listen or talk.
        if (Playback.voicePlaying || recorder != null) Modifier.keepScreenOn() else Modifier,
        topBar = {
            TopAppBar(
                navigationIcon = {
                    IconButton(onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
                },
                title = {
                    Row(
                        Modifier.clip(RoundedCornerShape(12.dp))
                            .clickable(enabled = current != null, onClickLabel = "see its details", onClick = onDetails)
                            .fillMaxWidth()
                            .padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Avatar(current?.title ?: "", 40.dp, rememberPicture(tether, current?.let(::pictureId)))
                        Column(Modifier.padding(start = 12.dp)) {
                            Text(
                                current?.title ?: "",
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            val under = when {
                                typing.isNotEmpty() -> typingText(typing, group)
                                current?.state == ConversationState.LEFT -> null
                                group -> "${current!!.members.size + 1} people"
                                else -> null
                            }
                            under?.let {
                                Text(
                                    it,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = if (typing.isEmpty()) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.primary,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                },
                actions = {
                    if (current?.state == ConversationState.ACTIVE) {
                        IconButton({ onCall(false) }) { Icon(Icons.Default.Call, "Call") }
                        IconButton({ onCall(true) }) { Icon(Icons.Default.Videocam, "Video Call") }
                    }
                },
            )
        },
        bottomBar = {
            when (current?.state) {
                ConversationState.REQUEST -> RequestBar(tether, current, client, onAccepted = {
                    scope.launch { conversation = withContext(Dispatchers.IO) { client.conversation(conversationId) } }
                }, onDeclined = onBack)
                ConversationState.LEFT -> LeftBar(current, client, onDeleted = onBack)
                else -> Composer(
                    client = client,
                    field = field,
                    error = picks.error ?: error,
                    picks = picks,
                    onLook = { looking = it },
                    enabled = current != null,
                    to = current?.title,
                    people = if (group) current!!.members else emptyList(),
                    pictureOf = { rememberPicture(tether, it) },
                    replyingTo = replyingTo,
                    replies = replies,
                    onCancelReply = { replyingTo = null },
                    onEditLast = {
                        messages.firstOrNull { editable(it) }?.let { editing = it; replyingTo = null }
                    },
                    recorder = recorder,
                    onRecord = {
                        val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
                            PackageManager.PERMISSION_GRANTED
                        if (granted) startRecording() else askMicrophone.launch(Manifest.permission.RECORD_AUDIO)
                    },
                    onCancelRecording = { recorder?.cancel(); recorder = null },
                    onSendRecording = {
                        val finished = recorder
                        recorder = null
                        scope.launch {
                            val recording = withContext(Dispatchers.IO) { finished?.finish() }
                            if (recording == null) {
                                error = "Too short to send."
                                return@launch
                            }
                            val reply = answered()
                            keepDraft()
                            try {
                                client.sendVoice(conversationId, recording.first, finished!!.mime, recording.second.toULong(), reply)
                            } catch (failure: Exception) {
                                error = failure.message
                            }
                        }
                    },
                    onCamera = {
                        if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                            openCamera()
                        } else {
                            askCamera.launch(Manifest.permission.CAMERA)
                        }
                    },
                    onMedia = { pickMedia.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
                    onFile = { pickFile.launch("*/*") },
                    onSend = {
                        val text = field.text.trim().toString()
                        if (picks.ready.isNotEmpty()) {
                            // What's written goes with them, as their caption.
                            val picked = picks.take()
                            field.clearText()
                            val reply = answered()
                            keepDraft()
                            sendOutgoing(picked, text, reply)
                        } else if (text.isNotEmpty()) {
                            field.clearText()
                            val reply = answered()
                            keepDraft()
                            scope.launch {
                                try {
                                    client.sendReply(conversationId, text, reply)
                                } catch (failure: Exception) {
                                    // It's in the chat as "Not sent", to try again there.
                                    error = failure.message
                                }
                            }
                        }
                    },
                )
            }
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
        OfflineBar(tether)
        current?.warning?.let { warning ->
            Surface(color = MaterialTheme.colorScheme.errorContainer, modifier = Modifier.fillMaxWidth()) {
                Text(warning, Modifier.padding(12.dp), color = MaterialTheme.colorScheme.onErrorContainer)
            }
        }
        Box(Modifier.fillMaxWidth().weight(1f)) {
        LazyColumn(
            Modifier.fillMaxSize(),
            state = list,
            reverseLayout = true,
            contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 4.dp, vertical = 12.dp),
        ) {
            // Newest first: the one before a message is the next one in the list.
            val newestMine = messages.firstOrNull { it.outgoing }?.id
            itemsIndexed(messages, key = { _, message -> message.id }) { index, message ->
                val album = albums[message.id]
                // Shown with the first of its album.
                if (album != null && album.isEmpty()) return@itemsIndexed
                // And of several deleted in a row, one says so for all.
                val deleted = gone[message.id]
                if (deleted == 0) return@itemsIndexed
                val previous = messages.getOrNull(index + 1)
                val new = newFrom != null && (message.id == newFrom || album?.any { it.id == newFrom } == true)
                // Over the oldest one only once there's nothing before it to load.
                val day = if (previous == null) messages.size < limit.toInt() else !sameDay(previous.sentAt, message.sentAt)
                val continues = previous != null && !new &&
                    previous.senderUserId == message.senderUserId &&
                    previous.body !is MessageBody.Notice &&
                    message.sentAt - previous.sentAt < RUN_GAP_MS &&
                    sameDay(previous.sentAt, message.sentAt)
                // What comes while you're here fades in; the rest is just there.
                Column(Modifier.animateItem(fadeInSpec = if (message.sentAt > cameIn) spring(stiffness = Spring.StiffnessMediumLow) else null)) {
                if (day || new) ChatDivider(if (day) dayName(context, message.sentAt) else null, new)
                MessageItem(
                    client, message, group,
                    album = album,
                    deleted = deleted ?: 1,
                    modifier = Modifier,
                    heading = !continues,
                    showSeen = message.id == newestMine || album?.any { it.id == newestMine } == true,
                    picture = rememberPicture(tether, message.senderUserId.takeIf { !continues }),
                    pictureOf = { rememberPicture(tether, it) },
                    onJoin = onJoin,
                    inCall = inCall,
                    canAnswer = current?.state == ConversationState.ACTIVE,
                    highlighted = highlighted == message.id,
                    onShowQuote = { id -> scope.launch { show(id) } },
                    onCallBack = onCall,
                    onForward = onForward,
                    onSave = save,
                    onShare = ::share,
                    onReact = { emoji ->
                        scope.launch {
                            runCatching { client.react(conversationId, message.id, emoji) }
                                .onFailure { error = it.message }
                        }
                    },
                    onReply = {
                        if (editing != null) stopEditing()
                        replyingTo = message
                        replies++
                    },
                    editing = editing?.id == message.id,
                    onEdit = {
                        replyingTo = null
                        editing = message
                    },
                    onSaveEdit = { saveEdit(message, it) },
                    onCancelEdit = ::stopEditing,
                    onDelete = { deleting = album ?: listOf(message) },
                    onResend = { ids ->
                        tether.finishing {
                            ids.forEach { id ->
                                runCatching { client.resend(conversationId, id) }.onFailure { error = it.message }
                            }
                        }
                    },
                    onDiscard = { ids ->
                        tether.finishing {
                            ids.forEach { id ->
                                runCatching { client.deleteMessage(conversationId, id) }.onFailure { error = it.message }
                            }
                        }
                    },
                )
                }
            }
        }
        if (loadedOnce && messages.isEmpty() && current?.state == ConversationState.ACTIVE) {
            Column(Modifier.align(Alignment.Center).padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Avatar(current.title, 80.dp, rememberPicture(tether, pictureId(current)))
                Text(current.title, Modifier.padding(top = 12.dp), style = MaterialTheme.typography.titleLarge)
                Text(
                    "Say hello. Only the people in this chat can read it.",
                    Modifier.padding(top = 4.dp),
                    textAlign = TextAlign.Center,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        ScrolledDay(list, away, Modifier.align(Alignment.TopCenter)) { index -> messages.getOrNull(index)?.sentAt }
        val missed = if (away) messages.takeWhile { it.id != lastSeen }.count { !it.outgoing } else 0
        // Not the column's own version, which this is inside too.
        androidx.compose.animation.AnimatedVisibility(
            away,
            Modifier.align(Alignment.BottomEnd).padding(16.dp),
            enter = fadeIn() + scaleIn(),
            exit = fadeOut() + scaleOut(),
        ) {
            BadgedBox({
                if (missed > 0) {
                    Badge(containerColor = MaterialTheme.colorScheme.primary, contentColor = MaterialTheme.colorScheme.onPrimary) {
                        Text(if (missed > 99) "99+" else missed.toString())
                    }
                }
            }) {
                SmallFloatingActionButton(
                    onClick = {
                        scope.launch {
                            // From far up, most of the way at once.
                            if (list.firstVisibleItemIndex > 30) list.scrollToItem(15)
                            list.animateScrollToItem(0)
                        }
                    },
                    containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    contentColor = MaterialTheme.colorScheme.onSurface,
                ) { Icon(Icons.Default.KeyboardArrowDown, "Go to the Newest Message") }
            }
        }
        }
        }
    }
    }
}

private fun typingText(typing: List<String>, group: Boolean): String = when {
    !group -> "typing…"
    typing.size == 1 -> "${typing[0]} is typing…"
    typing.size == 2 -> "${typing[0]} and ${typing[1]} are typing…"
    else -> "Several people are typing…"
}

/** The day of what's at the top, while scrolling through what's further up. */
@Composable
private fun ScrolledDay(list: LazyListState, away: Boolean, modifier: Modifier, sentAt: (Int) -> Long?) {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(list.isScrollInProgress && away) {
        if (list.isScrollInProgress && away) {
            shown = true
        } else {
            delay(900)
            shown = false
        }
    }
    val context = LocalContext.current
    val at by rememberUpdatedState(sentAt)
    val day by remember { derivedStateOf { list.layoutInfo.visibleItemsInfo.lastOrNull()?.let { at(it.index) }?.let { dayName(context, it) } } }
    // Not the column's own version, which this is inside too.
    androidx.compose.animation.AnimatedVisibility(shown && day != null, modifier.padding(top = 8.dp), enter = fadeIn(), exit = fadeOut()) {
        Surface(shape = CircleShape, color = MaterialTheme.colorScheme.surfaceContainerHigh, shadowElevation = 2.dp) {
            Text(day.orEmpty(), Modifier.padding(horizontal = 14.dp, vertical = 6.dp), style = MaterialTheme.typography.labelMedium)
        }
    }
}

/** The day over its first message, and the line over what's new. */
@Composable
private fun ChatDivider(day: String?, new: Boolean) {
    val color = if (new) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
    val line = if (new) color else MaterialTheme.colorScheme.outlineVariant
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        HorizontalDivider(Modifier.weight(1f), color = line)
        Text(listOfNotNull(day, "New".takeIf { new }).joinToString(" · "), style = MaterialTheme.typography.labelMedium, color = color)
        HorizontalDivider(Modifier.weight(1f), color = line)
    }
}

/** Drag a message to the right to answer it. */
@Composable
private fun SwipeToReply(enabled: Boolean, onReply: () -> Unit, content: @Composable () -> Unit) {
    if (!enabled) return content()
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val far = with(LocalDensity.current) { 56.dp.toPx() }
    val moved = remember { Animatable(0f) }
    var ready by remember { mutableStateOf(false) }
    val drag = rememberDraggableState { delta ->
        // Harder to pull the further it goes.
        val next = (moved.value + delta * (1f - moved.value / (far * 2f))).coerceIn(0f, far * 1.5f)
        val now = next >= far
        if (now && !ready) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
        ready = now
        scope.launch { moved.snapTo(next) }
    }
    Box(
        Modifier.draggable(
            drag, Orientation.Horizontal,
            onDragStopped = {
                if (ready) onReply()
                ready = false
                scope.launch { moved.animateTo(0f) }
            },
        ),
    ) {
        Icon(
            Icons.AutoMirrored.Filled.Reply, null,
            Modifier.align(Alignment.CenterStart).padding(start = 16.dp).graphicsLayer {
                val part = (moved.value / far).coerceIn(0f, 1f)
                alpha = part
                scaleX = 0.6f + 0.4f * part
                scaleY = scaleX
            },
            tint = if (ready) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Box(Modifier.graphicsLayer { translationX = moved.value }) { content() }
    }
}

/** A tap reacts; the last one opens every emoji. */
@Composable
private fun QuickReactions(mine: String?, onMore: () -> Unit, onPick: (String) -> Unit) {
    // Yours is among them even when it's another, to take it back.
    val shown = QUICK_REACTIONS.let { if (mine == null || mine in it) it else listOf(mine) + it.dropLast(1) }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val room = Modifier.size(46.dp).clip(CircleShape)
        shown.forEach { emoji ->
            Box(
                room.background(if (emoji == mine) MaterialTheme.colorScheme.primaryContainer else Color.Transparent)
                    .clickable(onClickLabel = if (emoji == mine) "take it back" else "react with it", role = Role.Button) { onPick(emoji) },
                contentAlignment = Alignment.Center,
            ) { Text(emoji, fontSize = 28.sp) }
        }
        Box(
            room.background(MaterialTheme.colorScheme.surfaceContainerHighest).clickable(role = Role.Button, onClick = onMore),
            contentAlignment = Alignment.Center,
        ) { Icon(Icons.Default.Add, "More Reactions") }
    }
}

/** The same as on iPhones. */
private val QUICK_REACTIONS = listOf("👍", "❤️", "😂", "😮", "😢", "🙏")

/**
 * Every emoji, to react with: an app can't open the keyboard at its emoji.
 * (In the message box, the keyboard's own do.)
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun EmojiPicker(onDismiss: () -> Unit, onPick: (String) -> Unit) {
    if (LocalCovered.current) return
    // Its colours come from the theme: follow the phone's light or dark mode.
    val theme = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q -> android.R.style.Theme_DeviceDefault_DayNight
        isSystemInDarkTheme() -> android.R.style.Theme_DeviceDefault
        else -> android.R.style.Theme_DeviceDefault_Light
    }
    ModalBottomSheet(onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        AndroidView(
            factory = { context ->
                // Its headings are a fixed height, and large text was cut in half.
                val sized = context.createConfigurationContext(
                    Configuration(context.resources.configuration).apply { fontScale = minOf(fontScale, 1f) },
                )
                val picker = EmojiPickerView(ContextThemeWrapper(sized, theme))
                picker.setOnEmojiPickedListener { onPick(it.emoji) }
                KeepsSwipes(context).apply { addView(picker) }
            },
            modifier = Modifier.fillMaxWidth().height(440.dp).padding(horizontal = 12.dp),
        )
    }
}

/** What's in it scrolls, rather than the sheet it's on moving. (The sheet's handle still does.) */
private class KeepsSwipes(context: Context) : FrameLayout(context) {
    override fun onInterceptTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) parent?.requestDisallowInterceptTouchEvent(true)
        return false
    }
}

/** How many of the pictures of who's seen a message, before the rest are just counted. */
private const val SEEN_SHOWN = 8

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MessageItem(
    client: TetherClient,
    message: Message,
    group: Boolean,
    /** Everything sent together with it, when this one shows them all. */
    album: List<Message>?,
    /** How many deleted in a row it stands for, when it was. */
    deleted: Int,
    modifier: Modifier,
    /** The first of a run of messages from one person: show their name and the time. */
    heading: Boolean,
    /** Your newest message: say whether it's been seen. */
    showSeen: Boolean,
    /** The sender's picture, shown beside the first of a run. */
    picture: ImageBitmap?,
    /** Anyone's picture, for who's seen it. */
    pictureOf: @Composable (String) -> ImageBitmap?,
    onJoin: (String, Boolean) -> Unit,
    /** The call you're on, if any. */
    inCall: String?,
    canAnswer: Boolean,
    highlighted: Boolean,
    onShowQuote: (String) -> Unit,
    onCallBack: (Boolean) -> Unit,
    onForward: (List<String>) -> Unit,
    onSave: (List<Attachment>) -> Unit,
    onShare: (List<Attachment>) -> Unit,
    onReact: (String?) -> Unit,
    onReply: () -> Unit,
    /** Being changed, where it is: its text is a box. */
    editing: Boolean,
    onEdit: () -> Unit,
    onSaveEdit: (String) -> Unit,
    onCancelEdit: () -> Unit,
    onDelete: () -> Unit,
    onResend: (List<String>) -> Unit,
    onDiscard: (List<String>) -> Unit,
) {
    val body = message.body
    // Of everything shown here, what's on its way, and what wasn't sent.
    val shown = album ?: listOf(message)
    // Whoever has seen this one has seen all of them.
    val latest = shown.maxBy { it.receivedAt }
    val sending = shown.filter { it.status == MessageStatus.SENDING }
    val unsent = shown.filter {
        it.status == MessageStatus.FAILED && (it.body is MessageBody.Text || it.body is MessageBody.Attachment)
    }.map { it.id }
    if (body is MessageBody.Notice) {
        Text(
            body.text,
            modifier.fillMaxWidth().padding(vertical = 8.dp),
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        return
    }
    val outgoing = message.outgoing
    val answerable = canAnswer && message.status != MessageStatus.FAILED &&
        (body is MessageBody.Text || body is MessageBody.Attachment)
    val mine = message.reactions.firstOrNull { it.mine }?.emoji
    var menu by remember { mutableStateOf(false) }
    var picker by remember { mutableStateOf(false) }
    var selecting by remember { mutableStateOf(false) }
    /** Tapped: when it was sent, which only the first of a run says otherwise. */
    var timed by remember { mutableStateOf(false) }
    val context = LocalContext.current
    /** The files in it, of the whole album. */
    val files = shown.mapNotNull { (it.body as? MessageBody.Attachment)?.attachment }
    val clipboard = LocalClipboardManager.current
    val haptics = LocalHapticFeedback.current
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    val name = message.senderUsername.ifEmpty { if (outgoing) "You" else "Someone" }
    Box(modifier.fillMaxWidth().padding(top = if (heading) 12.dp else 0.dp)) {
        SwipeToReply(answerable && !editing, onReply) {
        Row(
            Modifier
                .fillMaxWidth()
                .background(
                    if (highlighted) MaterialTheme.colorScheme.primary.copy(alpha = 0.18f) else Color.Transparent,
                    RoundedCornerShape(8.dp),
                )
                .combinedClickable(
                    interactionSource = null,
                    indication = null,
                    onClickLabel = "show the time",
                    onClick = { timed = !timed && !heading },
                    onLongClickLabel = "open its menu",
                    onLongClick = { haptics.performHapticFeedback(HapticFeedbackType.LongPress); menu = true },
                )
                .padding(horizontal = 12.dp, vertical = 2.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            // Screen readers say whose it is each time.
            if (heading) Avatar(name, 36.dp, picture) else Spacer(Modifier.size(36.dp, 1.dp).semantics { contentDescription = name })
            Column(Modifier.weight(1f)) {
            if (heading) {
                Row(verticalAlignment = Alignment.Bottom) {
                    Text(
                        name,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = if (outgoing) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                    )
                    Text(
                        clockTime(message.sentAt),
                        Modifier.padding(start = 8.dp, bottom = 1.dp),
                        style = MaterialTheme.typography.labelSmall,
                        color = dim,
                    )
                }
            }
            message.reply?.let { quote ->
                Row(
                    Modifier
                        .padding(top = 2.dp, bottom = 4.dp)
                        .clickable { onShowQuote(quote.messageId) }
                        .semantics { contentDescription = "Show the message" }
                        .height(IntrinsicSize.Min),
                ) {
                    Box(Modifier.width(3.dp).fillMaxHeight().background(MaterialTheme.colorScheme.primary.copy(alpha = 0.6f), CircleShape))
                    Spacer(Modifier.width(8.dp))
                    quote.picture?.let { QuotedPicture(client, it) }
                    Column(Modifier.align(Alignment.CenterVertically)) {
                        if (quote.senderUsername.isNotEmpty()) {
                            Text(quote.senderUsername, style = MaterialTheme.typography.labelMedium, color = dim)
                        }
                        Text(quote.preview, style = MaterialTheme.typography.bodySmall, color = dim, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            when (body) {
                is MessageBody.Text if editing -> EditBox(body.text, onSaveEdit, onCancelEdit)
                is MessageBody.Text -> {
                    FormattedText(body.text)
                    message.link?.let { LinkCard(client, it) }
                }
                is MessageBody.Attachment if album != null -> AlbumView(client, album, onSave, onMenu = { menu = true })
                is MessageBody.Attachment ->
                    if (body.attachment.voice) {
                        VoiceMessage(client, body.attachment)
                    } else {
                        AttachmentView(client, message, body.attachment, onSave = { onSave(files) }, onMenu = { menu = true })
                    }
                is MessageBody.Call -> Card(onLongClick = { menu = true }) {
                    val tint = when {
                        body.missed -> MaterialTheme.colorScheme.error
                        body.ended -> dim
                        else -> MaterialTheme.colorScheme.primary
                    }
                    Icon(
                        when {
                            body.missed -> Icons.AutoMirrored.Filled.CallMissed
                            body.video -> Icons.Default.Videocam
                            else -> Icons.Default.Call
                        },
                        null,
                        tint = tint,
                    )
                    Text(body.text, Modifier.weight(1f, fill = false))
                    if (!body.ended) Button({ onJoin(body.callId, body.video) }) { Text(if (body.callId == inCall) "Return" else "Join") }
                    else if (body.missed && canAnswer) TextButton({ onCallBack(body.video) }) { Text("Call Back") }
                }
                is MessageBody.Deleted ->
                    Text(if (deleted > 1) "$deleted messages deleted" else "Message deleted", color = dim, fontStyle = FontStyle.Italic)
                is MessageBody.Notice -> Unit
            }
            // Sending usually takes a moment; only say so when it takes longer.
            var slow by remember { mutableStateOf(false) }
            LaunchedEffect(sending.isEmpty()) {
                slow = false
                if (sending.isNotEmpty()) {
                    delay(1500)
                    slow = true
                }
            }
            // Only when there's something to say.
            val notes = listOfNotNull(
                clockTime(message.sentAt).takeIf { timed && !heading },
                "Edited".takeIf { message.edited },
                when {
                    sending.isNotEmpty() -> {
                        // How far the files are, if they take a while.
                        val gone = shown.sumOf { if (it in sending) it.uploaded?.toInt() ?: 0 else 100 } / shown.size
                        if (!slow) null else if (gone > 0) "Sending… $gone%" else "Sending…"
                    }
                    message.status == MessageStatus.FAILED -> "Not sent"
                    unsent.isNotEmpty() -> "Some not sent"
                    // A group shows who instead, with their pictures.
                    showSeen && latest.seenBy > 0u && !group -> "Seen"
                    else -> null
                },
            )
            // Still there to fade out once there's nothing to say.
            var said by remember { mutableStateOf("") }
            if (notes.isNotEmpty()) said = notes.joinToString(" · ")
            AnimatedVisibility(notes.isNotEmpty(), enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        said,
                        style = MaterialTheme.typography.labelSmall,
                        color = if (message.status == MessageStatus.FAILED || unsent.isNotEmpty()) MaterialTheme.colorScheme.error else dim,
                    )
                    if (unsent.isNotEmpty() && canAnswer) {
                        Text(
                            "Try Again",
                            Modifier
                                .clip(MaterialTheme.shapes.small)
                                .clickable(role = Role.Button) { onResend(unsent) }
                                .padding(horizontal = 12.dp, vertical = 10.dp),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.primary,
                        )
                    }
                }
            }
            // In a group, who has read your newest message, as little pictures.
            val seen = if (showSeen && group && latest.status == MessageStatus.SENT) latest.readers else emptyList()
            AnimatedVisibility(seen.isNotEmpty(), enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
                val names = seen.joinToString(", ") { it.username }
                Row(
                    Modifier.padding(top = 2.dp).semantics(mergeDescendants = true) { contentDescription = "Seen by $names" },
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    seen.take(SEEN_SHOWN).forEach { reader -> Avatar(reader.username, 16.dp, pictureOf(reader.userId)) }
                    if (seen.size > SEEN_SHOWN) {
                        Text("+${seen.size - SEEN_SHOWN}", style = MaterialTheme.typography.labelSmall, color = dim)
                    }
                }
            }
            if (message.reactions.isNotEmpty()) {
                FlowRow(
                    Modifier.padding(vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    message.reactions.forEach { reaction ->
                        Surface(
                            shape = CircleShape,
                            color = if (reaction.mine) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
                            border = if (reaction.mine) BorderStroke(1.dp, MaterialTheme.colorScheme.primary) else null,
                        ) {
                            Text(
                                if (reaction.count > 1u) "${reaction.emoji} ${reaction.count}" else reaction.emoji,
                                Modifier
                                    // Held, the message's menu says who.
                                    .combinedClickable(
                                        role = Role.Button,
                                        onClickLabel = if (reaction.mine) "take yours back" else "react the same",
                                        onLongClickLabel = "open the message's menu",
                                        onLongClick = { haptics.performHapticFeedback(HapticFeedbackType.LongPress); menu = true },
                                    ) { if (canAnswer) onReact(if (reaction.mine) null else reaction.emoji) }
                                    .semantics { contentDescription = "${reaction.emoji} from ${reaction.names.joinToString(", ")}" }
                                    .padding(horizontal = 10.dp, vertical = 4.dp),
                            )
                        }
                    }
                }
            }
            }
        }
        }
        if (menu) {
            BottomSheet({ menu = false }) { close ->
                if (answerable) {
                    // Choosing your current reaction again takes it back.
                    QuickReactions(mine, onMore = { close { picker = true } }) { emoji ->
                        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                        close { onReact(if (mine == emoji) null else emoji) }
                    }
                }
                val seen = when {
                    !outgoing || message.status != MessageStatus.SENT || !answerable -> null
                    latest.seenBy == 0u -> "Sent"
                    group -> "Seen by ${latest.readers.joinToString(", ") { it.username }}"
                    else -> "Seen"
                }
                Text(
                    listOfNotNull(DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(message.sentAt)), seen)
                        .joinToString(" · "),
                    Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                    style = MaterialTheme.typography.labelMedium,
                    color = dim,
                )
                // With one person, whose it is shows already.
                if (group && message.reactions.isNotEmpty()) {
                    FlowRow(
                        Modifier.padding(start = 24.dp, end = 24.dp, bottom = 8.dp),
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        message.reactions.forEach {
                            Text("${it.emoji} ${it.names.joinToString(", ")}", style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                }
                if (unsent.isNotEmpty()) {
                    if (canAnswer) SheetRow("Try Again", Icons.Default.Refresh) { close { onResend(unsent) } }
                    SheetRow("Delete", Icons.Outlined.DeleteOutline, MaterialTheme.colorScheme.error) { close { onDiscard(unsent) } }
                }
                if (answerable) {
                    SheetRow("Reply", Icons.AutoMirrored.Filled.Reply) { close(onReply) }
                    if (files.none { it.voice }) {
                        SheetRow("Forward…", Icons.AutoMirrored.Outlined.Forward) { close { onForward(shown.map { it.id }) } }
                    }
                }
                // What a picture or file has written with it can be copied too.
                val words = (body as? MessageBody.Text)?.text ?: files.mapNotNull { it.caption }.joinToString("\n").ifEmpty { null }
                if (words != null) {
                    SheetRow("Copy Text", Icons.Default.ContentCopy) { close { clipboard.setText(AnnotatedString(words)) } }
                    if (body is MessageBody.Text) SheetRow("Select Text", Icons.Default.TextFields) { close { selecting = true } }
                }
                if (files.isNotEmpty() && files.none { it.voice }) {
                    SheetRow(if (files.size > 1) "Save All ${files.size}" else "Save", Icons.Outlined.FileDownload) { close { onSave(files) } }
                    SheetRow("Share…", Icons.Outlined.Share) { close { onShare(files) } }
                }
                if (answerable && outgoing) {
                    if (editable(message)) SheetRow("Edit", Icons.Outlined.Edit) { close(onEdit) }
                    SheetRow("Delete", Icons.Outlined.DeleteOutline, MaterialTheme.colorScheme.error) { close(onDelete) }
                }
            }
        }
        if (picker) {
            // Choosing your current reaction again takes it back.
            EmojiPicker({ picker = false }) { picker = false; onReact(if (mine == it) null else it) }
        }
        if (selecting && body is MessageBody.Text) {
            // Press and hold a word here to start selecting; drag the handles for more.
            AlertDialog(
                onDismissRequest = { selecting = false },
                title = { Text("Select Text") },
                text = {
                    SelectionContainer(Modifier.verticalScroll(rememberScrollState())) {
                        Text(body.text, style = MaterialTheme.typography.bodyLarge)
                    }
                },
                dismissButton = {
                    TextButton({ selecting = false; clipboard.setText(AnnotatedString(body.text)) }) { Text("Copy All") }
                },
                confirmButton = { TextButton({ selecting = false }) { Text("Done") } },
            )
        }
    }
}

/**
 * Pictures, videos and files sent together, by message: the first of each
 * album in the list gets the whole album in order, the rest an empty list
 * (they're shown with the first). Alone ones aren't in it.
 */
private fun albumsOf(messages: List<Message>): Map<String, List<Message>> {
    fun albumOf(message: Message) = (message.body as? MessageBody.Attachment)?.attachment
        ?.takeIf { !it.voice }?.album?.let { message.senderUserId to it.id }
    val found = mutableMapOf<String, List<Message>>()
    // The list is newest first; the album shows where its oldest one is.
    messages.filter { albumOf(it) != null }.groupBy(::albumOf).values.filter { it.size > 1 }.forEach { members ->
        val ordered = members.sortedBy { (it.body as MessageBody.Attachment).attachment.album!!.index }
        val first = members.last()
        members.forEach { found[it.id] = if (it.id == first.id) ordered else emptyList() }
    }
    return found
}

/**
 * Of messages deleted right after another by the same person: the first of
 * them, with how many there are, and the rest with 0.
 */
private fun deletedRuns(messages: List<Message>, newFrom: String?): Map<String, Int> {
    val found = mutableMapOf<String, Int>()
    val run = mutableListOf<Message>()
    fun close() {
        run.forEach { found[it.id] = 0 }
        run.lastOrNull()?.let { found[it.id] = run.size }
        run.clear()
    }
    // Newest first.
    for (message in messages) {
        if (message.body !is MessageBody.Deleted) {
            close()
            continue
        }
        if (run.isNotEmpty() && (run.last().senderUserId != message.senderUserId || !sameDay(run.last().sentAt, message.sentAt))) close()
        run += message
        // The line over what's new stays where it is.
        if (message.id == newFrom) close()
    }
    close()
    return found
}

/** Pictures sent together, one at a time: swipe sideways for the next. Other files are listed under them. */
@Composable
private fun AlbumView(client: TetherClient, members: List<Message>, onSave: (List<Attachment>) -> Unit, onMenu: () -> Unit) {
    val all = members.mapNotNull { message -> (message.body as? MessageBody.Attachment)?.attachment?.let { message to it } }
    val (pictures, others) = all.partition { (_, attachment) -> attachment.viewable }
    val open = LocalViewer.current
    val pager = rememberPagerState { pictures.size }
    val room = remember(pictures) { albumPage(pictures.map { it.second }) }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (pictures.isNotEmpty()) {
            Box(Modifier.clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceContainerHigh)) {
                HorizontalPager(pager, Modifier.size(room), pageSpacing = 8.dp) { page ->
                    val (message, shown) = pictures[page]
                    val look = { open(Sight(shown, message)) }
                    if (shown.mime.startsWith("video/")) {
                        VideoMessage(client, shown, look, onMenu, page = room)
                    } else {
                        Picture(client, shown, look, onLongPress = onMenu, page = room)
                    }
                }
                if (pictures.size > 1) {
                    Text(
                        "${pager.currentPage + 1}/${pictures.size}",
                        Modifier.align(Alignment.TopEnd).padding(8.dp)
                            .background(Color.Black.copy(alpha = 0.6f), CircleShape).padding(horizontal = 8.dp, vertical = 2.dp),
                        color = Color.White,
                        style = MaterialTheme.typography.labelSmall,
                    )
                }
            }
        }
        if (pictures.size > 1) {
            Row(Modifier.width(room.width), horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally)) {
                repeat(pictures.size) { page ->
                    val color = if (page == pager.currentPage) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant
                    Box(Modifier.size(6.dp).background(color, CircleShape))
                }
            }
        }
        others.forEach { (message, attachment) ->
            AttachmentView(client, message, attachment.copy(caption = null), onSave = { onSave(listOf(attachment)) }, onMenu = onMenu)
        }
        all.mapNotNull { it.second.caption }.forEach { FormattedText(it) }
    }
}

/** A run of messages from one person continues while they're this close together. */
private const val RUN_GAP_MS = 5 * 60 * 1000L

/** Messages loaded at a time. */
private const val PAGE = 300u

/** Opening a chat, at most this many are loaded to show where you left off. */
private const val MOST_UNREAD = 2000u

/** At most this many photos and videos in one go. */
private const val MAX_PICKED = 20

private fun sameDay(a: Long, b: Long): Boolean {
    fun day(milliseconds: Long) = Calendar.getInstance().apply { timeInMillis = milliseconds }
        .let { it.get(Calendar.YEAR) * 1000 + it.get(Calendar.DAY_OF_YEAR) }
    return day(a) == day(b)
}

@Composable
private fun AttachmentView(client: TetherClient, message: Message, attachment: Attachment, onSave: () -> Unit, onMenu: () -> Unit) {
    val open = LocalViewer.current
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var opening by remember { mutableStateOf(false) }
    val card = @Composable {
        FileCard(
            client,
            attachment,
            onOpen = {
                // A big one takes a while to get here: not twice.
                if (!opening) scope.launch {
                    opening = true
                    try { openFile(context, client, attachment) } finally { opening = false }
                }
            },
            onSave,
            onMenu,
        )
    }
    if (attachment.viewable && attachment.mime.startsWith("video/")) {
        VideoMessage(client, attachment, { open(Sight(attachment, message)) }, onMenu)
    } else if (attachment.viewable) {
        Picture(client, attachment, { open(Sight(attachment, message)) }, onMenu) { card() }
    } else if (attachment.mime.startsWith("audio/")) {
        Text(attachment.name, style = MaterialTheme.typography.bodySmall)
        VoiceMessage(client, attachment)
    } else {
        card()
    }
    attachment.caption?.let { Box(Modifier.padding(top = 4.dp)) { FormattedText(it) } }
}

/** What's in a message that isn't text: a call, a file. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Card(onClick: (() -> Unit)? = null, label: String? = null, onLongClick: () -> Unit, content: @Composable RowScope.() -> Unit) {
    Surface(
        Modifier.padding(vertical = 2.dp).widthIn(max = 320.dp).clip(RoundedCornerShape(12.dp))
            .then(if (onClick != null) Modifier.combinedClickable(onClickLabel = label, onLongClickLabel = "open its menu", onLongClick = onLongClick, onClick = onClick) else Modifier),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Row(
            Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            content = content,
        )
    }
}

/** A file: a tap opens it, the arrow saves it. */
@Composable
private fun FileCard(client: TetherClient, attachment: Attachment, onOpen: () -> Unit, onSave: () -> Unit, onMenu: () -> Unit) {
    // How many percent are here, from when it's asked for.
    var asked by remember { mutableIntStateOf(0) }
    var here by remember { mutableStateOf<UByte?>(null) }
    LaunchedEffect(asked) {
        if (asked == 0) return@LaunchedEffect
        delay(600)
        do {
            here = client.downloaded(attachment)
            delay(200)
        } while (here != null)
    }
    Card({ asked++; onOpen() }, "open it", onMenu) {
        Icon(Icons.AutoMirrored.Outlined.InsertDriveFile, null, tint = MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f, fill = false)) {
            Text(attachment.name, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            Text(
                here?.let { "$it% of ${size(attachment.size)}" } ?: size(attachment.size),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        IconButton({ asked++; onSave() }, Modifier.size(40.dp)) {
            Icon(Icons.Outlined.FileDownload, "Save", tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

internal fun size(bytes: ULong): String = when {
    bytes >= 1_000_000u -> "%.1f MB".format(bytes.toDouble() / 1_000_000)
    bytes >= 1_000u -> "${bytes / 1_000u} KB"
    else -> "$bytes bytes"
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Composer(
    client: TetherClient,
    field: TextFieldState,
    error: String?,
    /** Pictures and files pasted, dropped here, or from the keyboard, as GIFs are, go there too. */
    picks: Picks,
    onLook: (Outgoing) -> Unit,
    enabled: Boolean,
    /** Who it goes to. */
    to: String?,
    /** Who can be mentioned. */
    people: List<Person>,
    pictureOf: @Composable (String) -> ImageBitmap?,
    replyingTo: Message?,
    /** Goes up when Reply is chosen: the cursor comes here. */
    replies: Int,
    onCancelReply: () -> Unit,
    /** Up on a keyboard, in an empty box: change your last message. */
    onEditLast: () -> Unit,
    /** Running while a voice message is recorded. */
    recorder: VoiceRecorder?,
    onRecord: () -> Unit,
    onCancelRecording: () -> Unit,
    onSendRecording: () -> Unit,
    onCamera: () -> Unit,
    onMedia: () -> Unit,
    onFile: () -> Unit,
    onSend: () -> Unit,
) {
    val focus = remember { FocusRequester() }
    val draft = field.text.toString()
    /** The microphone button is held down. Let go early, or slid up, it records by itself. */
    var held by remember { mutableStateOf(false) }
    var slid by remember { mutableFloatStateOf(0f) }
    val take by rememberUpdatedState(picks::add)
    val pasted = remember {
        ReceiveContentListener { content ->
            val files = mutableListOf<Uri>()
            val rest = content.consume { item -> item.uri?.takeIf { it.scheme == "content" }?.let(files::add) ?: false }
            take(files)
            rest
        }
    }
    LaunchedEffect(replies) {
        if (replies > 0) runCatching { focus.requestFocus() }
    }
    Column(Modifier.fillMaxWidth().besideTheEdges()) {
        replyingTo?.let { message ->
            Row(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 4.dp).height(IntrinsicSize.Min),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.width(3.dp).fillMaxHeight().padding(vertical = 4.dp).background(MaterialTheme.colorScheme.primary, CircleShape))
                Spacer(Modifier.width(10.dp))
                (message.body as? MessageBody.Attachment)?.attachment?.takeIf { it.mime.startsWith("image/") }
                    ?.let { QuotedPicture(client, it) }
                Column(Modifier.weight(1f)) {
                    Text(
                        "Replying to ${if (message.outgoing) "yourself" else message.senderUsername}",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    Text(
                        message.preview,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                IconButton(onCancelReply) { Icon(Icons.Default.Close, "Cancel Reply") }
            }
        }
        error?.let {
            Text(it, Modifier.padding(horizontal = 16.dp).semantics { liveRegion = LiveRegionMode.Polite }, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        }
        // "@" and the start of a name, right before the cursor: whom it could be.
        val typed = draft.take(field.selection.start)
        val mention = Regex("(?:^|\\s)@([A-Za-z0-9_.]*)$").find(typed)?.groupValues?.get(1)?.lowercase()
        val meant = if (mention == null || !field.selection.collapsed) emptyList()
        else people.filter { it.username.startsWith(mention) && it.username != mention }.take(5)
        if (meant.isNotEmpty() && mention != null) {
            Surface(
                Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
                shape = RoundedCornerShape(16.dp),
                color = MaterialTheme.colorScheme.surfaceContainerHigh,
            ) {
                Column(Modifier.padding(vertical = 4.dp)) {
                    meant.forEach { person ->
                        Row(
                            Modifier.fillMaxWidth().clickable(role = Role.Button) {
                                val before = typed.dropLast(mention.length) + person.username + " "
                                field.edit {
                                    replace(0, length, before + draft.drop(typed.length).trimStart())
                                    selection = TextRange(before.length)
                                }
                            }.padding(horizontal = 12.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Avatar(person.username, 32.dp, pictureOf(person.userId))
                            Text(person.username, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }
        }
        if (picks.any) PickedRow(picks, onLook)
        // The buttons stay at the bottom as the text grows.
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.Bottom) {
            if (recorder != null && !held) {
                RecordingBar(recorder, false, 0f, onCancelRecording, Modifier.weight(1f))
            } else Box(Modifier.weight(1f)) {
            // Under the recording it's still there: the keyboard would go with it, and the button from under the finger.
            Row(Modifier.alpha(if (recorder != null) 0f else 1f), verticalAlignment = Alignment.Bottom) {
            var attaching by remember { mutableStateOf(false) }
            IconButton({ attaching = true }, Modifier.padding(bottom = 4.dp), enabled = enabled) {
                Icon(Icons.Default.Add, "Send a File")
            }
            if (attaching) AttachSheet({ attaching = false }, onCamera, onMedia, onFile)
            TextField(
                state = field,
                placeholder = { Text(to?.let { "Message $it" } ?: "Message", maxLines = 1, overflow = TextOverflow.Ellipsis) },
                trailingIcon = if (draft.isEmpty()) {
                    { IconButton(onCamera, enabled = enabled) { Icon(Icons.Outlined.PhotoCamera, "Take Photo") } }
                } else {
                    null
                },
                enabled = enabled,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                lineLimits = TextFieldLineLimits.MultiLine(maxHeightInLines = 6),
                shape = RoundedCornerShape(24.dp),
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    unfocusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    disabledIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                ),
                modifier = Modifier.weight(1f).contentReceiver(pasted).focusRequester(focus).onPreviewKeyEvent { event ->
                    val up = event.type == KeyEventType.KeyDown && event.key == Key.DirectionUp &&
                        !event.isShiftPressed && !event.isCtrlPressed && !event.isAltPressed
                    if (up && draft.isEmpty()) {
                        onEditLast()
                        true
                    } else {
                        false
                    }
                },
            )
            }
            if (recorder != null) RecordingBar(recorder, true, slid, onCancelRecording, Modifier.matchParentSize())
            }
            val beside = Modifier.padding(start = 8.dp, bottom = 4.dp)
            if (held || recorder == null && draft.isBlank() && !picks.any) {
                RecordButton(recorder, held, enabled, onRecord, { held = it }, { slid = it }, onCancelRecording, onSendRecording, beside)
            } else if (recorder != null) {
                FilledIconButton(onSendRecording, beside.size(48.dp)) { Icon(Icons.AutoMirrored.Filled.Send, "Send") }
            } else {
                // Once everything that's meant to go is ready.
                FilledIconButton(onSend, beside.size(48.dp), enabled = enabled && picks.preparing.isEmpty()) {
                    Icon(Icons.AutoMirrored.Filled.Send, "Send")
                }
            }
        }
    }
}

/** Yours, text, and sent (or on its way). */
private fun editable(message: Message): Boolean =
    message.outgoing && message.body is MessageBody.Text && message.status != MessageStatus.FAILED

/**
 * Changing a message where it is. On a keyboard, Enter saves, Shift+Enter
 * starts a new line and Escape puts it back.
 */
@Composable
private fun EditBox(original: String, onSave: (String) -> Unit, onCancel: () -> Unit) {
    var field by remember { mutableStateOf(TextFieldValue(original, TextRange(original.length))) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        OutlinedTextField(
            value = field,
            onValueChange = { field = it },
            maxLines = 10,
            shape = RoundedCornerShape(16.dp),
            modifier = Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = "Edit Message" }.onPreviewKeyEvent { event ->
                if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                when {
                    event.key == Key.Enter && !event.isShiftPressed -> { onSave(field.text); true }
                    event.key == Key.Escape -> { onCancel(); true }
                    else -> false
                }
            },
        )
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
            TextButton(onCancel) { Text("Cancel") }
            Button({ onSave(field.text) }, Modifier.padding(start = 8.dp)) { Text("Save") }
        }
    }
}

/** Where the message box was, in a group you're out of. */
@Composable
private fun LeftBar(conversation: Conversation, client: TetherClient, onDeleted: () -> Unit) {
    var deleting by remember { mutableStateOf(false) }
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        Column(Modifier.fillMaxWidth().besideTheEdges().padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text("You're no longer in this group.", textAlign = TextAlign.Center)
            TextButton({ deleting = true }) { Text("Delete Chat", color = MaterialTheme.colorScheme.error) }
        }
    }
    if (deleting) DeleteChat(client, conversation, { deleting = false }, onDeleted)
}

/** Someone new: let them in or not. */
@Composable
private fun RequestBar(tether: Tether, conversation: Conversation, client: TetherClient, onAccepted: () -> Unit, onDeclined: () -> Unit) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val group = conversation.kind == ConversationKind.GROUP
    Surface(
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        shape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp),
    ) {
        Column(Modifier.fillMaxWidth().besideTheEdges().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Avatar(conversation.title, 64.dp, rememberPicture(tether, pictureId(conversation)))
            Text(
                if (group) "You were added to ${conversation.title}" else "${conversation.title} wants to message you",
                Modifier.padding(top = 12.dp),
                style = MaterialTheme.typography.titleMedium,
                textAlign = TextAlign.Center,
            )
            Text(
                if (group) "With ${conversation.members.joinToString(", ") { it.username }}. You can write here once you accept."
                else "You can write to each other once you accept. If you block them, they aren't told.",
                Modifier.padding(top = 4.dp),
                style = MaterialTheme.typography.bodyMedium,
                textAlign = TextAlign.Center,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Row(Modifier.padding(top = 16.dp).widthIn(max = 480.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedButton({
                    busy = true
                    error = null
                    scope.launch {
                        runCatching {
                            // Being added to a group says nothing about everyone in it.
                            if (group) {
                                client.leave(conversation.id)
                                client.forget(conversation.id)
                            } else {
                                conversation.members.forEach { client.block(it.userId) }
                            }
                        }.onSuccess { onDeclined() }.onFailure { error = it.message ?: "That didn't work." }
                        busy = false
                    }
                }, Modifier.weight(1f), enabled = !busy) { Text(if (group) "Leave" else "Block", color = MaterialTheme.colorScheme.error) }
                Button({
                    runCatching { client.acceptRequest(conversation.id) }
                        .onSuccess { onAccepted() }
                        .onFailure { error = it.message ?: "That didn't work." }
                }, Modifier.weight(1f), enabled = !busy) { Text("Accept") }
            }
            error?.let { Text(it, Modifier.padding(top = 12.dp), color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center) }
        }
    }
}
