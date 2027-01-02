package xyz.t3500000.tether.ui

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.key
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import xyz.t3500000.tether.Files
import xyz.t3500000.tether.Outgoing
import xyz.t3500000.tether.Photos
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.CustomEmoji
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.emojisIn
import xyz.t3500000.tether.core.fewEmoji
import xyz.t3500000.tether.core.pastedAsFile
import xyz.t3500000.tether.look.Ask
import xyz.t3500000.tether.look.Below
import xyz.t3500000.tether.look.ChatDivider
import xyz.t3500000.tether.look.Climb
import xyz.t3500000.tether.look.Count
import xyz.t3500000.tether.look.Eases
import xyz.t3500000.tether.look.Fading
import xyz.t3500000.tether.look.Glide
import xyz.t3500000.tether.look.Ground
import xyz.t3500000.tether.look.Hops
import xyz.t3500000.tether.look.HopsAir
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.InSight
import xyz.t3500000.tether.look.LocalCovered
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.LocalPageNow
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.OutFromBehind
import xyz.t3500000.tether.look.QUICK
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Ringed
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.Strand
import xyz.t3500000.tether.look.Written
import xyz.t3500000.tether.look.climbs
import xyz.t3500000.tether.look.liftedBy
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.over
import xyz.t3500000.tether.look.same
import xyz.t3500000.tether.look.staysPut
import xyz.t3500000.tether.look.title
import xyz.t3500000.tether.look.writtenInLine
import xyz.t3500000.tether.toast

