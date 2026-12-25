package xyz.t3500000.tether.ui

import android.content.ClipData
import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Chat
import androidx.compose.material.icons.automirrored.outlined.Forward
import androidx.compose.material.icons.automirrored.outlined.InsertDriveFile
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import java.io.IOException
import java.util.Calendar
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Files
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Hit
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.OpenFile
import xyz.t3500000.tether.core.Piece
import xyz.t3500000.tether.core.SharedKind
import xyz.t3500000.tether.core.SharedLink
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.toast
import xyz.t3500000.tether.writeTo

/**
 * Something on the whole screen. It has a window of its own, which would lie
 * over a call too: it's away for as long as one covers the app.
 */
@Composable
fun WholeScreen(onClose: () -> Unit, content: @Composable () -> Unit) {
    if (LocalCovered.current) return
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false), content)
}

/**
 * Saves files where the phone keeps such things, and says where. Before
 * Android 10 that takes a folder the person picks.
 */
@Composable
fun rememberSaver(client: TetherClient): (List<Attachment>) -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var waiting by remember { mutableStateOf<List<Attachment>>(emptyList()) }
    fun save(attachments: List<Attachment>, write: (Attachment, OpenFile) -> String) = scope.launch {
        // Fetching a big one takes a while.
        val slow = launch { delay(700); toast(context, "Saving…") }
        val places = attachments.mapNotNull { attachment ->
            runCatching {
                client.openAttachment(attachment).use { withContext(Dispatchers.IO) { write(attachment, it) } }
            }.getOrNull()
        }
        slow.cancel()
        val where = places.distinct().joinToString(" and ")
        toast(
            context,
            when {
                places.isEmpty() -> "Couldn't save it."
                attachments.size == 1 -> "Saved to $where."
                places.size < attachments.size -> "Saved ${places.size} of ${attachments.size} to $where."
                else -> "Saved all ${places.size} to $where."
            },
        )
    }
    val folder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { picked ->
        if (picked != null) save(waiting) { attachment, file -> saveInto(context, picked, attachment, file); "that folder" }
    }
    return { attachments ->
        if (Files.savesByItself) {
            save(attachments) { attachment, file -> Files.save(context, attachment, file) }
        } else {
            waiting = attachments
            // Opens in Pictures: Android won't hand out the top folder or Download itself.
            folder.launch(PICTURES_FOLDER)
        }
    }
}

private val PICTURES_FOLDER: Uri =
    DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Pictures")

/** Write an attachment into a folder the person picked, under its own name. */
private fun saveInto(context: Context, folder: Uri, attachment: Attachment, from: OpenFile) {
    val resolver = context.contentResolver
    val parent = DocumentsContract.buildDocumentUriUsingTree(folder, DocumentsContract.getTreeDocumentId(folder))
    // The folder's provider numbers it if the name is taken.
    val file = DocumentsContract.createDocument(resolver, parent, attachment.mime, Files.plainName(attachment)) ?: throw IOException("couldn't create it")
    resolver.openOutputStream(file)?.use(from::writeTo) ?: throw IOException("couldn't write it")
}

/** A found message's words, with those that were searched for standing out. */
@Composable
private fun marked(pieces: List<Piece>): AnnotatedString {
    val style = SpanStyle(MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold)
    return buildAnnotatedString { pieces.forEach { if (it.hit) withStyle(style) { append(it.text) } else append(it.text) } }
}

