package xyz.t3500000.tether.ui

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import java.text.DateFormat
import java.util.Date
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Tether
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
fun Chat(tether: Tether, client: TetherClient, conversationId: String, onBack: () -> Unit, onCall: (Boolean) -> Unit, onJoin: (String, Boolean) -> Unit) {
    var conversation by remember { mutableStateOf<Conversation?>(null) }
    var messages by remember { mutableStateOf<List<Message>>(emptyList()) }
    var draft by rememberSaveable(conversationId) { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val list = rememberLazyListState()

    DisposableEffect(conversationId) {
        tether.visibleConversation.value = conversationId
        tether.notifications.clearMessages(conversationId)
        onDispose {
            if (tether.visibleConversation.value == conversationId) tether.visibleConversation.value = null
        }
    }
    LaunchedEffect(conversationId) {
        suspend fun reload() {
            withContext(Dispatchers.IO) {
                runCatching {
                    conversation = client.conversation(conversationId)
                    messages = client.messages(conversationId, null, 300u).asReversed()
                    client.markRead(conversationId)
                }
            }
        }
        reload()
        tether.events.collect { event ->
            val mine = when (event) {
                is Event.Message -> event.message.conversationId == conversationId
                is Event.MessageChanged -> event.conversationId == conversationId
                is Event.ConversationsChanged -> true
                else -> false
            }
            if (mine) reload()
        }
    }
    LaunchedEffect(messages.firstOrNull()?.id) { if (messages.isNotEmpty()) list.animateScrollToItem(0) }

    val current = conversation
    val group = current?.kind == ConversationKind.GROUP
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = {
                    IconButton(onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
                },
                title = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Avatar(current?.title ?: "", 36.dp)
                        Text(current?.title ?: "", Modifier.padding(start = 12.dp), maxLines = 1)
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
                    onDraft = { draft = it; error = null },
                    error = error,
                    enabled = current != null,
                    onSend = {
                        val text = draft.trim()
                        if (text.isNotEmpty()) {
                            draft = ""
                            scope.launch {
                                try {
                                    client.sendText(conversationId, text)
                                } catch (failure: Exception) {
                                    error = failure.message
                                    if (draft.isEmpty()) draft = text
                                }
                            }
                        }
                    },
                )
            }
        },
    ) { padding ->
        current?.warning?.let { warning ->
            Surface(color = MaterialTheme.colorScheme.errorContainer, modifier = Modifier.padding(padding).fillMaxWidth()) {
                Text(warning, Modifier.padding(12.dp), color = MaterialTheme.colorScheme.onErrorContainer)
            }
        }
        LazyColumn(
            Modifier.fillMaxSize().padding(padding),
            state = list,
            reverseLayout = true,
            contentPadding = androidx.compose.foundation.layout.PaddingValues(12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            items(messages, key = { it.id }) { message -> MessageItem(client, message, group, onJoin) }
        }
    }
}

@Composable
private fun MessageItem(client: TetherClient, message: Message, group: Boolean, onJoin: (String, Boolean) -> Unit) {
    val body = message.body
    if (body is MessageBody.Notice) {
        Text(
            body.text,
            Modifier.fillMaxWidth().padding(vertical = 4.dp),
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        return
    }
    val outgoing = message.outgoing
    Box(Modifier.fillMaxWidth(), contentAlignment = if (outgoing) Alignment.CenterEnd else Alignment.CenterStart) {
        Surface(
            color = if (outgoing) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceVariant,
            shape = RoundedCornerShape(18.dp),
            modifier = Modifier.widthIn(max = 300.dp),
        ) {
            Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                if (group && !outgoing) {
                    Text(message.senderUsername, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
                }
                when (body) {
                    is MessageBody.Text -> Text(body.text, style = MaterialTheme.typography.bodyLarge)
                    is MessageBody.Attachment -> AttachmentView(client, body.attachment)
                    is MessageBody.Call -> {
                        Text(
                            when {
                                body.ended -> if (body.video) "📹 Video call ended" else "📞 Call ended"
                                body.video -> "📹 Video call"
                                else -> "📞 Call"
                            },
                        )
                        if (!body.ended) {
                            Button({ onJoin(body.callId, body.video) }, Modifier.padding(top = 4.dp)) { Text("Join") }
                        }
                    }
                    is MessageBody.Deleted -> Text(
                        "Message deleted",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    is MessageBody.Notice -> Unit
                }
                val time = DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(message.sentAt))
                val status = when (message.status) {
                    MessageStatus.SENDING -> " · Sending"
                    MessageStatus.FAILED -> " · Not sent"
                    else -> ""
                }
                Text(
                    (if (message.edited) "Edited · " else "") + time + status,
                    Modifier.align(Alignment.End),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun AttachmentView(client: TetherClient, attachment: Attachment) {
    if (attachment.mime.startsWith("image/") && attachment.size < 20_000_000u) {
        val image by produceState<ImageBitmap?>(null, attachment.blobId) {
            value = runCatching {
                val bytes = client.downloadAttachment(attachment)
                withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap() }
            }.getOrNull()
        }
        image?.let {
            Image(
                it,
                attachment.caption ?: attachment.name,
                Modifier.widthIn(max = 276.dp).heightIn(max = 320.dp),
                contentScale = ContentScale.Fit,
            )
        } ?: Text("🖼 ${attachment.name}")
    } else {
        Text("📎 ${attachment.name} (${size(attachment.size)})")
    }
    attachment.caption?.let { Text(it, Modifier.padding(top = 4.dp)) }
}

private fun size(bytes: ULong): String = when {
    bytes >= 1_000_000u -> "%.1f MB".format(bytes.toDouble() / 1_000_000)
    bytes >= 1_000u -> "${bytes / 1_000u} KB"
    else -> "$bytes bytes"
}

@Composable
private fun Composer(draft: String, onDraft: (String) -> Unit, error: String?, enabled: Boolean, onSend: () -> Unit) {
    Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding()) {
        error?.let {
            Text(it, Modifier.padding(horizontal = 16.dp), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        }
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            TextField(
                value = draft,
                onValueChange = onDraft,
                placeholder = { Text("Message") },
                enabled = enabled,
                maxLines = 6,
                shape = RoundedCornerShape(24.dp),
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    unfocusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    disabledIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                ),
                modifier = Modifier.weight(1f),
            )
            FilledIconButton(onSend, Modifier.padding(start = 8.dp), enabled = enabled && draft.isNotBlank()) {
                Icon(Icons.AutoMirrored.Filled.Send, "Send")
            }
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
