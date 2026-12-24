package xyz.t3500000.tether.ui

import android.Manifest
import android.content.Context
import android.content.res.Configuration
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.view.ContextThemeWrapper
import android.view.MotionEvent
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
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
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Reply
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.automirrored.outlined.InsertDriveFile
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.CallEnd
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.TextFields
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.PhotoCamera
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
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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
import androidx.compose.ui.semantics.contentDescription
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
import java.text.DateFormat
import java.util.Calendar
import java.util.Date
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Photos
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Album
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.MessageStatus
import xyz.t3500000.tether.core.TetherClient

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Chat(
    tether: Tether,
    client: TetherClient,
    conversationId: String,
    onBack: () -> Unit,
    onOpen: (String) -> Unit,
    onCall: (Boolean) -> Unit,
    onJoin: (String, Boolean) -> Unit,
) {
    var conversation by remember { mutableStateOf<Conversation?>(null) }
    var messages by remember { mutableStateOf<List<Message>>(emptyList()) }
    /** How many messages to show: more load as you scroll up to the oldest. */
    var limit by remember(conversationId) { mutableStateOf(PAGE) }
    var draft by rememberSaveable(conversationId) { mutableStateOf(tether.drafts.value[conversationId] ?: "") }
    var error by remember { mutableStateOf<String?>(null) }
    var typing by remember { mutableStateOf<List<String>>(emptyList()) }
    var replyingTo by remember(conversationId) { mutableStateOf<Message?>(null) }
    /** The message being changed, where it is in the chat. */
    var editing by remember(conversationId) { mutableStateOf<Message?>(null) }
    var deleting by remember(conversationId) { mutableStateOf<Message?>(null) }
    var details by remember(conversationId) { mutableStateOf(false) }
    /** The first message you hadn't read when you came in: the line over it stays while you're here. */
    var newFrom by remember(conversationId) { mutableStateOf<String?>(null) }
    /** The newest message when you were last at the bottom: what came after it is counted on the way down. */
    var lastSeen by remember(conversationId) { mutableStateOf<String?>(null) }
    var recorder by remember { mutableStateOf<VoiceRecorder?>(null) }
    var recordedMs by remember { mutableStateOf(0L) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    /** Picked to send: shown above the box until sent, with what's written there as their caption. */
    var outgoing by remember(conversationId) { mutableStateOf<List<Outgoing>>(emptyList()) }
    /** Shown big, from the row of picked ones. */
    var looking by remember(conversationId) { mutableStateOf<Outgoing?>(null) }
    // Pictures or files from the gallery or the phone's files, waiting above the box.
    fun sendPicked(uris: List<Uri>) {
        if (uris.isEmpty()) return
        scope.launch {
            val picked = uris.mapNotNull { uri ->
                try {
                    withContext(Dispatchers.IO) {
                        val (name, bytes) = readPicked(context, uri)
                        val mime = context.contentResolver.getType(uri) ?: "application/octet-stream"
                        Outgoing(name, mime, bytes, previewOf(mime, bytes))
                    }
                } catch (failure: SecurityException) {
                    error = "The other app didn't let Tether read that file."
                    null
                } catch (failure: Exception) {
                    error = failure.message ?: "Couldn't read the file."
                    null
                }
            }
            outgoing = outgoing + picked
        }
    }
    // Shared from another app: here to look over and send.
    LaunchedEffect(conversationId) {
        val (chat, shared) = tether.sharing ?: return@LaunchedEffect
        if (chat != conversationId) return@LaunchedEffect
        tether.sharing = null
        if (shared.text.isNotBlank()) draft = listOf(draft, shared.text).filter { it.isNotBlank() }.joinToString("\n")
        sendPicked(shared.files)
    }
    // Sent encrypted, one after another in the order they were picked; the
    // caption goes with the last, right under them all.
    fun sendOutgoing(picked: List<Outgoing>, caption: String) {
        // Sent together, they're shown together.
        val albumId = UUID.randomUUID().toString()
        scope.launch {
            for ((at, file) in picked.withIndex()) {
                try {
                    val said = caption.takeIf { at == picked.lastIndex && it.isNotEmpty() }
                    val album = if (picked.size > 1) Album(albumId, at.toUInt(), picked.size.toUInt()) else null
                    client.sendAttachment(conversationId, file.bytes, file.mime, file.name, said, album)
                } catch (failure: Exception) {
                    error = failure.message ?: "Couldn't send the file."
                }
            }
        }
    }
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents(), ::sendPicked)
    val pickMedia = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MAX_PICKED), ::sendPicked)
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken ->
        if (!taken) {
            Photos.discard(context)
            return@rememberLauncherForActivityResult
        }
        scope.launch {
            try {
                outgoing = outgoing + withContext(Dispatchers.IO) {
                    val photo = Photos.take(context)
                    Outgoing("Photo.jpg", "image/jpeg", photo, previewOf("image/jpeg", photo))
                }
            } catch (failure: Exception) {
                error = failure.message ?: "Couldn't read the photo."
            }
        }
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
    LaunchedEffect(recorder) {
        while (true) {
            recordedMs = recorder?.elapsedMs() ?: break
            delay(250)
        }
    }
    DisposableEffect(conversationId) {
        onDispose {
            recorder?.cancel()
            // A voice message plays while its chat is open.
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
            tether.leaveChat(conversationId, draft)
        }
    }
    LaunchedEffect(conversationId, limit) {
        suspend fun reload() {
            withContext(Dispatchers.IO) {
                runCatching {
                    val loaded = client.conversation(conversationId)
                    val newest = client.messages(conversationId, null, limit).asReversed()
                    if (conversation == null) newFrom = firstUnread(newest, loaded.unread.toInt())
                    conversation = loaded
                    messages = newest
                    client.markRead(conversationId)
                }
            }
            // On screen, so the others may hear it was read.
            runCatching { client.sendReadReceipt(conversationId) }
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
    // Well up from the newest message: past a few of them, or half a screen into a tall one.
    val away by remember {
        derivedStateOf {
            list.firstVisibleItemIndex > 2 || list.firstVisibleItemScrollOffset > list.layoutInfo.viewportSize.height / 2
        }
    }
    LaunchedEffect(messages.firstOrNull()?.id) {
        val newest = messages.firstOrNull() ?: return@LaunchedEffect
        // Not while reading further up, unless you sent it.
        if (newest.outgoing) newFrom = null
        if (newest.outgoing || !away) list.animateScrollToItem(0)
    }
    LaunchedEffect(away, messages.firstOrNull()?.id) { if (!away) lastSeen = messages.firstOrNull()?.id }
    // The message being changed comes into view, so its box can take the cursor.
    LaunchedEffect(editing?.id) {
        val index = messages.indexOfFirst { it.id == editing?.id }
        if (index >= 0) list.animateScrollToItem(index)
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
    if (details) conversation?.let { shown ->
        Details(
            tether, client, shown,
            onOpen = onOpen,
            onChanged = {
                scope.launch {
                    withContext(Dispatchers.IO) { runCatching { client.conversation(conversationId) } }.onSuccess { conversation = it }
                }
            },
            onGone = { details = false; onBack() },
            onDone = { details = false },
        )
    }
    looking?.let { item -> PickedPreview(item) { looking = null } }
    deleting?.let { message ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Delete for everyone?") },
            text = { Text("It disappears for everyone in this conversation.") },
            dismissButton = { TextButton({ deleting = null }) { Text("Cancel") } },
            confirmButton = {
                TextButton({
                    deleting = null
                    if (editing?.id == message.id) stopEditing()
                    if (replyingTo?.id == message.id) replyingTo = null
                    scope.launch {
                        runCatching { client.deleteMessage(conversationId, message.id) }.onFailure { error = it.message }
                    }
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            },
        )
    }

    val current = conversation
    val group = current?.kind == ConversationKind.GROUP
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = {
                    IconButton(onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
                },
                title = {
                    Row(
                        Modifier.clip(RoundedCornerShape(12.dp))
                            .clickable(enabled = current != null, onClickLabel = "Details") { details = true }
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
                ConversationState.REQUEST -> RequestBar(current, client, onAccepted = {
                    scope.launch { conversation = withContext(Dispatchers.IO) { client.conversation(conversationId) } }
                }, onBlocked = onBack)
                ConversationState.LEFT -> Text(
                    "You're no longer in this conversation.",
                    Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp),
                    textAlign = TextAlign.Center,
                )
                else -> Composer(
                    draft = draft,
                    onDraft = {
                        draft = it
                        error = null
                        val now = it.isNotEmpty()
                        scope.launch { runCatching { client.setTyping(conversationId, now) } }
                    },
                    error = error,
                    picked = outgoing,
                    onLook = { looking = it },
                    onRemove = { item -> outgoing = outgoing.filter { it !== item } },
                    enabled = current != null,
                    to = current?.title,
                    replyingTo = replyingTo,
                    onCancelReply = { replyingTo = null },
                    onEditLast = {
                        messages.firstOrNull { editable(it) }?.let { editing = it; replyingTo = null }
                    },
                    recordingMs = recorder?.let { recordedMs },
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
                            try {
                                client.sendVoice(conversationId, recording.first, finished!!.mime, recording.second.toULong())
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
                        val text = draft.trim()
                        if (outgoing.isNotEmpty()) {
                            // What's written goes with them, as their caption.
                            val picked = outgoing
                            outgoing = emptyList()
                            draft = ""
                            sendOutgoing(picked, text)
                        } else if (text.isNotEmpty()) {
                            draft = ""
                            val reply = replyingTo?.id
                            replyingTo = null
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
            val newestMine = messages.indexOfFirst { it.outgoing }
            val albums = albumsOf(messages)
            itemsIndexed(messages, key = { _, message -> message.id }) { index, message ->
                val album = albums[message.id]
                // Shown with the first of its album.
                if (album != null && album.isEmpty()) return@itemsIndexed
                val previous = messages.getOrNull(index + 1)
                val new = newFrom != null && (message.id == newFrom || album?.any { it.id == newFrom } == true)
                // Over the oldest one only once there's nothing before it to load.
                val day = if (previous == null) messages.size < limit.toInt() else !sameDay(previous.sentAt, message.sentAt)
                val continues = previous != null && !new &&
                    previous.senderUserId == message.senderUserId &&
                    previous.body !is MessageBody.Notice &&
                    message.sentAt - previous.sentAt < RUN_GAP_MS &&
                    sameDay(previous.sentAt, message.sentAt)
                Column(Modifier.animateItem()) {
                if (day || new) ChatDivider(if (day) dayName(context, message.sentAt) else null, new)
                MessageItem(
                    client, message, group,
                    album = album,
                    modifier = Modifier,
                    heading = !continues,
                    showSeen = index == newestMine,
                    picture = rememberPicture(tether, message.senderUserId.takeIf { !continues }),
                    pictureOf = { rememberPicture(tether, it) },
                    onJoin = onJoin,
                    canAnswer = current?.state == ConversationState.ACTIVE,
                    highlighted = highlighted == message.id,
                    onShowQuote = { id ->
                        val index = messages.indexOfFirst { it.id == id }
                        if (index < 0) {
                            error = "That message is too far back to show."
                        } else {
                            scope.launch {
                                list.animateScrollToItem(index)
                                highlighted = id
                                delay(1500)
                                if (highlighted == id) highlighted = null
                            }
                        }
                    },
                    onReact = { emoji ->
                        scope.launch {
                            runCatching { client.react(conversationId, message.id, emoji) }
                                .onFailure { error = it.message }
                        }
                    },
                    onReply = {
                        if (editing != null) stopEditing()
                        replyingTo = message
                    },
                    editing = editing?.id == message.id,
                    onEdit = {
                        replyingTo = null
                        editing = message
                    },
                    onSaveEdit = { saveEdit(message, it) },
                    onCancelEdit = ::stopEditing,
                    onDelete = { deleting = message },
                    onResend = { ids ->
                        scope.launch {
                            ids.forEach { id ->
                                runCatching { client.resend(conversationId, id) }.onFailure { error = it.message }
                            }
                        }
                    },
                    onDiscard = { ids ->
                        scope.launch {
                            ids.forEach { id ->
                                runCatching { client.deleteMessage(conversationId, id) }.onFailure { error = it.message }
                            }
                        }
                    },
                )
                }
            }
        }
        if (messages.isEmpty() && current?.state == ConversationState.ACTIVE) {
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

/** The oldest of the last [unread] messages from others (newest first), if they're all here. */
private fun firstUnread(messages: List<Message>, unread: Int): String? {
    if (unread <= 0) return null
    return messages.filter { !it.outgoing && it.body !is MessageBody.Notice }.getOrNull(unread - 1)?.id
}

private fun typingText(typing: List<String>, group: Boolean): String = when {
    !group -> "typing…"
    typing.size == 1 -> "${typing[0]} is typing…"
    typing.size == 2 -> "${typing[0]} and ${typing[1]} are typing…"
    else -> "Several people are typing…"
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
        if (now && !ready) haptics.performHapticFeedback(HapticFeedbackType.LongPress)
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
                    .clickable(onClickLabel = if (emoji == mine) "Take Back" else "React", role = Role.Button) { onPick(emoji) },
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
    ModalBottomSheet(onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        AndroidView(
            factory = { context ->
                // Its headings are a fixed height, and large text was cut in half.
                val sized = context.createConfigurationContext(
                    Configuration(context.resources.configuration).apply { fontScale = minOf(fontScale, 1f) },
                )
                // Its colours come from the theme: follow the phone's light or dark mode.
                val picker = EmojiPickerView(ContextThemeWrapper(sized, android.R.style.Theme_DeviceDefault_DayNight))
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
    canAnswer: Boolean,
    highlighted: Boolean,
    onShowQuote: (String) -> Unit,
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
    // Of everything shown here, what wasn't sent.
    val unsent = (album ?: listOf(message)).filter {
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
    val scope = rememberCoroutineScope()
    // Saving decrypts the attachment into a file the person chooses.
    val save = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument((body as? MessageBody.Attachment)?.attachment?.mime ?: "application/octet-stream"),
    ) { uri ->
        val attachment = (body as? MessageBody.Attachment)?.attachment
        if (uri == null || attachment == null) return@rememberLauncherForActivityResult
        scope.launch {
            val saved = runCatching {
                val bytes = client.downloadAttachment(attachment)
                withContext(Dispatchers.IO) {
                    context.contentResolver.openOutputStream(uri)?.use { it.write(bytes) } ?: error("no file")
                }
            }
            Toast.makeText(context, if (saved.isSuccess) "Saved." else "Couldn't save it.", Toast.LENGTH_SHORT).show()
        }
    }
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
                    onClickLabel = "Show the Time",
                    onClick = { timed = !timed && !heading },
                    onLongClickLabel = "Message Menu",
                    onLongClick = { haptics.performHapticFeedback(HapticFeedbackType.LongPress); menu = true },
                )
                .padding(horizontal = 12.dp, vertical = 2.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (heading) Avatar(name, 36.dp, picture) else Spacer(Modifier.width(36.dp))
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
                        .padding(vertical = 2.dp)
                        .clickable { onShowQuote(quote.messageId) }
                        .semantics { contentDescription = "Show the message" }
                        .height(IntrinsicSize.Min),
                ) {
                    Box(Modifier.width(3.dp).fillMaxHeight().background(MaterialTheme.colorScheme.primary.copy(alpha = 0.6f), CircleShape))
                    Column(Modifier.padding(start = 8.dp)) {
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
                is MessageBody.Attachment if album != null -> AlbumView(client, album, onMenu = { menu = true })
                is MessageBody.Attachment ->
                    if (body.attachment.voice) {
                        VoiceMessage(client, body.attachment)
                    } else {
                        AttachmentView(
                            client, body.attachment,
                            onSave = { save.launch(body.attachment.name) },
                            onMenu = { menu = true },
                        )
                    }
                is MessageBody.Call -> Card {
                    Icon(
                        when {
                            body.video -> Icons.Default.Videocam
                            body.ended -> Icons.Default.CallEnd
                            else -> Icons.Default.Call
                        },
                        null,
                        tint = if (body.ended) dim else MaterialTheme.colorScheme.primary,
                    )
                    Text((if (body.video) "Video call" else "Call") + if (body.ended) " ended" else "", Modifier.weight(1f, fill = false))
                    if (!body.ended) Button({ onJoin(body.callId, body.video) }) { Text("Join") }
                }
                is MessageBody.Deleted -> Text("Message deleted", color = dim, fontStyle = FontStyle.Italic)
                is MessageBody.Notice -> Unit
            }
            // Sending usually takes a moment; only say so when it takes longer.
            var slow by remember { mutableStateOf(false) }
            LaunchedEffect(message.status) {
                slow = false
                if (message.status == MessageStatus.SENDING) {
                    delay(1500)
                    slow = true
                }
            }
            // Only when there's something to say.
            val notes = listOfNotNull(
                clockTime(message.sentAt).takeIf { timed && !heading },
                "Edited".takeIf { message.edited },
                when {
                    message.status == MessageStatus.SENDING -> "Sending…".takeIf { slow }
                    message.status == MessageStatus.FAILED -> "Not sent"
                    unsent.isNotEmpty() -> "Some not sent"
                    // A group shows who instead, with their pictures.
                    showSeen && message.seenBy > 0u && !group -> "Seen"
                    else -> null
                },
            )
            // Still there to fade out once there's nothing to say.
            var said by remember { mutableStateOf("") }
            if (notes.isNotEmpty()) said = notes.joinToString(" · ")
            AnimatedVisibility(notes.isNotEmpty(), enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
                Text(
                    said,
                    style = MaterialTheme.typography.labelSmall,
                    color = if (message.status == MessageStatus.FAILED || unsent.isNotEmpty()) MaterialTheme.colorScheme.error else dim,
                )
            }
            // In a group, who has read your newest message, as little pictures.
            val seen = if (showSeen && group && message.status == MessageStatus.SENT) message.readers else emptyList()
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
                            onClick = { if (canAnswer) onReact(if (reaction.mine) null else reaction.emoji) },
                            shape = CircleShape,
                            color = if (reaction.mine) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
                            border = if (reaction.mine) BorderStroke(1.dp, MaterialTheme.colorScheme.primary) else null,
                        ) {
                            Text(
                                if (reaction.count > 1u) "${reaction.emoji} ${reaction.count}" else reaction.emoji,
                                Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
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
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        close { onReact(if (mine == emoji) null else emoji) }
                    }
                }
                Text(
                    DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(message.sentAt)),
                    Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                    style = MaterialTheme.typography.labelMedium,
                    color = dim,
                )
                if (unsent.isNotEmpty()) {
                    if (canAnswer) SheetRow("Try Again", Icons.Default.Refresh) { close { onResend(unsent) } }
                    SheetRow("Delete", Icons.Outlined.DeleteOutline, MaterialTheme.colorScheme.error) { close { onDiscard(unsent) } }
                }
                if (answerable) SheetRow("Reply", Icons.AutoMirrored.Filled.Reply) { close(onReply) }
                if (body is MessageBody.Text) {
                    SheetRow("Copy Text", Icons.Default.ContentCopy) { close { clipboard.setText(AnnotatedString(body.text)) } }
                    SheetRow("Select Text", Icons.Default.TextFields) { close { selecting = true } }
                }
                if (body is MessageBody.Attachment && !body.attachment.voice) {
                    SheetRow("Save", Icons.Default.Download) { close { save.launch(body.attachment.name) } }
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

/** Pictures sent together: squares in a grid, then videos and files, and one Save All. */
@Composable
private fun AlbumView(client: TetherClient, members: List<Message>, onMenu: () -> Unit) {
    val attachments = members.mapNotNull { (it.body as? MessageBody.Attachment)?.attachment }
    // Pictures and videos are swiped through; other files are listed under them.
    val (pictures, others) = attachments.partition {
        (it.mime.startsWith("image/") && it.size < INLINE_LIMIT) || it.mime.startsWith("video/")
    }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val saveAll = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { folder ->
        if (folder == null) return@rememberLauncherForActivityResult
        scope.launch {
            var saved = 0
            for (attachment in attachments) {
                val ok = runCatching {
                    val bytes = client.downloadAttachment(attachment)
                    withContext(Dispatchers.IO) { saveInto(context, folder, attachment, bytes) }
                }
                if (ok.isSuccess) saved++
            }
            Toast.makeText(context, "Saved $saved of ${attachments.size}.", Toast.LENGTH_SHORT).show()
        }
    }
    // One at a time: swipe sideways for the next.
    val pager = rememberPagerState { pictures.size }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (pictures.isNotEmpty()) {
            HorizontalPager(pager, Modifier.size(ALBUM_PAGE), pageSpacing = 8.dp) { page ->
                val shown = pictures[page]
                if (shown.mime.startsWith("video/")) {
                    Box(Modifier.size(ALBUM_PAGE).clip(RoundedCornerShape(12.dp)), contentAlignment = Alignment.Center) {
                        AttachmentView(client, shown.copy(caption = null), onSave = {}, onMenu = onMenu)
                    }
                } else {
                    Picture(client, shown, onLongPress = onMenu, square = ALBUM_PAGE)
                }
            }
        }
        if (pictures.size > 1) {
            Row(Modifier.width(ALBUM_PAGE), horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally)) {
                repeat(pictures.size) { page ->
                    val color = if (page == pager.currentPage) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant
                    Box(Modifier.size(6.dp).background(color, CircleShape))
                }
            }
        }
        others.forEach { attachment -> AttachmentView(client, attachment.copy(caption = null), onSave = {}, onMenu = onMenu) }
        attachments.mapNotNull { it.caption }.forEach { Text(it) }
        Row(verticalAlignment = Alignment.CenterVertically) {
            val place = if (pictures.size > 1) " · ${pager.currentPage + 1} of ${pictures.size}" else ""
            Text(albumSummary(attachments) + place, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            // Opens in Pictures: Android won't hand out the top folder or Download itself.
            TextButton({ saveAll.launch(PICTURES_FOLDER) }) { Text("Save All") }
        }
    }
}

/** How big each picture of an album is, swiping through them. */
private val ALBUM_PAGE = 260.dp

private val PICTURES_FOLDER: Uri =
    DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Pictures")

/** "3 photos", "2 photos, 1 video", "4 files". */
private fun albumSummary(attachments: List<Attachment>): String {
    val photos = attachments.count { it.mime.startsWith("image/") }
    val videos = attachments.count { it.mime.startsWith("video/") }
    val files = attachments.size - photos - videos
    fun count(number: Int, one: String, many: String) = when (number) {
        0 -> null
        1 -> "1 $one"
        else -> "$number $many"
    }
    return listOfNotNull(count(photos, "photo", "photos"), count(videos, "video", "videos"), count(files, "file", "files"))
        .joinToString(", ")
}

/** Write an attachment into a folder the person picked, under its own name. */
private fun saveInto(context: Context, folder: Uri, attachment: Attachment, bytes: ByteArray) {
    val resolver = context.contentResolver
    val parent = DocumentsContract.buildDocumentUriUsingTree(folder, DocumentsContract.getTreeDocumentId(folder))
    // Only the name: what came in a message mustn't point anywhere else.
    val name = attachment.name.substringAfterLast('/').ifEmpty { "file" }
    // The folder's provider numbers it if the name is taken.
    val file = DocumentsContract.createDocument(resolver, parent, attachment.mime, name) ?: error("couldn't create $name")
    resolver.openOutputStream(file)?.use { it.write(bytes) } ?: error("couldn't write $name")
}

/** A run of messages from one person continues while they're this close together. */
private const val RUN_GAP_MS = 5 * 60 * 1000L

/** Messages loaded at a time. */
private const val PAGE = 300u

/** At most this many photos and videos in one go. */
private const val MAX_PICKED = 20

private fun sameDay(a: Long, b: Long): Boolean {
    fun day(milliseconds: Long) = Calendar.getInstance().apply { timeInMillis = milliseconds }
        .let { it.get(Calendar.YEAR) * 1000 + it.get(Calendar.DAY_OF_YEAR) }
    return day(a) == day(b)
}

@Composable
private fun AttachmentView(client: TetherClient, attachment: Attachment, onSave: () -> Unit, onMenu: () -> Unit) {
    val video = attachment.mime.startsWith("video/")
    if (attachment.mime.startsWith("image/") && attachment.size < INLINE_LIMIT) {
        Picture(client, attachment, onSave = onSave, onLongPress = onMenu) { FileCard(attachment, onSave) }
    } else if (video && attachment.size < PLAY_LIMIT) {
        VideoMessage(client, attachment)
    } else if (attachment.mime.startsWith("audio/") && attachment.size < PLAY_LIMIT) {
        Text(attachment.name, style = MaterialTheme.typography.bodySmall)
        VoiceMessage(client, attachment)
    } else {
        // Tap a file to save it.
        FileCard(attachment, onSave)
    }
    attachment.caption?.let { Text(it, Modifier.padding(top = 4.dp)) }
}

/** What's in a message that isn't text: a call, a file. */
@Composable
private fun Card(onClick: (() -> Unit)? = null, label: String? = null, content: @Composable RowScope.() -> Unit) {
    Surface(
        Modifier.padding(vertical = 2.dp).widthIn(max = 300.dp).clip(RoundedCornerShape(12.dp))
            .then(if (onClick != null) Modifier.clickable(onClickLabel = label, onClick = onClick) else Modifier),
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

/** A file to save. */
@Composable
private fun FileCard(attachment: Attachment, onSave: () -> Unit) {
    Card(onSave, "Save") {
        Icon(Icons.AutoMirrored.Outlined.InsertDriveFile, null, tint = MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f, fill = false)) {
            Text(attachment.name, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            Text(size(attachment.size), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Icon(Icons.Default.Download, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** The picked file's name and contents; refuses ones too big to send. */
private fun readPicked(context: Context, uri: Uri): Pair<String, ByteArray> {
    val resolver = context.contentResolver
    var name = "file"
    var length = -1L
    resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) {
            cursor.getString(0)?.let { name = it }
            if (!cursor.isNull(1)) length = cursor.getLong(1)
        }
    }
    if (length > MAX_FILE_BYTES) throw IllegalArgumentException("That file is too big to send (100 MB at most).")
    val bytes = resolver.openInputStream(uri)?.use { it.readBytes() } ?: throw IllegalStateException("Couldn't read that file.")
    if (bytes.size > MAX_FILE_BYTES) throw IllegalArgumentException("That file is too big to send (100 MB at most).")
    return name to bytes
}

/** What the server takes (the proto crate's MAX_BLOB_SIZE), less room for encryption. */
private const val MAX_FILE_BYTES = 100L * 1024 * 1024 - 1024

private fun size(bytes: ULong): String = when {
    bytes >= 1_000_000u -> "%.1f MB".format(bytes.toDouble() / 1_000_000)
    bytes >= 1_000u -> "${bytes / 1_000u} KB"
    else -> "$bytes bytes"
}

@Composable
private fun Composer(
    draft: String,
    onDraft: (String) -> Unit,
    error: String?,
    picked: List<Outgoing>,
    onLook: (Outgoing) -> Unit,
    onRemove: (Outgoing) -> Unit,
    enabled: Boolean,
    /** Who it goes to. */
    to: String?,
    replyingTo: Message?,
    onCancelReply: () -> Unit,
    /** Up on a keyboard, in an empty box: change your last message. */
    onEditLast: () -> Unit,
    recordingMs: Long?,
    onRecord: () -> Unit,
    onCancelRecording: () -> Unit,
    onSendRecording: () -> Unit,
    onCamera: () -> Unit,
    onMedia: () -> Unit,
    onFile: () -> Unit,
    onSend: () -> Unit,
) {
    val focus = remember { FocusRequester() }
    // The text with its cursor, which goes to the end of a draft or shared text.
    var field by remember { mutableStateOf(TextFieldValue(draft, TextRange(draft.length))) }
    if (field.text != draft) field = TextFieldValue(draft, TextRange(draft.length))
    // Choosing Reply puts the cursor here.
    LaunchedEffect(replyingTo?.id) {
        if (replyingTo != null) runCatching { focus.requestFocus() }
    }
    Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding()) {
        replyingTo?.let { message ->
            Row(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 4.dp).height(IntrinsicSize.Min),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.width(3.dp).fillMaxHeight().padding(vertical = 4.dp).background(MaterialTheme.colorScheme.primary, CircleShape))
                Column(Modifier.weight(1f).padding(start = 10.dp)) {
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
            Text(it, Modifier.padding(horizontal = 16.dp), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        }
        if (recordingMs != null) {
            Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onCancelRecording) { Icon(Icons.Default.Delete, "Throw Away the Recording") }
                Text("●", color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(horizontal = 8.dp))
                Text("Recording ${formatDuration(recordingMs)}", Modifier.weight(1f))
                FilledIconButton(onSendRecording) { Icon(Icons.AutoMirrored.Filled.Send, "Send") }
            }
            return@Column
        }
        if (picked.isNotEmpty()) PickedRow(picked, onLook, onRemove)
        // The buttons stay at the bottom as the text grows.
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.Bottom) {
            var attaching by remember { mutableStateOf(false) }
            IconButton({ attaching = true }, Modifier.padding(bottom = 4.dp), enabled = enabled) {
                Icon(Icons.Default.Add, "Send a File")
            }
            if (attaching) AttachSheet({ attaching = false }, onCamera, onMedia, onFile)
            TextField(
                value = field,
                onValueChange = {
                    field = it
                    if (it.text != draft) onDraft(it.text)
                },
                placeholder = { Text(to?.let { "Message $it" } ?: "Message", maxLines = 1, overflow = TextOverflow.Ellipsis) },
                trailingIcon = if (draft.isEmpty()) {
                    { IconButton(onCamera, enabled = enabled) { Icon(Icons.Outlined.PhotoCamera, "Take Photo") } }
                } else {
                    null
                },
                enabled = enabled,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                maxLines = 6,
                shape = RoundedCornerShape(24.dp),
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    unfocusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    disabledIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                ),
                modifier = Modifier.weight(1f).focusRequester(focus).onPreviewKeyEvent { event ->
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
            if (draft.isBlank() && picked.isEmpty()) {
                FilledIconButton(onRecord, Modifier.padding(start = 8.dp, bottom = 4.dp).size(48.dp), enabled = enabled) {
                    Icon(Icons.Default.Mic, "Record a Voice Message")
                }
            } else {
                FilledIconButton(onSend, Modifier.padding(start = 8.dp, bottom = 4.dp).size(48.dp), enabled = enabled) {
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

@Composable
private fun RequestBar(conversation: Conversation, client: TetherClient, onAccepted: () -> Unit, onBlocked: () -> Unit) {
    val scope = rememberCoroutineScope()
    Surface(color = MaterialTheme.colorScheme.secondaryContainer) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp)) {
            Text(
                if (conversation.kind == ConversationKind.GROUP) {
                    "You were added to ${conversation.title}. Messages appear once you accept."
                } else {
                    "${conversation.title} wants to message you."
                },
            )
            Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton({
                    scope.launch {
                        conversation.members.forEach { runCatching { client.block(it.userId) } }
                        onBlocked()
                    }
                }) { Text("Block") }
                Button({
                    runCatching { client.acceptRequest(conversation.id) }
                    onAccepted()
                }) { Text("Accept") }
            }
        }
    }
}
