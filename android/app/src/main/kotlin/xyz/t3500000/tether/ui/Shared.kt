package xyz.t3500000.tether.ui

import android.content.ClipData
import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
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
import xyz.t3500000.tether.look.Above
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Heading
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalCovered
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.LongRows
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Middle
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.Nothing
import xyz.t3500000.tether.look.OverKeyboard
import xyz.t3500000.tether.look.Page
import xyz.t3500000.tether.look.RowButton
import xyz.t3500000.tether.look.SearchField
import xyz.t3500000.tether.look.Segments
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.TickRow
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.origin
import xyz.t3500000.tether.look.writtenInLine
import xyz.t3500000.tether.toast
import xyz.t3500000.tether.writeTo

/**
 * Something on the whole screen. It has a window of its own, which would lie
 * over a call too: it's away for as long as one covers the app.
 */
@Composable
fun WholeScreen(onClose: () -> Unit, content: @Composable () -> Unit) {
    if (LocalCovered.current) return
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        OverKeyboard()
        content()
    }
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
private fun marked(pieces: List<Piece>, colour: Color): AnnotatedString {
    val style = SpanStyle(colour, fontWeight = FontWeight.Bold)
    return buildAnnotatedString { pieces.forEach { if (it.hit) withStyle(style) { append(it.text) } else append(it.text) } }
}