@Composable
internal fun Chat(
    tether: Tether,
    client: TetherClient,
    conversationId: String,
    openings: Openings,
    /** A message to show, wherever in the chat it is, */
    goTo: String?,
    /** and it's been shown. */
    onThere: () -> Unit,
    /** The list of chats stays beside it: there's no way back to it. */
    beside: Boolean,
    onBack: () -> Unit,
    onDetails: () -> Unit,
    onForward: (List<String>) -> Unit,
    onReport: (userId: String, messageId: String?) -> Unit,
    onCall: (Boolean) -> Unit,
    onJoin: (String, Boolean) -> Unit,
) {
    val page = LocalPageNow.current
    val opening = remember(conversationId) { openings.take(conversationId) }
    // As the list has it, so its name and picture are there at once.
    var conversation by remember { mutableStateOf(opening?.conversation ?: tether.chats.value?.firstOrNull { it.id == conversationId }) }
    /** Its messages have been read. */
    var loadedOnce by remember(conversationId) { mutableStateOf(opening != null) }
    val cameIn = remember(conversationId) { System.currentTimeMillis() }
    var messages by remember { mutableStateOf(opening?.messages.orEmpty()) }
    /** How many messages to show: more load as you scroll up to the oldest. */
    var limit by remember(conversationId) { mutableStateOf(opening?.asked ?: Opening.FEW) }
    /** How many were asked for when those that are here came. */
    var asked by remember(conversationId) { mutableStateOf(limit) }
    /** What's being written. */
    val field = remember(conversationId) { TextFieldState(tether.drafts.value[conversationId]?.text ?: "") }
    var error by remember { mutableStateOf<String?>(null) }
    var typing by remember { mutableStateOf(opening?.typing.orEmpty()) }
    /** The message that was being written until it came. */
    var typed by remember(conversationId) { mutableStateOf<String?>(null) }
    var replyingTo by remember(conversationId) { mutableStateOf(opening?.answered) }
    /** What the draft answers, until it's been looked up. */
    var draftAnswers by remember(conversationId) {
        mutableStateOf(tether.drafts.value[conversationId]?.replyTo.takeIf { opening?.answered == null })
    }
    /** How many times Reply was chosen. */
    var replies by remember(conversationId) { mutableIntStateOf(0) }
    fun keepDraft() = tether.keepDraft(conversationId, field.text.toString(), replyingTo?.id ?: draftAnswers)
    /** The message being changed, where it is in the chat. */
    var editing by remember(conversationId) { mutableStateOf<Message?>(null) }
    /** Where messages are written, and whether one was when that began: then it goes on there. */
    val writer = remember(conversationId) { FocusRequester() }
    var wrote by remember(conversationId) { mutableStateOf(false) }
    /** To delete for everyone, once that's been confirmed: a message, or all of an album. */
    var deleting by remember(conversationId) { mutableStateOf<List<Message>>(emptyList()) }
    /** The picture or video on the whole screen, and those to swipe to. */
    var viewing by remember(conversationId) { mutableStateOf<Pair<List<Sight>, Sight>?>(null) }
    /** The first message you hadn't read when you came in: the line over it stays while you're here. */
    var newFrom by remember(conversationId) { mutableStateOf(opening?.newFrom) }
    /** When somebody came here, or came back, until something unread has been found. */
    var cameBack by remember(conversationId) { mutableStateOf<Long?>(cameIn) }
    /** The newest message when you were last at the bottom: what came after it is counted on the way down. */
    var lastSeen by remember(conversationId) { mutableStateOf(opening?.lastSeen) }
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
        if (pastedAsFile(field.text.toString(), shared.text)) {
            picks.addText(shared.text)
        } else if (shared.text.isNotBlank()) {
            field.setTextAndPlaceCursorAtEnd(listOf(field.text, shared.text).filter { it.isNotBlank() }.joinToString("\n"))
        }
        picks.add(shared.files)
    }
    /** The message that what's being sent answers; the next one doesn't. */
    fun answered(): Message? = replyingTo.also { replyingTo = null }

    /** What couldn't be sent, back where it was written: why it couldn't stands there until it's changed. */
    var back by remember(conversationId) { mutableStateOf<String?>(null) }
    fun giveBack(text: String, answered: Message?) {
        back = listOf(text, field.text).filter { it.isNotBlank() }.joinToString("\n")
        field.setTextAndPlaceCursorAtEnd(back.orEmpty())
        if (replyingTo == null) replyingTo = answered
        keepDraft()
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
    val climb = remember(conversationId) { Climb(list, scope) }
    val written = remember(conversationId) { Written() }
    /** What you've said here, but isn't stored yet. */
    var coming by remember(conversationId) { mutableStateOf(emptyList<Message>()) }
    /** Something couldn't be sent: is it in the chat all the same? */
    val again = remember(conversationId) { MutableSharedFlow<Unit>(extraBufferCapacity = 1) }
    /** The message just jumped to from a reply, outlined for a moment. */
    var highlighted by remember { mutableStateOf<String?>(null) }

    /** What was sent before somebody came back is new, also when it only gets here after them. */
    suspend fun findNew() {
        val since = cameBack ?: return
        val first = withContext(Dispatchers.IO) {
            runCatching { client.firstUnread(conversationId)?.let { client.message(conversationId, it) } }.getOrNull()
        } ?: return
        cameBack = null
        if (first.receivedAt < since) newFrom = first.id
    }

    // Under a page about it, it gets the name it's given there, and the colours, before it's to be seen again.
    LaunchedEffect(conversationId) {
        tether.chats.collect { all ->
            if (page?.onTop == false) all?.firstOrNull { it.id == conversationId }?.let { conversation = it }
        }
    }
    // Under a call nobody sees it.
    val covered = LocalCovered.current
    DisposableEffect(conversationId, covered) {
        if (!covered) tether.visibleConversation.value = conversationId
        onDispose {
            if (tether.visibleConversation.value == conversationId) tether.visibleConversation.value = null
        }
    }
    LifecycleStartEffect(conversationId, covered) {
        if (!covered) {
            tether.notifications.clearMessages(conversationId)
            // Here again, from another app or from a call over it: what came
            // meanwhile is in it already, and read now.
            if (loadedOnce) {
                cameBack = System.currentTimeMillis()
                val finds = scope.launch { findNew() }
                InSight.waitFor(finds)
                scope.launch {
                    finds.join()
                    tether.seen(conversationId)
                }
            }
        }
        onStopOrDispose { }
    }
    DisposableEffect(conversationId) {
        onDispose {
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
            if (it.isNotEmpty() && it != back) { error = null; picks.error = null }
            launch { runCatching { client.setTyping(conversationId, it.isNotEmpty()) } }
        }
    }
    /** Which rows these make, with nothing before them once it's fewer than were asked for. */
    fun rowsOf(messages: List<Message>) = shownMessages(messages, newFrom, all = messages.size < asked.toInt())
    /** The rows there are, and what they were made of. Many of them aren't made while the screen waits for it. */
    val made = remember(conversationId) { Made(opening) }
    val rows = remember(messages, newFrom, asked) { made.of(messages, newFrom, asked) }
    /** On the way down to what just came in. */
    var following by remember { mutableStateOf(false) }
    /** Sent, but not among the messages yet. Until then where it was written stays as high as it was: both are one movement. */
    var onItsWay by remember(conversationId) { mutableStateOf(false) }
    LaunchedEffect(onItsWay) {
        if (onItsWay) delay(if (climb.hops.waiting != null) LONGER else PATIENCE)
        onItsWay = false
        climb.giveUp()
        // By then they've come to where they've set out for.
        delay(1000)
        picks.left()
    }
    // Well up from the newest message: past a few of them, or half a screen into a tall one.
    val away by remember {
        derivedStateOf {
            !following && (list.firstVisibleItemIndex > 2 || list.firstVisibleItemScrollOffset > list.layoutInfo.viewportSize.height / 2)
        }
    }
    var opened by remember(conversationId) { mutableStateOf(false) }
    val screen = LocalResources.current.displayMetrics.heightPixels
    val density = LocalDensity.current
    /** How high the list is that one sees. */
    fun room() = with(density) { (list.layoutInfo.viewportSize.height - HIDDEN.roundToPx()).takeIf { it > 0 } ?: screen }
    /** Goes to where it opens, in a list that high: near the top is where you left off, or a third below it what's looked for. */
    fun openAt(opening: Opening, high: Int) {
        if (opening.at == 0) return
        list.requestScrollToItem(opening.at, -(if (opening.found) high / 3 else high - with(density) { 160.dp.roundToPx() }))
    }
    /** From so far above the end of the chat what's sent still flies there. */
    val nearly = with(density) { 30.dp.toPx() }

    /** The files that have been waiting are in the chat now, in that row, and set out for it. */
    fun setOut(row: ShownMessage, flies: Boolean) {
        val waiting = climb.hops.waiting ?: return
        val air = climb.hops.air
        val files = row.all.mapNotNull { message -> (message.body as? MessageBody.Attachment)?.attachment?.let { message.id to it } }
        val from = files.associate { (id, file) ->
            val tile = waiting.tiles[id]
            tile?.shows?.let { showAs(file, it) }
            id to tile?.let { air?.let(tile::spot) }
        }
        if (!flies || Looks.still || from.values.all { it == null }) return climb.giveUp()
        climb.hops.waiting = null
        val (pictures, others) = files.partition { (_, file) -> file.viewable }
        val alone = buildMap { for ((id) in others) from[id]?.let { put(id, it) } }
        climb.hops.start(row.id, Hops.Hop(waiting.words, waiting.answered, pictures.map { from[it.first] }, alone))
    }
    LaunchedEffect(conversationId, limit) {
        suspend fun reload() {
            if (!loadedOnce) {
                // It wasn't there in time.
                val late = openings.wait(conversationId, goTo)
                page?.rest()
                if (late != null && late.conversation.id == conversationId) {
                    made.keep(late)
                    openAt(late, room())
                    newFrom = late.newFrom
                    lastSeen = late.lastSeen
                    conversation = late.conversation
                    messages = late.messages
                    typing = late.typing
                    asked = late.asked
                    limit = maxOf(limit, asked)
                    loadedOnce = true
                }
            }
            page?.rest()
            val many = limit
            val shown = messages
            val new = newFrom
            val said = coming
            val (loaded, stored, all) = withContext(Dispatchers.IO) {
                runCatching {
                    client.conversation(conversationId).let { conversation ->
                        val stored = client.messages(conversation.id, null, many).asReversed().keeping(shown) { it.id }
                        val all = stored.under(said)
                        made.next(all, new, many)
                        Triple(conversation, stored, all)
                    }
                }.getOrNull()
            } ?: return
            // It's part of another by now. Not in the middle of a voice message.
            if (loaded.id != conversationId && recorder == null) {
                keepDraft()
                return tether.goOnIn(loaded.id, conversationId)
            }
            page?.rest()
            // More may have been said meanwhile.
            val newest = if (coming === said) all else stored.under(coming)
            coming = coming.filter { one -> stored.none { it.id == one.id } }
            // Before they're in the list: several at once push it well up.
            if (opened && newest.isNotEmpty() && newest.first().id != messages.firstOrNull()?.id) {
                val files = newest.takeWhile { it.id != messages.firstOrNull()?.id }.filter { climb.hops.waiting?.tiles?.contains(it.id) == true }
                if (newest.first().outgoing && (climb.hops.waiting == null || files.isNotEmpty())) onItsWay = false
                val ends = climb.ends(nearly)
                val climbs = !away && climb.begin()
                if (!away && !climbs) following = true
                if (files.isNotEmpty()) setOut(made.of(newest, newFrom, many).first(), climbs && ends)
                val from = newest.first().senderUsername
                typed = newest.first().id.takeIf { typing.singleOrNull() == from }
                typing = typing - from
            }
            conversation = loaded
            messages = newest
            asked = many
            loadedOnce = true
            findNew()
            tether.seen(conversationId)
        }
        launch {
            tether.events.filter { it is Event.Typing && it.conversationId == conversationId }.conflate().collect {
                suspend fun types() = withContext(Dispatchers.IO) { client.typing(conversationId) }
                // When somebody doesn't any more, that's mostly because what they've written is here: it takes the place of
                // the line that said so, unless it's long in coming.
                if (types().size < typing.size) delay(HOLD)
                typing = types()
            }
        }
        // Once for all that came in meanwhile, and first for what did before anybody listened.
        val news = tether.events.onSubscription { emit(Event.ConversationsChanged) }.filter { event ->
            when (event) {
                is Event.Message -> event.message.conversationId == conversationId
                is Event.MessageChanged -> event.conversationId == conversationId
                is Event.Seen -> event.conversationId == conversationId
                is Event.ConversationsChanged -> true
                else -> false
            }
        }
        merge(news, again).conflate().collect { reload() }
    }
    // The rest once the page has come in, so that nothing gets in its way.
    LaunchedEffect(conversationId) {
        page?.rest()
        snapshotFlow { loadedOnce }.first { it }
        delay(AFTER)
        limit = maxOf(limit, PAGE)
        // Pictures and videos further up are here before you scroll to them.
        runCatching { client.fetchMedia(conversationId) }
    }
    // Near the oldest message shown, the ones before it load.
    LaunchedEffect(conversationId) {
        snapshotFlow { Triple(list.layoutInfo.visibleItemsInfo.lastOrNull()?.index, list.layoutInfo.totalItemsCount, messages.size) }
            .collect { (oldestVisible, rows, shown) ->
                if (oldestVisible != null && limit >= PAGE && shown >= limit.toInt() && oldestVisible >= rows - 20) limit += PAGE
            }
    }
    LaunchedEffect(conversationId, messages.firstOrNull()?.id) {
        val newest = messages.firstOrNull() ?: return@LaunchedEffect
        // It opens where it should by itself.
        if (!opened) {
            opened = true
            return@LaunchedEffect
        }
        // Not while reading further up, unless you sent it.
        if (newest.outgoing) {
            onItsWay = false
            newFrom = null
            following = true
        }
        if (!following) return@LaunchedEffect
        try {
            list.glideDown()
        } finally {
            // Not when another one came in meanwhile: then it goes on.
            if (isActive) following = false
        }
    }
    LaunchedEffect(away, messages.firstOrNull()?.id) { if (!away) lastSeen = messages.firstOrNull()?.id }
    /** A message is being changed, or was until a moment ago: it gets higher and lower by itself, and those over it just go along. */
    var changing by remember(conversationId) { mutableStateOf(false) }
    /** Its box is only just coming, and gets its place below. */
    var opens by remember(conversationId) { mutableStateOf(false) }
    /** The chat was at its end when that began, and no finger has moved it since. */
    var returns by remember(conversationId) { mutableStateOf(false) }
    fun edit(message: Message) {
        if (editing == null) returns = !list.canScrollBackward
        replyingTo = null
        opens = true
        editing = message
        // Where that's lower than what's there now, no more of it may be under the edge than there is: otherwise the list
        // would go on to older messages.
        val row = list.layoutInfo.visibleItemsInfo.find { it.key == message.id } ?: return
        val least = with(density) { if (message.link == null) editedLine.roundToPx() * EDITED else BOX.roundToPx() }
        if (-row.offset > least) list.requestScrollToItem(row.index, least)
    }
    // It comes into view, so its box can take the cursor, and stays there as the keyboard comes up.
    LaunchedEffect(editing?.id) {
        val index = editing?.let { rowsOf(messages).showing(it.id, messages) } ?: -1
        if (index < 0) {
            if (returns) launch { list.glideDown() }
            returns = false
            opens = false
            delay(PATIENCE)
            changing = false
            return@LaunchedEffect
        }
        changing = true
        val key = rowsOf(messages)[index].id
        val hidden = with(density) { HIDDEN.roundToPx() }
        try {
            if (list.layoutInfo.visibleItemsInfo.none { it.key == key }) list.animateScrollToItem(index)
            list.keepInView(key, hidden)
        } finally {
            opens = false
        }
        // And stays there with another line in it, or a list of emojis over that.
        snapshotFlow { list.layoutInfo.visibleItemsInfo.find { it.key == key }?.size }.collect { list.keepInView(key, hidden) }
    }
    LaunchedEffect(editing != null) {
        if (editing != null) list.interactionSource.interactions.collect { if (it is DragInteraction.Start) returns = false }
    }
    LaunchedEffect(list) {
        list.interactionSource.interactions.collect { if (it is DragInteraction.Start) climb.grabbed() }
    }
    /** If it has been stored all the same it's in the chat as "Not sent", to try again there. */
    suspend fun notSent(id: String, text: String, answered: Message?, failure: Exception) {
        val stored = withContext(Dispatchers.IO) { runCatching { client.message(conversationId, id) }.getOrNull() }
        coming = coming.filter { it.id != id }
        again.tryEmit(Unit)
        error = failure.message
        if (stored == null) giveBack(text, answered)
    }

    /** Your own message is there at once, and its words fly there from where you've written them. It has yet to be stored. */
    fun say(text: String, made: List<CustomEmoji>, answered: Message?, words: Hops.Start?, quote: Hops.Start?) {
        val message = saying(text, conversationId, tether.me.value ?: client.account(), messages.firstOrNull(), answered, made)
        val ends = climb.ends(nearly)
        val climbs = climb.begin()
        when {
            Looks.still -> {}
            climbs && ends && words != null && !isHigh(text) ->
                climb.hops.start(message.id, Hops.Hop(words, (quote ?: words).takeIf { answered != null }))
            else -> words?.before?.let(climb::fade)
        }
        coming = listOf(message) + coming
        newFrom = null
        messages = listOf(message) + messages
        scope.launch {
            try {
                client.sendReply(conversationId, text, answered?.id, message.id)
            } catch (stopped: CancellationException) {
                throw stopped
            } catch (failure: Exception) {
                notSent(message.id, text, answered, failure)
            }
        }
    }

    /** So long that it goes as a file. */
    fun sendLong(text: String, answered: Message?) {
        val id = newId()
        onItsWay = true
        scope.launch {
            try {
                client.sendReply(conversationId, text, answered?.id, id)
            } catch (stopped: CancellationException) {
                throw stopped
            } catch (failure: Exception) {
                notSent(id, text, answered, failure)
            }
        }
    }

    /**
     * Files go in the order they were picked, and are shown together. What's written goes with them, as their caption, right
     * under them all. They're in the chat a moment later, and fly there from where they were picked.
     */
    fun sendPicked(text: String, answered: Message?, words: Hops.Start?, quote: Hops.Start?) {
        val ids = picks.ready.map { newId() }
        val tiles = ids.zip(picks.ready).mapNotNull { (id, one) -> written.tiles[one]?.let { id to it } }.toMap()
        climb.giveUp()
        climb.hops.waiting = Hops.Waiting(tiles, words, quote)
        onItsWay = true
        val picked = picks.take()
        scope.launch {
            try {
                client.sendFiles(conversationId, picked.map(Outgoing::toSend), text.takeIf { it.isNotEmpty() }, answered?.id, ids)
            } catch (stopped: CancellationException) {
                // They go on without this screen.
                throw stopped
            } catch (failure: Exception) {
                error = failure.message ?: "Couldn't send the file."
                if (picks.giveBack(picked)) {
                    climb.hops.waiting = null
                    onItsWay = false
                    giveBack(text, answered)
                }
            }
        }
    }
    // Any of its messages, however far back: what's between is loaded.
    val inCall = tether.calls.activeOrJustLeft.collectAsStateWithLifecycle(remember { tether.calls.active.value }).value?.callId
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
        val shown = rowsOf(messages)
        val index = shown.showing(id, messages)
        if (index < 0) return
        // The list has it once it's laid out again.
        snapshotFlow { list.layoutInfo.totalItemsCount }.first { it > index }
        // Some way up, with what came before and after it around it.
        if (abs(index - list.firstVisibleItemIndex) > 40) list.scrollToItem(index, -room() / 3) else list.animateScrollToItem(index, -room() / 3)
        val row = shown[index].id
        highlighted = row
        delay(1800)
        if (highlighted == row) highlighted = null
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
        // First of all this: with its box the keyboard goes.
        if (editing != null && wrote) runCatching { writer.requestFocus() }
        wrote = false
        editing = null
    }
    fun saveEdit(message: Message, text: String) {
        val changed = text.trim()
        if (changed.isEmpty() || changed == (message.body as? MessageBody.Text)?.text) return stopEditing()
        scope.launch {
            // Its box goes once the message says what's new: before, its old words would come up for a moment. What can't be saved stays in it.
            val said = launch {
                withTimeoutOrNull(PATIENCE) {
                    snapshotFlow { messages }.first { all -> all.any { it.id == message.id && (it.body as? MessageBody.Text)?.text == changed } }
                }
                if (editing?.id == message.id) stopEditing()
            }
            runCatching { client.editMessage(conversationId, message.id, changed) }.onFailure {
                said.cancel()
                error = it.message
            }
        }
    }
    val call by rememberUpdatedState(onCall)
    val join by rememberUpdatedState(onJoin)
    val forward by rememberUpdatedState(onForward)
    val report by rememberUpdatedState(onReport)
    val keep by rememberUpdatedState(save)
    val actions = remember(conversationId) {
        fun each(ids: List<String>, act: suspend (String) -> Unit) = tether.finishing {
            ids.forEach { id -> runCatching { act(id) }.onFailure { error = it.message } }
        }
        RowActions(
            quote = { id -> scope.launch { show(id) } },
            react = { message, emoji ->
                scope.launch { runCatching { client.react(conversationId, message.id, emoji) }.onFailure { error = it.message } }
            },
            reply = { message ->
                stopEditing()
                replyingTo = message
                replies++
            },
            forward = { forward(it) },
            edit = ::edit,
            saveEdit = ::saveEdit,
            cancelEdit = ::stopEditing,
            delete = { deleting = it },
            save = { keep(it) },
            share = ::share,
            resend = { ids -> each(ids) { client.resend(conversationId, it) } },
            discard = { ids -> each(ids) { client.deleteMessage(conversationId, it) } },
            report = { report(it.senderUserId, it.id) },
            join = { id, video -> join(id, video) },
            callBack = { call(it) },
        )
    }
    /** What came while you're here, and has been seen coming. */
    val came = remember(conversationId) { mutableSetOf<String>() }
    looking?.let { item -> PickedPreview(item) { looking = null } }
    viewing?.let { (all, one) ->
        val active = conversation?.state == ConversationState.ACTIVE
        Viewer(client, all, one, save, onForward = if (active) ({ viewing = null; onForward(listOf(it.id)) }) else null) { viewing = null }
    }
    if (deleting.isNotEmpty()) {
        Ask(
            if (deleting.size > 1) "Delete all ${deleting.size} for everyone?" else "Delete for everyone?", "Delete", ready = true, danger = true,
            onCancel = { deleting = emptyList() },
            onAction = {
                val ids = deleting.map { it.id }
                deleting = emptyList()
                if (editing?.id in ids) stopEditing()
                if (replyingTo?.id in ids) replyingTo = null
                tether.finishing {
                    ids.forEach { id -> runCatching { client.deleteMessage(conversationId, id) }.onFailure { error = it.message } }
                }
            },
        ) { Text("${if (deleting.size > 1) "They disappear" else "It disappears"} for everyone in this conversation.") }
    }
    val current = conversation
    val group = current?.kind == ConversationKind.GROUP
    val you = tether.me.collectAsStateWithLifecycle().value ?: remember(client) { client.account() }
    val me = you.username
    val names = remember(current?.members, me) { Names(if (group) current!!.members.map { it.username } + me else emptyList(), me) }
    CompositionLocalProvider(
        LocalNames provides names,
        LocalViewer provides { sight ->
            // A link's picture isn't among the chat's own.
            viewing = (if (sight.message == null) listOf(sight) else sightsIn(messages.asReversed())) to sight
        },
    ) {
    val hue = Hues.of(current?.title ?: "")
    val active = current?.state == ConversationState.ACTIVE
    Column(
        // Nobody touches it while they listen or talk.
        (if (Playback.voicePlaying || recorder != null) Modifier.keepScreenOn() else Modifier).fillMaxSize().background(Shade.ground),
    ) {
        // What the others are on without you. A group's is joined with the microphone only, whatever it began as.
        val going = current?.ongoingCall?.callId?.takeIf { it != inCall }
        val filmed = !group && (messages.firstOrNull { it.body is MessageBody.Call }?.body as? MessageBody.Call)?.video == true
        Head(tether, current, if (typing.isEmpty()) null else typingText(typing, group), hue, beside, going to active, onBack, onDetails) {
            if (!active) return@Head
            if (going != null) {
                MainButton("Join Call", Modifier.padding(horizontal = 6.dp), Sign.Phone, hue, small = true) { onJoin(going, filmed) }
            } else {
                Box(
                    Modifier.size(44.dp).padding(2.dp).clip(RoundedCornerShape(11.dp)).background(hue.middle)
                        .clickable(role = Role.Button) { onCall(false) },
                    Alignment.Center,
                ) { Icon(Sign.Phone, "Call", tint = hue.line, across = 20.dp) }
                SignButton("Video Call", Sign.Video, room = 44.dp, tint = hue.soft) { onCall(true) }
            }
        }
        Box(Modifier.fillMaxSize()) {
        // The line and what's beside it, and you at its end, are as far from a camera at the side.
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))) {
        OfflineBar(tether)
        OutFromBehind(current?.warning) { Warning(it) }
        Box(Modifier.fillMaxWidth().weight(1f).clipToBounds()) {
        // Newest first: the one before a message is the next one in the list.
        val newestMine = messages.firstOrNull { it.outgoing }?.id
        val ids = remember(messages, current?.members, you) {
            messages.associate { it.senderUsername to it.senderUserId } + current?.members.orEmpty().associate { it.username to it.userId } + (me to you.userId)
        }
        val now = same(RowsNow(group, me, ids, active, inCall))
        val placed = remember(conversationId) { arrayOf(opening == null) }
        LazyColumn(
            Modifier.fillMaxWidth().climbs(climb, rows, HIDDEN) { high ->
                if (!placed[0]) opening?.let { openAt(it, high) }
                placed[0] = true
            },
            state = list,
            reverseLayout = true,
            contentPadding = PaddingValues(top = HIDDEN + 12.dp, bottom = Strand.END.dp),
        ) {
            itemsIndexed(rows, key = { _, row -> row.id }, contentType = { _, row -> row.message.body::class }) { index, row ->
                val message = row.message
                val oldest = index == rows.lastIndex
                // A picture covers the end of the line that comes down to it.
                val below = remember { Below { climb.about }.also { climb.rows[row.id] = it } }
                val places = if (changing || editing != null || climb.goes || Looks.jumps) null else placing
                // Not again when it comes back into view.
                val fresh = remember { message.sentAt > cameIn && came.add(row.id) && !Looks.jumps }
                Column(
                    Modifier.zIndex(-index.toFloat()).animateItem(fadeInSpec = null, placementSpec = places)
                        // The very first one with its line.
                        .appearing(remember { fresh && oldest }).liftedBy(below).staysPut { opens },
                ) {
                    var mark by remember { mutableStateOf<ShownMessage?>(null) }
                    if (row.marked) mark = row
                    mark?.let { marked ->
                        // Once it's gone it fades where it was, while what's over it comes closer.
                        val there = if (row.marked) Modifier.over(below) else {
                            Modifier.fillMaxWidth().height(0.dp).wrapContentHeight(Alignment.Bottom, unbounded = true).disappearing { mark = null }
                        }
                        ChatDivider(
                            if (marked.day) dayName(context, message.sentAt) else null, marked.new,
                            if (message.outgoing) LocalMine.current else Hues.of(message.senderUsername),
                            row.marks, oldest, { below.mark = it }, there,
                        )
                    }
                    if (!row.marked) below.mark = null
                    MessageRow(
                        tether, client, row, now,
                        showSeen = row.all.any { it.id == newestMine },
                        highlighted = highlighted == row.id,
                        editing = editing?.id == row.id,
                        fresh = fresh,
                        typed = remember { typed == row.id && !row.marked },
                        oldest = oldest,
                        below = below,
                        hop = climb.hops[row.id],
                        actions = actions,
                    )
                    // They stay where they are while the chat goes up.
                    if (index == 0) WhoTypes(tether, typing, ids, Modifier.graphicsLayer {
                        translationY = -climb.under
                        alpha = climb.aside
                    })
                }
            }
        }
        androidx.compose.animation.AnimatedVisibility(
            loadedOnce && messages.isEmpty() && active, Modifier.align(Alignment.Center), enter = fadeIn(), exit = fadeOut(tween(150)),
        ) {
            Column(Modifier.padding(horizontal = 64.dp), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
                val to = current?.title.orEmpty()
                Ringed(to, 92.dp, rememberPicture(tether, current?.let(::pictureId)), Modifier.padding(bottom = 8.dp), 4.dp, 3.dp)
                Text(to, textAlign = TextAlign.Center, style = title(22.0))
                Text("Say hello. Only the people in this chat can read it.", color = Shade.dim, textAlign = TextAlign.Center, style = look(15.0))
            }
        }
        ScrolledDay(list, away, Modifier.align(Alignment.TopCenter)) { index -> rows.getOrNull(index)?.message?.sentAt }
        val missed = if (away) messages.takeWhile { it.id != lastSeen }.count { !it.outgoing } else 0
        // Not over the button that saves what's changed.
        Down(away && editing == null, missed, Modifier.align(Alignment.BottomEnd)) {
            scope.launch { list.glideDown() }
        }
        }
        // One glides into the other, and the chat along with it.
        Eases(Modifier.fillMaxWidth()) {
        when (current?.state) {
            ConversationState.REQUEST -> RequestBar(tether, current, client, onAccepted = {
                scope.launch { conversation = withContext(Dispatchers.IO) { client.conversation(conversationId) } }
            }, onDeclined = onBack, onReport = { report(it, null) })
            ConversationState.LEFT -> LeftBar(current, client, onDeleted = onBack)
            else -> Composer(
                tether = tether,
                client = client,
                you = you,
                field = field,
                error = picks.error ?: error,
                picks = picks,
                onLook = { looking = it },
                begun = messages.isNotEmpty(),
                enabled = current != null,
                to = current?.title,
                people = if (group) current!!.members else emptyList(),
                replyingTo = replyingTo,
                focus = writer,
                replies = replies,
                onLeft = { if (editing == null) wrote = it },
                waits = { onItsWay },
                written = written,
                climb = climb,
                onCancelReply = { replyingTo = null },
                onEditLast = {
                    messages.firstOrNull { editable(it) }?.let { wrote = true; edit(it) }
                },
                recorder = recorder,
                onRecord = {
                    val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
                        PackageManager.PERMISSION_GRANTED
                    if (granted) startRecording() else askMicrophone.launch(Manifest.permission.RECORD_AUDIO)
                },
                onCancelRecording = { recorder?.cancel(); recorder = null },
                onSendRecording = {
                    val finished = recorder ?: return@Composer
                    recorder = null
                    scope.launch {
                        val recording = withContext(Dispatchers.IO) { finished.finish() }
                        if (recording == null) {
                            error = "Too short to send."
                            return@launch
                        }
                        val reply = answered()
                        keepDraft()
                        try {
                            val long = recording.milliseconds.toULong()
                            client.sendVoice(conversationId, recording.bytes, finished.mime, long, recording.moments, reply?.id)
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
                    // As a file it takes a little longer, and looks another way.
                    val long = text.toByteArray().size > MOST
                    val made = emojisIn(text, tether.emojis.own.value)
                    val large = fewEmoji(text, made)
                    val words = if (text.isEmpty() || long) null
                    else written.words(climb.hops.air, plain = !large && plain(text, names.people, made), large = large, made = made.isNotEmpty())
                    val quote = replyingTo?.let { written.answered(climb.hops.air) }
                    val picked = picks.ready.isNotEmpty()
                    if (picked || text.isNotEmpty()) {
                        // Why it couldn't be sent the last time, for one.
                        error = null
                        picks.error = null
                        val answering = answered()
                        field.clearText()
                        keepDraft()
                        when {
                            picked -> sendPicked(text, answering, words, quote)
                            long -> sendLong(text, answering)
                            else -> say(text, made, answering, words, quote)
                        }
                    }
                },
            )
        }
        }
        }
        HopsAir(climb.hops, Modifier.matchParentSize())
        }
    }
    }
}