/** A message that was searched for: whose, when, and the words. In the list of chats, the chat's name comes first. */
@Composable
internal fun HitRow(tether: Tether, hit: Hit, chat: Conversation?, onClick: () -> Unit) {
    val message = hit.message
    val sender = if (message.outgoing) "You" else message.senderUsername
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier.fillMaxWidth().clickable(onClickLabel = "show it in the chat", onClick = onClick).padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        // Its words line up with the chats' above it.
        Box(Modifier.width(52.dp), Alignment.TopCenter) {
            if (chat != null) Avatar(chat.title, 40.dp, rememberPicture(tether, pictureId(chat)))
            else Avatar(message.senderUsername, 40.dp, rememberPicture(tether, message.senderUserId))
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    chat?.title ?: sender,
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    briefTime(LocalContext.current, message.sentAt),
                    Modifier.padding(start = 8.dp),
                    style = MaterialTheme.typography.labelMedium,
                    color = dim,
                )
            }
            val words = marked(hit.snippet)
            Text(
                // In a list of chats, whose words they are too, unless that's plain.
                if (chat != null && sender != chat.title) buildAnnotatedString { append("$sender: "); append(words) } else words,
                style = MaterialTheme.typography.bodyMedium,
                color = dim,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** One chat's messages, by the words in them. */
@Composable
fun SearchChatPage(tether: Tether, client: TetherClient, conversationId: String, onBack: () -> Unit, onShow: (String) -> Unit) {
    var search by rememberSaveable { mutableStateOf("") }
    // Null while looking.
    var hits by remember { mutableStateOf<List<Hit>?>(emptyList()) }
    val title = remember { runCatching { client.conversation(conversationId).title }.getOrDefault("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    LaunchedEffect(search) {
        if (search.isBlank()) {
            hits = emptyList()
            return@LaunchedEffect
        }
        // Not for every letter.
        delay(150)
        hits = withContext(Dispatchers.IO) { runCatching { client.search(search, conversationId, HITS) }.getOrDefault(emptyList()) }
    }
    Page("Search in $title", onBack) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            SearchBox(search, "Words in a message", focus) { search = it }
            LazyColumn(Modifier.fillMaxSize()) {
                items(hits.orEmpty(), key = { it.message.id }) { hit -> HitRow(tether, hit, null) { onShow(hit.message.id) } }
                if (hits?.isEmpty() == true && search.isNotBlank()) item { Nothing("No messages with “${search.trim()}”.") }
            }
        }
    }
}

/** At most this many messages for one search. */
internal const val HITS = 200u