/** A message that was searched for: whose, when, and the words. In the list of chats, the chat's name comes first. */
@Composable
internal fun HitRow(tether: Tether, hit: Hit, chat: Conversation?, onClick: () -> Unit) {
    val message = hit.message
    val sender = if (message.outgoing) "You" else message.senderUsername
    val name = chat?.title ?: message.senderUsername
    Row(
        Modifier.padding(horizontal = 8.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp))
            .clickable(onClickLabel = "show it in the chat", onClick = onClick).padding(horizontal = 10.dp, vertical = 8.dp),
        Arrangement.spacedBy(13.dp),
    ) {
        // Its words line up with the chats' above it.
        Box(Modifier.width(46.dp), Alignment.TopCenter) {
            Avatar(name, 38.dp, rememberPicture(tether, if (chat != null) pictureId(chat) else message.senderUserId))
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(1.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(chat?.title ?: sender, Modifier.weight(1f), style = hitName, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(briefTime(LocalContext.current, message.sentAt), Modifier.padding(start = 8.dp), Shade.faint, style = look(12.0))
            }
            val words = marked(hit.snippet, Hues.of(name).line)
            Text(
                // In a list of chats, whose words they are too, unless that's plain.
                if (chat != null && sender != chat.title) buildAnnotatedString { append("$sender: "); append(words) } else words,
                color = Shade.dim, style = look(14.0).writtenInLine, maxLines = 2, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

private val hitName = look(15.5, FontWeight.SemiBold)

/** One chat's messages, by the words in them. */
@Composable
fun SearchChatPage(tether: Tether, client: TetherClient, conversationId: String, onBack: () -> Unit, onShow: (String) -> Unit) {
    var search by rememberSaveable { mutableStateOf("") }
    // Null before anything was looked for.
    var hits by remember { mutableStateOf<List<Hit>?>(null) }
    val title = remember { runCatching { client.conversation(conversationId).title }.getOrDefault("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    LaunchedEffect(search) {
        if (search.isBlank()) {
            hits = null
            return@LaunchedEffect
        }
        // Not for every letter.
        delay(150)
        hits = withContext(Dispatchers.IO) { runCatching { client.search(search, conversationId, HITS) }.getOrDefault(emptyList()) }
    }
    Page("Search", onBack) { padding ->
        Column(Modifier.fillMaxSize()) {
            Above(padding) { SearchField(search, "Words in a message", Modifier.focusRequester(focus)) { search = it } }
            LongRows(padding, by = hits?.map { it.message.id }) {
                val found = hits
                when {
                    found == null -> item { Nothing("Search in $title", Sign.Search, "Find a message by the words in it.") }
                    found.isEmpty() -> item { Nothing("Nothing Found", Sign.Search, "No message here has “${search.trim()}” in it.") }
                    else -> items(found, key = { it.message.id }) { hit -> HitRow(tether, hit, null) { onShow(hit.message.id) } }
                }
            }
        }
    }
}

/** At most this many messages for one search. */
internal const val HITS = 200u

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
        Column(Modifier.fillMaxSize()) {
            Above(padding) {
                Segments(listOf("Photos", "Files", "Links"), pager.currentPage, Modifier.align(Alignment.CenterHorizontally).widthIn(max = 480.dp)) {
                    scope.launch { pager.animateScrollToPage(it) }
                }
            }
            HorizontalPager(pager, Modifier.fillMaxSize(), key = { it }) { page ->
                when (page) {
                    0 -> Photos(client, conversationId, padding, onHold = { holding = it }) { all, one -> viewing = all to one }
                    1 -> SharedFiles(client, conversationId, padding) { holding = it }
                    else -> Links(client, conversationId, padding, onShow)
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
        Sheet({ holding = null }) { close ->
            Bunch {
                RowButton("Show in Chat", Sign.MessageSquare) { close { onShow(message.id) } }
                RowButton("Forward…", Sign.Forward) { close { onForward(listOf(message.id)) } }
                if (attachment != null) {
                    RowButton("Save", Sign.Download) { close { save(listOf(attachment)) } }
                    RowButton("Share…", Sign.Share2) {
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
}

/** One of the three, once it has been read. Maybe there's nothing in it. */
@Composable
private fun <T> Read(paged: Paged<T>, padding: PaddingValues, kind: String, sign: Sign, content: @Composable (List<T>) -> Unit) {
    val all = paged.items
    Box(Modifier.fillMaxSize().melts(all?.isEmpty())) {
        if (all?.isEmpty() == true) Middle(padding) { Nothing("No $kind", sign, "Those sent in this chat show up here.") }
        else if (all != null) content(all)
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
    var wanted by mutableIntStateOf(0)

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

@Composable
private fun Photos(
    client: TetherClient, conversationId: String, padding: PaddingValues, onHold: (Message) -> Unit, onOpen: (List<Sight>, Sight) -> Unit,
) {
    val context = LocalContext.current
    val paged = rememberPaged(conversationId, Message::receivedAt) { client.shared(conversationId, SharedKind.MEDIA, it, Paged.PAGE.toUInt()) }
    Read(paged, padding, "Photos and Videos", Sign.Images) { messages ->
        val months = remember(messages) { messages.groupBy { monthName(context, it.sentAt) } }
        val direction = LocalLayoutDirection.current
        LazyVerticalGrid(
            GridCells.Adaptive(108.dp),
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(
                start = padding.calculateStartPadding(direction) + 3.dp, end = padding.calculateEndPadding(direction) + 3.dp,
                bottom = padding.calculateBottomPadding() + 3.dp,
            ),
            horizontalArrangement = Arrangement.spacedBy(3.dp),
            verticalArrangement = Arrangement.spacedBy(3.dp),
        ) {
            months.forEach { (month, those) ->
                item("month $month", { GridItemSpan(maxLineSpan) }) {
                    Heading(month, Modifier.padding(start = 12.dp, end = 12.dp, top = 12.dp, bottom = 4.dp))
                }
                items(those, key = { it.id }) { message ->
                    LaunchedEffect(Unit) { paged.showing(messages.indexOf(message)) }
                    val attachment = (message.body as MessageBody.Attachment).attachment
                    val sight = Sight(attachment, message)
                    Box(
                        Modifier.aspectRatio(1f).origin(sight.id, 5.dp).clip(RoundedCornerShape(5.dp)).background(Shade.higher)
                            .combinedClickable(onLongClickLabel = "open its menu", onLongClick = { onHold(message) }) {
                                // Too big to look at here: what can be done with it instead.
                                if (attachment.viewable) onOpen(sightsIn(messages), sight) else onHold(message)
                            },
                        contentAlignment = Alignment.Center,
                    ) { SmallPicture(client, attachment, "${attachment.spoken}, ${from(message)}") }
                }
            }
        }
    }
}

/** A picture or video filling a small square. What's `said` of it goes for those that can't be shown, too. */
@Composable
internal fun SmallPicture(client: TetherClient, attachment: Attachment, said: String = attachment.spoken) {
    val picture = if (attachment.viewable) rememberSmall(client, attachment) else null
    Box(Modifier.fillMaxSize().semantics { contentDescription = said }.melts(picture), Alignment.Center) {
        picture?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        if (attachment.mime.startsWith("video/")) PlayMark(size = 32.dp)
    }
}

@Composable
private fun SharedFiles(client: TetherClient, conversationId: String, padding: PaddingValues, onHold: (Message) -> Unit) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    /** The one that's on its way to another app, and how many percent of it are here. */
    var opening by remember { mutableStateOf<Attachment?>(null) }
    var here by remember { mutableStateOf<UByte?>(null) }
    LaunchedEffect(opening) {
        here = null
        val attachment = opening ?: return@LaunchedEffect
        delay(600)
        while (true) {
            here = client.downloaded(attachment)
            delay(200)
        }
    }
    val paged = rememberPaged(conversationId, Message::receivedAt) { client.shared(conversationId, SharedKind.FILES, it, Paged.PAGE.toUInt()) }
    Read(paged, padding, "Files", Sign.FileText) { messages ->
        LongRows(padding) {
            items(messages, key = { it.id }) { message ->
                LaunchedEffect(Unit) { paged.showing(messages.indexOf(message)) }
                val attachment = (message.body as MessageBody.Attachment).attachment
                val busy = opening?.fileId == attachment.fileId
                val size = size(attachment.size)
                SharedRow(
                    Sign.FileText, attachment.name,
                    here?.takeIf { busy }?.let { "$it% of $size" } ?: "$size · ${from(message)}",
                    busy, onMore = { onHold(message) },
                ) {
                    // A big one takes a while to get here: not twice.
                    if (opening == null) scope.launch {
                        opening = attachment
                        try { openFile(context, client, attachment) } finally { opening = null }
                    }
                }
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
private fun Links(client: TetherClient, conversationId: String, padding: PaddingValues, onShow: (String) -> Unit) {
    val uris = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboard.current
    var holding by remember { mutableStateOf<SharedLink?>(null) }
    val paged = rememberPaged<SharedLink>(conversationId, { it.message.receivedAt }) { client.sharedLinks(conversationId, it, Paged.PAGE.toUInt()) }
    Read(paged, padding, "Links", Sign.Link) { links ->
        LongRows(padding) {
            items(links.size) { index ->
                LaunchedEffect(Unit) { paged.showing(index) }
                val link = links[index]
                val address = link.url.substringAfter("://").removePrefix("www.").trimEnd('/')
                SharedRow(
                    Sign.Link, link.title ?: address,
                    if (link.title != null) "$address · ${from(link.message)}" else from(link.message),
                    onMore = { holding = link },
                ) { runCatching { uris.openUri(link.url) } }
            }
        }
    }
    holding?.let { link ->
        Sheet({ holding = null }) { close ->
            Bunch {
                RowButton("Show in Chat", Sign.MessageSquare) { close { onShow(link.message.id) } }
                RowButton("Copy Link", Sign.Copy) {
                    close { scope.launch { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Link", link.url))) } }
                }
            }
        }
    }
}

/** A file or a link: what it is, and whose. */
@Composable
private fun SharedRow(sign: Sign, name: String, detail: String, busy: Boolean = false, onMore: () -> Unit, onClick: () -> Unit) {
    val mine = LocalMine.current
    Row(
        Modifier.padding(horizontal = 8.dp).fillMaxWidth().clip(RoundedCornerShape(12.dp))
            .combinedClickable(onLongClickLabel = "open its menu", onLongClick = onMore, onClick = onClick)
            .padding(start = 10.dp, top = 7.dp, bottom = 7.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Box(Modifier.size(40.dp).background(mine.middle, RoundedCornerShape(10.dp)), Alignment.Center) {
            Icon(sign, null, tint = mine.line, across = 20.dp)
        }
        Column(Modifier.weight(1f)) {
            Text(name, style = look(15.5, FontWeight.Medium).writtenInLine, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            Text(detail, color = Shade.dim, style = look(13.0), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        // One that's here already opens at once.
        val slow by produceState(false, busy) { value = false; if (busy) { delay(300); value = true } }
        Box(Modifier.size(42.dp).melts(slow), Alignment.Center) {
            if (slow) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            else SignButton("More", Sign.EllipsisVertical, tint = Shade.dim, onClick = onMore)
        }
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
                toast(context, if (chosen.size == 1) "Sent to ${chosen.first().title}" else "Sent to ${chosen.size} chats")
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
        foot = {
            error?.let { Note(it, colour = Shade.bad) }
            Ticked(chosen.map { it.title })
            MainButton(
                if (chosen.size > 1) "Send to ${chosen.size}" else "Send", Modifier.fillMaxWidth(),
                enabled = chosen.isNotEmpty(), busy = busy, onClick = ::send,
            )
        },
    ) { padding ->
        Column(Modifier.fillMaxSize()) {
            Above(padding) { SearchField(search, "Search") { search = it } }
            val found = matching(chats.orEmpty(), search)
            LongRows(padding, by = found.map { it.id }) {
                items(found, key = { it.id }) { chat ->
                    val on = chosen.any { it.id == chat.id }
                    TickRow(chat.title, rememberPicture(tether, pictureId(chat)), on, enabled = !busy) {
                        chosen = if (on) chosen.filter { it.id != chat.id } else chosen + chat
                    }
                }
                if (found.isEmpty() && search.isNotBlank()) item(key = "nobody") { NobodyFound(search) }
            }
        }
    }
}