/** The rows of a chat, made of its messages where those are read. */
private class Made(opening: Opening?) {
    private class Set(val rows: List<ShownMessage>, val messages: List<Message>, val newFrom: String?, val asked: UInt)

    @Volatile private var last = opening?.let { Set(it.rows, it.messages, it.newFrom, it.asked) }
    @Volatile private var next: Set? = null

    fun keep(opening: Opening) {
        next = Set(opening.rows, opening.messages, opening.newFrom, opening.asked)
    }

    /** Makes those that will be asked for in a moment. */
    fun next(messages: List<Message>, newFrom: String?, asked: UInt) {
        next = make(messages, newFrom, asked)
    }

    private fun make(messages: List<Message>, newFrom: String?, asked: UInt): Set {
        val before = last?.rows.orEmpty()
        val rows = shownMessages(messages, newFrom, all = messages.size < asked.toInt()).bendingLike(before).keeping(before) { it.id }
        return Set(rows, messages, newFrom, asked)
    }

    fun of(messages: List<Message>, newFrom: String?, asked: UInt): List<ShownMessage> {
        fun Set.fit() = this.messages === messages && this.newFrom == newFrom && this.asked == asked
        return (last?.takeIf { it.fit() } ?: next?.takeIf { it.fit() } ?: make(messages, newFrom, asked)).also { last = it }.rows
    }
}