/** Says there's nothing on a page, in the middle of it. */
@Composable
internal fun Nothing(text: String) {
    Text(
        text,
        Modifier.fillMaxWidth().padding(32.dp),
        textAlign = TextAlign.Center,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** Everything that was sent in a chat besides words: photos and videos, files, and links. */
@Composable
fun SharedPage(
    client: TetherClient,
    conversationId: String,
    onBack: () -> Unit,
    onShow: (String) -> Unit,
    onForward: (List<String>) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val pager = rememberPagerState { 3 }
    val save = rememberSaver(client)
    var viewing by remember { mutableStateOf<Pair<List<Sight>, Sight>?>(null) }
    /** Held down, or its three dots tapped: what can be done with it. */
    var holding by remember { mutableStateOf<Message?>(null) }
    Page("Photos, Files and Links", onBack) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            PrimaryTabRow(pager.currentPage) {
                listOf("Photos", "Files", "Links").forEachIndexed { index, name ->
                    Tab(
                        pager.currentPage == index,
                        { scope.launch { pager.animateScrollToPage(index) } },
                        text = { Text(name) },
                        unselectedContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            HorizontalPager(pager, Modifier.fillMaxSize(), key = { it }) { page ->
                when (page) {
                    0 -> Photos(client, conversationId, onHold = { holding = it }) { all, one -> viewing = all to one }
                    1 -> SharedFiles(client, conversationId) { holding = it }
                    else -> Links(client, conversationId, onShow)
                }
            }
        }
    }
    viewing?.let { (all, one) ->
        Viewer(client, all, one, save, onForward = { viewing = null; onForward(listOf(it.id)) }) { viewing = null }
    }
    holding?.let { message ->
        val attachment = (message.body as? MessageBody.Attachment)?.attachment
        val context = LocalContext.current
        BottomSheet({ holding = null }) { close ->
            SheetRow("Show in Chat", Icons.AutoMirrored.Filled.Chat) { close { onShow(message.id) } }
            SheetRow("Forward…", Icons.AutoMirrored.Outlined.Forward) { close { onForward(listOf(message.id)) } }
            if (attachment != null) {
                SheetRow("Save", Icons.Outlined.FileDownload) { close { save(listOf(attachment)) } }
                SheetRow("Share…", Icons.Outlined.Share) {
                    close {
                        scope.launch {
                            runCatching { Files.share(context, client, listOf(attachment)) }.onFailure { toast(context, "Couldn't share it.") }
                        }
                    }
                }
            }
        }
    }
}

/** Reads more of a list as it's scrolled to its end. */
@Composable
private fun <T> rememberPaged(key: Any, at: (T) -> Long, read: (before: Long?) -> List<T>): Paged<T> {
    val paged = remember(key) { Paged<T>() }
    LaunchedEffect(paged, paged.wanted) {
        if (paged.done) return@LaunchedEffect
        val more = withContext(Dispatchers.IO) { runCatching { read(paged.items?.lastOrNull()?.let(at)) }.getOrDefault(emptyList()) }
        paged.items = paged.items.orEmpty() + more
        paged.done = more.isEmpty()
    }
    return paged
}

private class Paged<T> {
    /** Null until the first have been read. */
    var items by mutableStateOf<List<T>?>(null)
    var done by mutableStateOf(false)
    var wanted by mutableStateOf(0)

    /** This one is on screen: near the end, read on. */
    fun showing(index: Int) {
        val shown = items?.size ?: return
        if (!done && index >= shown - PAGE / 2 && wanted < shown) wanted = shown
    }

    companion object {
        const val PAGE = 60
    }
}

/** "December", or "December 2025". */
private fun monthName(context: Context, milliseconds: Long): String {
    val flags = DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_NO_MONTH_DAY
    val year = Calendar.getInstance().get(Calendar.YEAR) == Calendar.getInstance().apply { timeInMillis = milliseconds }.get(Calendar.YEAR)
    return DateUtils.formatDateTime(context, milliseconds, flags or if (year) DateUtils.FORMAT_NO_YEAR else DateUtils.FORMAT_SHOW_YEAR)
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Photos(client: TetherClient, conversationId: String, onHold: (Message) -> Unit, onOpen: (List<Sight>, Sight) -> Unit) {
    val context = LocalContext.current
    val paged = rememberPaged(conversationId, Message::receivedAt) { client.shared(conversationId, SharedKind.MEDIA, it, Paged.PAGE.toUInt()) }
    val messages = paged.items ?: return
    if (messages.isEmpty()) return Nothing("Photos and videos sent in this chat show up here.")
    val months = remember(messages) { messages.groupBy { monthName(context, it.sentAt) } }
    LazyVerticalGrid(
        GridCells.Adaptive(108.dp),
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        months.forEach { (month, those) ->
            item("month $month", { GridItemSpan(maxLineSpan) }) {
                Text(
                    month,
                    Modifier.padding(start = 12.dp, end = 12.dp, top = 12.dp, bottom = 4.dp),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            items(those, key = { it.id }) { message ->
                LaunchedEffect(Unit) { paged.showing(messages.indexOf(message)) }
                val attachment = (message.body as MessageBody.Attachment).attachment
                Box(
                    Modifier.aspectRatio(1f).clip(RoundedCornerShape(6.dp)).background(MaterialTheme.colorScheme.surfaceVariant)
                        .combinedClickable(onLongClickLabel = "open its menu", onLongClick = { onHold(message) }) {
                            // Too big to look at here: what can be done with it instead.
                            if (attachment.viewable) onOpen(sightsIn(messages), Sight(attachment, message)) else onHold(message)
                        },
                    contentAlignment = Alignment.Center,
                ) { SmallPicture(client, attachment) }
            }
        }
    }
}

/** A picture or video filling a small square. */
@Composable
internal fun SmallPicture(client: TetherClient, attachment: Attachment) {
    val picture = if (attachment.viewable) rememberSmall(client, attachment) else null
    val video = attachment.mime.startsWith("video/")
    picture?.let {
        Image(it, attachment.spoken, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
    }
    if (video) PlayMark(32.dp)
}

@Composable
private fun SharedFiles(client: TetherClient, conversationId: String, onHold: (Message) -> Unit) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val paged = rememberPaged(conversationId, Message::receivedAt) { client.shared(conversationId, SharedKind.FILES, it, Paged.PAGE.toUInt()) }
    val messages = paged.items ?: return
    if (messages.isEmpty()) return Nothing("Files sent in this chat show up here.")
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 8.dp)) {
        items(messages, key = { it.id }) { message ->
            LaunchedEffect(Unit) { paged.showing(messages.indexOf(message)) }
            val attachment = (message.body as MessageBody.Attachment).attachment
            SharedRow(
                { Icon(Icons.AutoMirrored.Outlined.InsertDriveFile, null, tint = MaterialTheme.colorScheme.primary) },
                attachment.name,
                "${size(attachment.size)} · ${from(message)}",
                onMore = { onHold(message) },
            ) {
                scope.launch { openFile(context, client, attachment) }
            }
        }
    }
}

/** Open it in another app, or say that none can. */
internal suspend fun openFile(context: Context, client: TetherClient, attachment: Attachment) {
    val opened = runCatching { Files.open(context, client, attachment) }
    // Left before it was here.
    currentCoroutineContext().ensureActive()
    if (opened.isFailure) toast(context, "Couldn't open it.")
    else if (opened.getOrNull() == false) toast(context, "No app on this phone opens files like this. You can save it instead.")
}

@Composable
private fun from(message: Message): String =
    "${if (message.outgoing) "You" else message.senderUsername}, ${briefTime(LocalContext.current, message.sentAt)}"

@Composable
private fun Links(client: TetherClient, conversationId: String, onShow: (String) -> Unit) {
    val uris = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboard.current
    var holding by remember { mutableStateOf<SharedLink?>(null) }
    val paged = rememberPaged<SharedLink>(conversationId, { it.message.receivedAt }) { client.sharedLinks(conversationId, it, Paged.PAGE.toUInt()) }
    val links = paged.items ?: return
    if (links.isEmpty()) return Nothing("Links sent in this chat show up here.")
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 8.dp)) {
        items(links.size) { index ->
            LaunchedEffect(Unit) { paged.showing(index) }
            val link = links[index]
            val address = link.url.substringAfter("://").removePrefix("www.").trimEnd('/')
            SharedRow(
                { Icon(Icons.Outlined.Link, null, tint = MaterialTheme.colorScheme.primary) },
                link.title ?: address,
                if (link.title != null) "$address · ${from(link.message)}" else from(link.message),
                onMore = { holding = link },
            ) { runCatching { uris.openUri(link.url) } }
        }
    }
    holding?.let { link ->
        BottomSheet({ holding = null }) { close ->
            SheetRow("Show in Chat", Icons.AutoMirrored.Filled.Chat) { close { onShow(link.message.id) } }
            SheetRow("Copy Link", Icons.Default.ContentCopy) {
                close { scope.launch { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Link", link.url))) } }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SharedRow(icon: @Composable () -> Unit, name: String, detail: String, onMore: () -> Unit, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().combinedClickable(onLongClickLabel = "open its menu", onLongClick = onMore, onClick = onClick).padding(start = 16.dp, top = 6.dp, bottom = 6.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Surface(Modifier.size(44.dp), RoundedCornerShape(12.dp), MaterialTheme.colorScheme.surfaceContainerHigh) {
            Box(contentAlignment = Alignment.Center) { icon() }
        }
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            Text(
                detail,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        IconButton(onMore) { Icon(Icons.Default.MoreVert, "More", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
    }
}

/** Whom to send messages on to: one chat or several. */
@Composable
fun ForwardPage(tether: Tether, client: TetherClient, conversationId: String, messageIds: List<String>, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var chats by remember { mutableStateOf<List<Conversation>?>(null) }
    var search by rememberSaveable { mutableStateOf("") }
    var chosen by remember { mutableStateOf<List<Conversation>>(emptyList()) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(client) {
        chats = withContext(Dispatchers.IO) { runCatching { client.conversations() }.getOrDefault(emptyList()) }
            .filter { it.state == ConversationState.ACTIVE }
    }
    fun send() {
        busy = true
        error = null
        scope.launch {
            val failed = tether.finishing {
                chosen.filter { chat -> runCatching { client.forward(conversationId, messageIds, chat.id) }.isFailure }
            }.await()
            busy = false
            if (failed.isEmpty()) {
                toast(context, if (chosen.size == 1) "Sent to ${chosen.first().title}." else "Sent to ${chosen.size} chats.")
                onBack()
            } else {
                chosen = failed
                error = "Couldn't send it to ${failed.joinToString(", ") { it.title }}."
            }
        }
    }
    Page(
        "Forward to…",
        onBack,
        bottom = {
            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                if (chosen.size > 1) {
                    Text(
                        chosen.joinToString(", ") { it.title },
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Button(::send, Modifier.fillMaxWidth(), enabled = chosen.isNotEmpty() && !busy) {
                    Text(
                        when {
                            busy -> "Sending…"
                            chosen.size == 1 -> "Send to ${chosen.first().title}"
                            chosen.size > 1 -> "Send to ${chosen.size} Chats"
                            else -> "Send"
                        },
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            val all = chats ?: return@Column
            if (all.size > 6) SearchBox(search, "Search") { search = it }
            val found = matching(all, search)
            LazyColumn(Modifier.fillMaxSize()) {
                items(found, key = { it.id }) { chat ->
                    val on = chosen.any { it.id == chat.id }
                    TickRow(chat.title, rememberPicture(tether, pictureId(chat)), on, enabled = !busy) {
                        chosen = if (on) chosen.filter { it.id != chat.id } else chosen + chat
                    }
                }
                if (found.isEmpty()) item { Nothing("No chats found.") }
            }
        }
    }
}

/** Someone, or a chat, to tick. */
@Composable
internal fun TickRow(name: String, picture: androidx.compose.ui.graphics.ImageBitmap?, on: Boolean, enabled: Boolean = true, onChange: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().toggleable(on, enabled, Role.Checkbox) { onChange() }.padding(start = 24.dp, end = 12.dp, top = 6.dp, bottom = 6.dp)
            .semantics(mergeDescendants = true) { contentDescription = name },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Avatar(name, 40.dp, picture)
        Text(name, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Checkbox(on, null, Modifier.padding(12.dp), enabled = enabled)
    }
}