private fun typingText(typing: List<String>, group: Boolean): String = when {
    !group -> "typing…"
    typing.size == 1 -> "${typing[0]} is typing…"
    typing.size == 2 -> "${typing[0]} and ${typing[1]} are typing…"
    else -> "Several people are typing…"
}

/** Who it's with, and the way back, to what there is about them, and to a call. */
@Composable
private fun Head(
    tether: Tether,
    chat: Conversation?,
    typing: String?,
    hue: Hue,
    beside: Boolean,
    /** When that's another, so are the [buttons]. */
    by: Any?,
    onBack: () -> Unit,
    onDetails: () -> Unit,
    buttons: @Composable RowScope.() -> Unit,
) {
    val above = WindowInsets.statusBars
    val freed = LocalFreed.current
    Row(
        Modifier.fillMaxWidth().drawBehind {
            val high = above.getTop(this).toFloat()
            drawRect(hue.low, Offset(0f, -high), Size(size.width, high), alpha = freed())
        }.melts(hue).background(hue.low)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .heightIn(min = 60.dp).padding(start = 4.dp, end = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (!beside) SignButton("Back", Sign.ArrowLeft, across = 23.dp, room = 44.dp, tint = hue.soft, onClick = onBack)
        Row(
            Modifier.weight(1f).clip(RoundedCornerShape(12.dp))
                .clickable(enabled = chat != null, onClickLabel = "see the details", onClick = onDetails)
                .padding(start = if (beside) 10.dp else 4.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
            Arrangement.spacedBy(11.dp),
            Alignment.CenterVertically,
        ) {
            if (chat == null) return@Row
            Ringed(chat.title, 38.dp, rememberPicture(tether, pictureId(chat)))
            Eases {
                Text(chat.title, Modifier.melts(chat.title), style = headWords.writtenInLine, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val people = "${chat.members.size + 1} people".takeIf { chat.kind == ConversationKind.GROUP && chat.state != ConversationState.LEFT }
                (typing ?: people)?.let {
                    val colour = if (typing != null) hue.line else hue.soft
                    Text(it, Modifier.melts(it to colour), colour, style = underWords, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        Row(Modifier.melts(by to hue), verticalAlignment = Alignment.CenterVertically, content = buttons)
    }
}

private val headWords = look(16.5, FontWeight.Bold)
private val underWords = look(13.0)

/** Something isn't as it should be with this chat. */
@Composable
private fun Warning(text: String) {
    Row(
        Modifier.fillMaxWidth().background(Shade.up).padding(horizontal = 16.dp, vertical = 10.dp),
        Arrangement.spacedBy(9.dp, Alignment.CenterHorizontally),
        Alignment.CenterVertically,
    ) {
        Icon(Sign.ShieldAlert, null, tint = Shade.warned, across = 18.dp)
        Text(text, Modifier.weight(1f, fill = false), Shade.warned, style = look(14.0))
    }
}

/** How far the list goes on, unseen, beyond its upper edge: a row that's just out of sight has a piece of line that isn't. */
private val HIDDEN = 40.dp

/** As low as the box can be that a message is changed in, with its buttons. */
private val BOX = 88.dp

/**
 * Down to the newest message, gently, from where the list stands. How far that is, it learns on the way there. From
 * far up it leaves most of it out just when it's fastest, which nobody sees.
 */
private suspend fun LazyListState.glideDown() {
    if (!canScrollBackward) return
    if (Looks.jumps) return scrollToItem(0)
    val high = layoutInfo.viewportSize.height
    val most = high * 2.5f
    val glide = Glide(0f)
    var before = withFrameNanos { it }
    fun row() = layoutInfo.visibleItemsInfo.let { shown -> shown.sumOf { it.size }.toFloat() / max(shown.size, 1) }
    suspend fun go(far: Float) = scroll {
        var gone = 0f
        while (canScrollBackward && gone < far) {
            val now = withFrameNanos { it }
            val left = min(firstVisibleItemScrollOffset + firstVisibleItemIndex * row(), most)
            glide.away = left
            // Not past it, when that's nearer than it seemed.
            glide.speed = max(glide.speed, -Climb.QUICK * left)
            glide.step(Climb.QUICK, (now - before) / 1e9f)
            before = now
            val step = max(left - glide.away, 1f)
            gone += step
            if (scrollBy(-step) == 0f) break
        }
    }
    if (firstVisibleItemIndex * row() > most * 2) {
        go(most / 4)
        scrollToItem((glide.away / min(row(), high / 8f)).toInt())
    }
    go(Float.MAX_VALUE)
}

/**
 * That row's lower edge comes into view. While the room for it gets lower, its
 * upper one doesn't leave it, nor for that the lower one of a very high row.
 */
private suspend fun LazyListState.keepInView(key: Any, hidden: Int) {
    var before = withFrameNanos { it }
    val end = before + 1_000_000_000
    val glide = Glide(0f)
    while (before < end) {
        val now = withFrameNanos { it }
        val time = (now - before) / 1e9f
        before = now
        val row = layoutInfo.visibleItemsInfo.find { it.key == key } ?: continue
        if (isScrollInProgress) continue
        val under = -row.offset.toFloat()
        if (under > 0) {
            glide.away = under
            glide.step(QUICK, time)
            scrollBy(-max(under - glide.away, 1f))
        } else {
            val over = min(row.offset + row.size - (layoutInfo.viewportEndOffset - hidden), row.offset)
            if (over > 0) scrollBy(over.toFloat())
        }
    }
}

/** How rows go to their new places. */
private val placing = spring(stiffness = Spring.StiffnessMediumLow, visibilityThreshold = IntOffset.VisibilityThreshold)

/** Under the newest message, where there's always room: whoever is writing just now is on the line. */
@Composable
private fun WhoTypes(tether: Tether, typing: List<String>, ids: Map<String, String>, modifier: Modifier) {
    // Still there to fade out.
    var kept by remember { mutableStateOf(typing) }
    if (typing.isNotEmpty()) kept = typing
    Box(Modifier.fillMaxWidth().height(0.dp).wrapContentHeight(Alignment.Top, unbounded = true).then(modifier)) {
        androidx.compose.animation.AnimatedVisibility(typing.isNotEmpty(), enter = fadeIn(), exit = fadeOut()) { TypingLine(tether, kept, ids) }
    }
}

/** Back down to the newest message, and how many came meanwhile. */
@Composable
private fun Down(shown: Boolean, missed: Int, modifier: Modifier, onClick: () -> Unit) {
    AnimatedVisibility(shown, modifier, enter = fadeIn() + scaleIn(), exit = fadeOut() + scaleOut()) {
        // Room for its shadow, and for how many.
        Box(Modifier.padding(12.dp), Alignment.TopCenter) {
            Box(
                Modifier.shadow(6.dp, CircleShape).size(40.dp).background(Shade.higher, CircleShape).clickable(role = Role.Button, onClick = onClick),
                Alignment.Center,
            ) { Icon(Sign.ArrowDown, "Go to the Newest Message", across = 20.dp) }
            Fading(missed.takeIf { it > 0 }, Modifier.offset(y = (-9).dp)) { many ->
                Count(if (many > 99) "99+" else many.toString(), LocalMine.current, if (many == 1) "1 new message" else "$many new messages")
            }
        }
    }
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
    val hidden = with(LocalDensity.current) { HIDDEN.roundToPx() }
    val day by remember {
        derivedStateOf {
            val edge = list.layoutInfo.viewportEndOffset - hidden
            list.layoutInfo.visibleItemsInfo.lastOrNull { it.offset < edge }?.let { at(it.index) }?.let { dayName(context, it) }
        }
    }
    AnimatedVisibility(shown && day != null, modifier, enter = fadeIn(), exit = fadeOut()) {
        Box(
            Modifier.padding(8.dp).melts(day).shadow(4.dp, CircleShape).background(Shade.higher, CircleShape)
                .padding(horizontal = 14.dp, vertical = 6.dp),
        ) { Text(day.orEmpty(), style = look(13.0, FontWeight.SemiBold), maxLines = 1) }
    }
}

/** Messages loaded at a time. */
private const val PAGE = 300u

/** How long after a chat has come in everything else is done, in milliseconds. */
private const val AFTER = 250L

/** So long a message may take that has just been written, until it doesn't say any more that it is. */
private const val HOLD = 200L

/** So many bytes fit into one message, or nearly. */
private const val MOST = 60_000

/** How long to wait for a message that was sent to be in the chat. It usually takes a twentieth of a second. */
private const val PATIENCE = 500L

/** And for files, which are read and encrypted first. */
private const val LONGER = 3000L

/** At most this many photos and videos in one go. */
private const val MAX_PICKED = 20

/** In place of where one writes: a card over the end of the line. */
@Composable
private fun Bar(content: @Composable () -> Unit) = Eases(
    Modifier.fillMaxWidth().background(Shade.up, RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp)).besideTheEdges().padding(18.dp),
    apart = 6.dp, middle = true, content = content,
)

/** In a group you're out of. */
@Composable
private fun LeftBar(conversation: Conversation, client: TetherClient, onDeleted: () -> Unit) {
    var deleting by remember { mutableStateOf(false) }
    Bar {
        Text("You're no longer in this group.", color = Shade.dim, textAlign = TextAlign.Center, style = look(15.0))
        CompositionLocalProvider(LocalGround provides Ground.Window) {
            QuietButton("Delete Chat", Modifier.padding(top = 6.dp), words = Shade.bad) { deleting = true }
        }
    }
    if (deleting) DeleteChat(client, conversation, { deleting = false }, onDeleted)
}

/** Someone new: let them in or not. */
@Composable
private fun RequestBar(
    tether: Tether, conversation: Conversation, client: TetherClient,
    onAccepted: () -> Unit, onDeclined: () -> Unit, onReport: (userId: String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val group = conversation.kind == ConversationKind.GROUP
    Bar {
        Ringed(conversation.title, 66.dp, rememberPicture(tether, pictureId(conversation)), Modifier.padding(bottom = 6.dp), 3.dp)
        Text(
            if (group) "You were added to ${conversation.title}" else "${conversation.title} wants to message you",
            textAlign = TextAlign.Center, style = title(18.0),
        )
        Text(
            if (group) "With ${conversation.members.joinToString(", ") { it.username }}. You can write here once you accept."
            else "You can write to each other once you accept. If you block them, they aren't told.",
            color = Shade.dim, textAlign = TextAlign.Center, style = look(15.0),
        )
        error?.let { Text(it, color = Shade.bad, textAlign = TextAlign.Center, style = look(14.0)) }
        CompositionLocalProvider(LocalGround provides Ground.Window) {
            Row(Modifier.padding(top = 12.dp).widthIn(max = 420.dp), Arrangement.spacedBy(10.dp)) {
                QuietButton(if (group) "Leave" else "Block", Modifier.weight(1f), words = Shade.bad, busy = busy) {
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
                }
                MainButton("Accept", Modifier.weight(1f), hue = Hues.of(conversation.title), enabled = !busy) {
                    runCatching { client.acceptRequest(conversation.id) }
                        .onSuccess { onAccepted() }
                        .onFailure { error = it.message ?: "That didn't work." }
                }
            }
        }
        if (!group) conversation.members.firstOrNull()?.let { person ->
            Text(
                "Report…",
                Modifier.padding(top = 4.dp).clip(RoundedCornerShape(9.dp)).clickable(role = Role.Button) { onReport(person.userId) }
                    .padding(horizontal = 14.dp, vertical = 8.dp),
                Shade.dim, style = look(14.0, FontWeight.SemiBold),
            )
        }
    }
}
