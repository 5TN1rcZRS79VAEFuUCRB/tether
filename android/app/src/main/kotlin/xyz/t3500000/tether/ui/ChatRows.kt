package xyz.t3500000.tether.ui

import android.content.Context
import android.content.res.Configuration
import android.view.ContextThemeWrapper
import android.view.MotionEvent
import android.widget.FrameLayout
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.emoji2.emojipicker.EmojiPickerView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.CustomEmoji
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.MessageStatus
import xyz.t3500000.tether.core.Quote
import xyz.t3500000.tether.core.Reaction
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.About
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Below
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Climb
import xyz.t3500000.tether.look.Hops
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalArrived
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.LocalSpeaker
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.Panel
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.RowButton
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.Strand
import xyz.t3500000.tether.look.Turns
import xyz.t3500000.tether.look.below
import xyz.t3500000.tether.look.drawn
import xyz.t3500000.tether.look.eased
import xyz.t3500000.tether.look.hook
import xyz.t3500000.tether.look.landing
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.of
import xyz.t3500000.tether.look.over
import xyz.t3500000.tether.look.rememberAroundWords
import xyz.t3500000.tether.look.signOf
import xyz.t3500000.tether.look.strand
import xyz.t3500000.tether.look.turns
import xyz.t3500000.tether.look.written
import xyz.t3500000.tether.toast

/** What a chat does for its messages. */
internal class RowActions(
    val quote: (String) -> Unit,
    val react: (Message, String?) -> Unit,
    val reply: (Message) -> Unit,
    val forward: (List<String>) -> Unit,
    val edit: (Message) -> Unit,
    val saveEdit: (Message, String) -> Unit,
    val cancelEdit: () -> Unit,
    val delete: (List<Message>) -> Unit,
    val save: (List<Attachment>) -> Unit,
    val share: (List<Attachment>) -> Unit,
    val resend: (List<String>) -> Unit,
    val discard: (List<String>) -> Unit,
    val report: (Message) -> Unit,
    val join: (String, Boolean) -> Unit,
    val callBack: (Boolean) -> Unit,
)

/** How everything in a chat is just now, for its rows. */
internal data class RowsNow(
    val group: Boolean,
    /** Your own name, */
    val me: String,
    /** and whose names those are, for their pictures. */
    val ids: Map<String, String>,
    val canAnswer: Boolean,
    /** The call you're on, if any. */
    val inCall: String?,
)

private val nameWords = look(15.0, FontWeight.Bold)
private val smallWords = look(12.0)
private val happenedWords = look(14.5)
private val happenedName = look(14.5, FontWeight.SemiBold)
private val deletedWords = look(16.0).copy(fontStyle = FontStyle.Italic)
private val typingWords = look(13.0)
private val quoteName = look(14.0, FontWeight.SemiBold)
private val quoteWords = look(14.0)
private val againWords = look(13.0, FontWeight.SemiBold)
private val reactionWords = look(14.0)
private val quickWords = look(28.0)
private val whoWords = look(14.5)
private val reactionCount = look(12.5, FontWeight.SemiBold).copy(fontFeatureSettings = "tnum")

/** Lines longer than this are hard to read. */
private val widest = 680.dp

/** A message, beside its piece of the line. */
@Composable
internal fun MessageRow(
    tether: Tether,
    client: TetherClient,
    shown: ShownMessage,
    now: RowsNow,
    /** Your newest message: say whether it's been seen. */
    showSeen: Boolean,
    highlighted: Boolean,
    /** Being changed, where it is: its text is a box. */
    editing: Boolean,
    /** It came while you're here: it fades in. */
    fresh: Boolean,
    /** Until then it said here that it was being written: that turns into it. */
    typed: Boolean,
    /** There's nothing over it in the list. */
    oldest: Boolean,
    below: Below,
    /** Its words are still on their way here, from where they were written. */
    hop: Hops.Hop?,
    actions: RowActions,
) {
    val mine = LocalMine.current
    val message = shown.message
    val hue = if (message.outgoing) mine else Hues.of(message.senderUsername)
    val next = shown.tie.next?.let(Hues::of) ?: mine
    val turns = remember(shown.tie, message.happened, hue, next) { shown.turns(hue, next) }
    val over = if (oldest && !shown.marked) remember(hue) { Turns.between(hue) } else null
    // Behind what fades in on it there's no hole.
    val line = Modifier.strand(shown.tie, turns, shown.beadAt, shown.beadHalf, bare = fresh, over = over) { below.line = it }
    when (val body = message.body) {
        is MessageBody.Notice -> Happened(line, fresh, { Box(Modifier.size(9.dp).background(hue.line, CircleShape)) }) {
            Text(body.text, color = Shade.dim, style = happenedWords)
        }
        is MessageBody.Call -> Happened(line, fresh, { CallSign(body, hue) }) { Called(message, body, hue, now, actions) }
        else -> Said(tether, client, shown, now, hue, line, showSeen, highlighted, editing, fresh, typed, below, hop, actions)
    }
}

/** Something that nobody said, with a sign on the line. */
@Composable
private fun Happened(line: Modifier, fresh: Boolean, sign: @Composable () -> Unit, words: @Composable () -> Unit) {
    Row(line.fillMaxWidth().padding(top = 10.dp, end = 14.dp).appearing(fresh)) {
        Box(Modifier.padding(top = (Strand.SIGN_AT - 10 - Strand.SIGN / 2).dp).size((Strand.X * 2).dp, Strand.SIGN.dp), Alignment.Center) {
            sign()
        }
        Box(Modifier.weight(1f).heightIn(min = 40.dp), Alignment.CenterStart) { words() }
    }
}

@Composable
private fun CallSign(call: MessageBody.Call, hue: Hue) {
    Box(Modifier.size(Strand.SIGN.dp).melts(call).background(if (call.ended) Shade.higher else hue.line, CircleShape), Alignment.Center) {
        Icon(
            if (call.missed) Sign.PhoneMissed else if (call.video) Sign.Video else Sign.Phone, null,
            tint = if (call.missed) Shade.bad else if (call.ended) Shade.ink else hue.on, across = 16.dp,
        )
    }
}

/** Who called, if that's not plain, what became of it, and when. */
@Composable
private fun Called(message: Message, call: MessageBody.Call, hue: Hue, now: RowsNow, actions: RowActions) {
    // Read out as one, but for the button.
    val whole = Modifier.semantics(mergeDescendants = true) {}.eased().melts(listOf(call, now.inCall, now.canAnswer))
    FlowRow(whole.padding(vertical = 3.dp), Arrangement.spacedBy(7.dp), itemVerticalAlignment = Alignment.CenterVertically) {
        if (now.group && !message.outgoing) {
            Text(message.senderUsername.ifEmpty { "Someone" }, Modifier.alignByBaseline(), style = happenedName.of(hue))
        }
        Text(call.text, Modifier.alignByBaseline(), if (call.missed) Shade.bad else Shade.dim, style = happenedWords)
        Text(clockTime(message.sentAt), Modifier.alignByBaseline(), Shade.faint, style = smallWords)
        if (!now.canAnswer) return@FlowRow
        val button = Modifier.padding(start = 3.dp)
        if (!call.ended) {
            MainButton(if (call.callId == now.inCall) "Return" else "Join", button, hue = hue, small = true) { actions.join(call.callId, call.video && !now.group) }
        } else if (call.missed) {
            QuietButton("Call Back", button, small = true) { actions.callBack(call.video) }
        }
    }
}

/** What comes while you're here fades in. But not its line, which goes on at once. */
@Composable
internal fun Modifier.appearing(fresh: Boolean): Modifier {
    val strong = remember { Animatable(if (fresh) 0f else 1f) }
    val there by remember { derivedStateOf { strong.value == 1f } }
    if (there) return this
    LaunchedEffect(Unit) { strong.animateTo(1f, spring(stiffness = Spring.StiffnessMediumLow)) }
    // Also what's drawn beyond its edges, as the line is.
    return graphicsLayer {
        alpha = strong.value
        compositingStrategy = CompositingStrategy.ModulateAlpha
    }
}

/** What was there before that is gone sooner than it's here. */
@Composable
internal fun Modifier.disappearing(onGone: () -> Unit = {}): Modifier {
    val strong = remember { Animatable(1f) }
    LaunchedEffect(Unit) {
        strong.animateTo(0f, tween(120, easing = LinearEasing))
        onGone()
    }
    return graphicsLayer { alpha = strong.value }
}

/** Whoever has just written it: from their small picture under the newest message to the large one beside it, as quickly as all of the chat goes up. */
@Composable
private fun Modifier.growing(): Modifier {
    val far = remember { Animatable(1f) }
    LaunchedEffect(Unit) { far.animateTo(0f, spring(stiffness = Climb.QUICK * Climb.QUICK, visibilityThreshold = 0.002f)) }
    return graphicsLayer {
        scaleX = 1 - (1 - TYPING / Strand.FACE) * far.value
        scaleY = scaleX
        translationY = (Strand.END / 2 - Strand.FACE_AT).dp.toPx() * far.value
    }
}

/** How large the picture of whoever's writing is. */
private const val TYPING = 20f

/** Who's writing, on the line under the newest message. */
@Composable
internal fun TypingLine(tether: Tether, names: List<String>, ids: Map<String, String>, modifier: Modifier = Modifier, faced: Boolean = true) {
    val first = names.firstOrNull() ?: return
    // Under the chat's name it says so too, also for screen readers.
    Box(modifier.clearAndSetSemantics {}) {
        Row(Modifier.height(Strand.END.dp).padding(end = 14.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.width(Strand.WORDS.dp), Alignment.Center) {
                if (faced) Box(Modifier.size((TYPING + 4).dp).background(Shade.ground, CircleShape), Alignment.Center) {
                    Avatar(first, TYPING.dp, rememberPicture(tether, ids[first]))
                }
            }
            Text(
                if (names.size > 1) "${names.joinToString(" and ")} are typing" else "$first is typing",
                color = Shade.dim, style = typingWords, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** How far a message is pulled away from the line, to answer it. */
@Stable
private class Pull(val far: Float) {
    val moved = Animatable(0f)
    var ready by mutableStateOf(false)
    val any by derivedStateOf { moved.value != 0f }
}

@Composable
private fun Modifier.pulled(pull: Pull, onReply: () -> Unit): Modifier {
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val drag = rememberDraggableState { delta ->
        // Harder to pull the further it goes.
        val next = (pull.moved.value + delta * (1f - pull.moved.value / (pull.far * 2f))).coerceIn(0f, pull.far * 1.5f)
        val now = next >= pull.far
        if (now && !pull.ready) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
        pull.ready = now
        scope.launch { pull.moved.snapTo(next) }
    }
    return draggable(
        drag, Orientation.Horizontal,
        onDragStopped = {
            if (pull.ready) onReply()
            pull.ready = false
            scope.launch { pull.moved.animateTo(0f) }
        },
        reverseDirection = LocalLayoutDirection.current == LayoutDirection.Rtl,
    )
}

/** Text, pictures, files, a voice: what somebody said. */
@Composable
private fun Said(
    tether: Tether,
    client: TetherClient,
    shown: ShownMessage,
    now: RowsNow,
    hue: Hue,
    line: Modifier,
    showSeen: Boolean,
    highlighted: Boolean,
    editing: Boolean,
    fresh: Boolean,
    typed: Boolean,
    below: Below,
    hop: Hops.Hop?,
    actions: RowActions,
) {
    val message = shown.message
    val body = message.body
    val heading = shown.heading
    // Of everything shown here, what's on its way, and what wasn't sent.
    val latest = shown.latest
    val sending = shown.all.filter { it.status == MessageStatus.SENDING }
    val unsent = shown.all.filter {
        it.status == MessageStatus.FAILED && (it.body is MessageBody.Text || it.body is MessageBody.Attachment)
    }.map { it.id }
    val answerable = now.canAnswer && message.status != MessageStatus.FAILED &&
        (body is MessageBody.Text || body is MessageBody.Attachment)
    val shownBefore = remember { booleanArrayOf(false) }
    SideEffect { shownBefore[0] = true }
    var menu by remember { mutableStateOf(false) }
    /** Tapped: when it was sent, which only the first of a run says otherwise. */
    var timed by remember { mutableStateOf(false) }
    val haptics = LocalHapticFeedback.current
    val density = LocalDensity.current
    val turn = if (LocalLayoutDirection.current == LayoutDirection.Rtl) -1 else 1
    val pull = remember { Pull(with(density) { 56.dp.toPx() }) }
    val name = message.senderUsername.ifEmpty { if (message.outgoing) "You" else "Someone" }
    // Who has read your newest message.
    val seen = if (showSeen && latest.status == MessageStatus.SENT) latest.readers else emptyList()
    fun openMenu() {
        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        menu = true
    }
    Box(
        line.then(if (message.reply != null && !heading) Modifier.hook(hue, shown.tie) else Modifier)
            .fillMaxWidth().padding(top = if (heading) (Strand.FACE_AT - 23).dp else 0.dp),
    ) {
        Row(
            Modifier.fillMaxWidth()
                .then(if (answerable && !editing) Modifier.pulled(pull) { actions.reply(message) } else Modifier)
                .combinedClickable(
                    interactionSource = null,
                    indication = null,
                    onClickLabel = if (heading) null else "show the time",
                    onClick = { if (!heading) timed = !timed },
                    onLongClickLabel = "open its menu",
                    onLongClick = ::openMenu,
                )
                .padding(top = 2.dp, bottom = 2.dp, end = 14.dp),
        ) {
            Box(Modifier.width(Strand.WORDS.dp), Alignment.TopCenter) {
                // It may have been here already, on the line under the newest message.
                if (heading) Avatar(
                    name, Strand.FACE.dp, rememberPicture(tether, message.senderUserId),
                    Modifier.padding(top = 3.dp).then(if (typed) Modifier.growing() else Modifier.appearing(fresh)),
                )
                // Screen readers say whose it is each time.
                else Spacer(Modifier.size(1.dp).semantics { contentDescription = name })
            }
            Column(
                Modifier.weight(1f, fill = false).widthIn(max = widest).appearing(fresh)
                    .then(if (pull.any) Modifier.graphicsLayer { translationX = pull.moved.value * turn } else Modifier)
                    .highlight(highlighted, hue.middle),
                Arrangement.spacedBy(2.dp),
            ) {
                if (heading) {
                    Row(Modifier.over(below, more = (Strand.FACE_AT - 21).dp), Arrangement.spacedBy(8.dp)) {
                        Text(
                            name, Modifier.alignByBaseline().weight(1f, fill = false), style = nameWords.of(hue),
                            maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                        Text(clockTime(message.sentAt), Modifier.alignByBaseline(), Shade.faint, style = smallWords, maxLines = 1)
                    }
                }
                val held = Modifier.heldToo(::openMenu)
                message.reply?.let { quote ->
                    Box(held.landing(hop?.answered)) { Quoted(tether, client, quote, now) { actions.quote(quote.messageId) } }
                }
                // Deleted, or changed by somebody else, it turns into what it says then.
                val times = remember { Says() }.now(listOf(body, message.link, shown.album?.size, shown.deleted), editing)
                CompositionLocalProvider(LocalSpeaker provides hue) {
                    Box(Modifier.eased(by = times).melts(times)) {
                        when (body) {
                            is MessageBody.Text -> {
                                // A very high one gets its box, and gets rid of it, at once: all its lines would only rush past.
                                val high = remember(body.text) { isHigh(body.text) }
                                val around = if (high) null else rememberAroundWords(editing)
                                // The box to change it in is higher.
                                Box(Modifier.eased(by = editing)) {
                                    if (editing) EditBox(tether, client, body.text, around, { actions.saveEdit(message, it) }, actions.cancelEdit)
                                    else Column(
                                        held.then(around?.inTheChat(LocalGround.current.row) ?: Modifier).landing(hop?.words),
                                        Arrangement.spacedBy(2.dp),
                                    ) {
                                        FormattedText(body.text, body.emojis)
                                        message.link?.let { LinkCard(client, it) }
                                    }
                                }
                            }
                            is MessageBody.Attachment if shown.album != null -> AlbumView(client, shown.album, hop, actions.save, ::openMenu)
                            is MessageBody.Attachment ->
                                if (body.attachment.voice) Box(held) { VoiceMessage(client, body.attachment) }
                                else AttachmentView(client, message, body.attachment, hop, { actions.save(listOf(body.attachment)) }, ::openMenu)
                            is MessageBody.Deleted -> Text(
                                if (shown.deleted > 1) "${shown.deleted} messages deleted" else "Message deleted",
                                color = Shade.faint, style = deletedWords,
                            )
                            is MessageBody.Notice, is MessageBody.Call -> Unit
                        }
                    }
                }
                // Still there to fade out, when the last one was taken back.
                var reactions by remember { mutableStateOf(message.reactions) }
                if (message.reactions.isNotEmpty()) reactions = message.reactions
                AnimatedVisibility(
                    message.reactions.isNotEmpty(), Modifier.below(below),
                    enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically(),
                ) { Reactions(reactions, now.canAnswer, ::openMenu) { actions.react(message, it) } }
                // Sending usually takes a moment; only say so when it takes longer. One that's been waiting says so from the
                // start: nothing moves a moment after its chat has opened.
                fun waits() = sending.isNotEmpty() && System.currentTimeMillis() - message.sentAt > SLOW
                var slow by remember { mutableStateOf(waits()) }
                LaunchedEffect(sending.isEmpty()) {
                    slow = waits()
                    if (sending.isNotEmpty() && !slow) {
                        delay(SLOW)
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
                            val gone = shown.all.sumOf { if (it in sending) it.uploaded?.toInt() ?: 0 else 100 } / shown.all.size
                            if (!slow) null else if (gone > 0) "Sending… $gone%" else "Sending…"
                        }
                        message.status == MessageStatus.FAILED -> "Not sent"
                        unsent.isNotEmpty() -> "Some not sent"
                        // Their pictures on the line say who.
                        showSeen && latest.seenBy > 0u && seen.isEmpty() -> "Seen"
                        else -> null
                    },
                )
                // Still there to fade out once there's nothing to say.
                var said by remember { mutableStateOf("") }
                if (notes.isNotEmpty()) said = notes.joinToString(" · ")
                AnimatedVisibility(notes.isNotEmpty(), enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            // How much of it has gone is only counted.
                            said, Modifier.melts(said.filterNot(Char::isDigit)),
                            if (message.status == MessageStatus.FAILED || unsent.isNotEmpty()) Shade.bad else Shade.faint, style = smallWords,
                        )
                        if (unsent.isNotEmpty() && now.canAnswer) {
                            Text(
                                "Try Again",
                                Modifier.clip(RoundedCornerShape(9.dp)).clickable(role = Role.Button) { actions.resend(unsent) }
                                    .padding(horizontal = 12.dp, vertical = 10.dp),
                                LocalMine.current.line, style = againWords,
                            )
                        }
                    }
                }
                // Room for their pictures on the line. It's gone as soon as there's a newer one of yours: that moves all of them.
                if (showSeen) AnimatedVisibility(seen.isNotEmpty(), enter = expandVertically(), exit = shrinkVertically()) {
                    Spacer(Modifier.height(SEEN.dp).fillMaxWidth())
                }
            }
        }
        if (typed) {
            val over = if (heading) (Strand.FACE_AT - 23).dp else 0.dp
            TypingLine(tether, listOf(message.senderUsername), now.ids, Modifier.matchParentSize().offset(y = -over).disappearing(), faced = !heading)
        }
        SeenBy(tether, seen.map { it.userId to it.username }, Modifier.align(Alignment.BottomStart).offset(y = if (showSeen) 0.dp else SEEN.dp))
        if (pull.any) PullSign(pull, turn, Modifier.align(Alignment.CenterStart))
    }
    MessageSheets(tether, client, shown, now, answerable, unsent, menu, { menu = it }, actions)
}

/** How many times a message has come to say something else, by itself. Changed in its box, its words glide into their place. */
private class Says {
    private var last: Any? = null
    private var times = 0
    private var changing = false

    fun now(what: Any, editing: Boolean): Int {
        if (last != null && last != what && !editing && !changing) times++
        last = what
        changing = editing
        return times
    }
}

/** For what only knows taps: held, a link opens the message's menu like the rest of it, and not what it leads to. */
private fun Modifier.heldToo(onHold: () -> Unit): Modifier = pointerInput(Unit) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        // Not on such a thing: the message hears of that itself.
        if (!down.isConsumed) return@awaitEachGesture
        val gone = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
            do {
                val finger = awaitPointerEvent(PointerEventPass.Initial).changes.singleOrNull()
            } while (finger != null && finger.pressed && (finger.position - down.position).getDistance() < viewConfiguration.touchSlop)
        }
        if (gone != null) return@awaitEachGesture
        onHold()
        // And it doesn't hear that the finger is lifted.
        do {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            event.changes.forEach { it.consume() }
        } while (event.changes.any { it.pressed })
    }
}

/** Jumped to: marked for a moment. */
@Composable
private fun Modifier.highlight(on: Boolean, colour: Color): Modifier {
    val strong by animateFloatAsState(if (on) 1f else 0f, spring(stiffness = Spring.StiffnessMediumLow), label = "highlight")
    return drawBehind {
        if (strong == 0f) return@drawBehind
        val more = Offset(7.dp.toPx(), 3.dp.toPx())
        drawRoundRect(colour, -more, Size(size.width + more.x * 2, size.height + more.y * 2), CornerRadius(9.dp.toPx()), alpha = strong)
    }
}

/** What answering looks like, in the gap that opens between a message and the line. */
@Composable
private fun PullSign(pull: Pull, turn: Int, modifier: Modifier) {
    val mine = LocalMine.current
    Box(
        modifier.graphicsLayer {
            val part = (pull.moved.value / pull.far).coerceIn(0f, 1f)
            alpha = part
            scaleX = 0.6f + 0.4f * part
            scaleY = scaleX
            translationX = (Strand.WORDS.dp.toPx() + pull.moved.value / 2 - size.width / 2) * turn
        }.size(38.dp).melts(pull.ready).background(if (pull.ready) mine.line else Shade.higher, CircleShape),
        Alignment.Center,
    ) { Icon(Sign.Reply, null, tint = if (pull.ready) mine.on else Shade.dim, across = 19.dp) }
}

/** What a message answers, in one line. */
@Composable
private fun Quoted(tether: Tether, client: TetherClient, quote: Quote, now: RowsNow, onShow: () -> Unit) {
    // The core says "You" for your own.
    val you = quote.senderUsername == "You"
    val name = if (you) now.me else quote.senderUsername
    Row(
        Modifier.clip(RoundedCornerShape(6.dp)).clickable(onClickLabel = "show the message", onClick = onShow).heightIn(min = 22.dp)
            .clearAndSetSemantics {
                val words = signOf(quote.preview)?.second ?: quote.preview
                contentDescription = if (name.isEmpty()) "In reply to: $words" else "In reply to ${quote.senderUsername}: $words"
            },
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        if (name.isNotEmpty()) {
            Avatar(name, 17.dp, rememberPicture(tether, now.ids[name]))
            Text(
                quote.senderUsername, style = quoteName.of(if (you) LocalMine.current else Hues.of(name)), maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        quote.picture?.let { QuotedPicture(client, it, 22.dp) }
        About(quote.preview, quoteWords, Shade.dim)
    }
}

/** Who has read your newest message: small, on the line, one half over the next. */
@Composable
private fun SeenBy(tether: Tether, readers: List<Pair<String, String>>, modifier: Modifier) {
    // Still there to fade out.
    var kept by remember { mutableStateOf(readers) }
    if (readers.isNotEmpty()) kept = readers
    AnimatedVisibility(readers.isNotEmpty(), modifier, enter = fadeIn(), exit = fadeOut(tween(150))) {
        Row(
            Modifier.padding(start = (Strand.X - 10).dp, bottom = 1.dp)
                .clearAndSetSemantics { contentDescription = "Seen by ${kept.joinToString(", ") { it.second }}" },
            Arrangement.spacedBy((-9).dp),
            Alignment.CenterVertically,
        ) {
            kept.take(SEEN_SHOWN).forEach { (id, name) ->
                Box(Modifier.size(20.dp).background(Shade.ground, CircleShape), Alignment.Center) {
                    Avatar(name, 16.dp, rememberPicture(tether, id))
                }
            }
            if (kept.size > SEEN_SHOWN) {
                Text("+${kept.size - SEEN_SHOWN}", Modifier.padding(start = 15.dp), Shade.faint, style = smallWords)
            }
        }
    }
}

/** How many of the pictures of who's seen a message, before the rest are just counted, */
private const val SEEN_SHOWN = 8

/** and how much room they take up. */
private const val SEEN = 18

/** Sent longer ago than that, in milliseconds, it takes its time. */
private const val SLOW = 1500L

/** What the others, and you, think of it. A tap reacts the same, or takes yours back. */
@Composable
private fun Reactions(reactions: List<Reaction>, canAnswer: Boolean, onMenu: () -> Unit, onReact: (String?) -> Unit) {
    val mine = LocalMine.current
    FlowRow(Modifier.eased().melts(reactions).padding(top = 4.dp, bottom = 3.dp), Arrangement.spacedBy(5.dp), Arrangement.spacedBy(5.dp)) {
        reactions.forEach { reaction ->
            Row(
                Modifier.clip(RoundedCornerShape(9.dp)).background(if (reaction.mine) mine.mine else Shade.up)
                    // Held, the message's menu says who.
                    .combinedClickable(
                        role = Role.Button,
                        onClickLabel = if (reaction.mine) "take yours back" else "react the same",
                        onLongClickLabel = "open the message's menu",
                        onLongClick = onMenu,
                    ) { if (canAnswer) onReact(if (reaction.mine) null else reaction.what.sent) }
                    .clearAndSetSemantics { contentDescription = "${reaction.what.spoken} from ${reaction.names.joinToString(", ")}" }
                    .heightIn(min = 28.dp).padding(start = 8.dp, end = 10.dp),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterVertically,
            ) {
                EmojiSign(reaction.what, reactionWords, 19.sp)
                Text(reaction.count.toString(), color = if (reaction.mine) mine.count else Shade.dim, style = reactionCount)
            }
        }
    }
}

/** Held: everything there is to do with a message. */
@Composable
private fun MessageSheets(
    tether: Tether,
    client: TetherClient,
    shown: ShownMessage,
    now: RowsNow,
    answerable: Boolean,
    unsent: List<String>,
    menu: Boolean,
    onMenu: (Boolean) -> Unit,
    actions: RowActions,
) {
    val message = shown.message
    val body = message.body
    val reacted = message.reactions.firstOrNull { it.mine }?.what
    var picker by remember { mutableStateOf(false) }
    var selecting by remember { mutableStateOf(false) }
    /** Somebody else's emoji, whose name one of yours has. */
    var saving by remember { mutableStateOf<CustomEmoji?>(null) }
    val clipboard = LocalClipboardManager.current
    val haptics = LocalHapticFeedback.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val yours = LocalEmojis.current.own
    // Choosing your current reaction again takes it back.
    fun react(emoji: Emoji) = actions.react(message, if (reacted == emoji) null else emoji.sent)
    fun save(emoji: CustomEmoji) {
        if (yours.value.any { it.name.equals(emoji.name, ignoreCase = true) }) {
            saving = emoji
            return
        }
        scope.launch {
            val saved = withContext(Dispatchers.IO) { runCatching { client.saveEmoji(emoji.id, emoji.name) } }
            toast(context, saved.fold({ "Saved. Write :${emoji.name}: to use it." }, { it.message ?: "Couldn't save it." }))
        }
    }
    if (menu) {
        Sheet({ onMenu(false) }) { close ->
            /** The files in it, of the whole album. */
            val files = shown.all.mapNotNull { (it.body as? MessageBody.Attachment)?.attachment }
            if (answerable) QuickReactions(reacted, onMore = { close { picker = true } }) { emoji ->
                haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                close { react(emoji) }
            }
            val latest = shown.latest
            val seen = when {
                !message.outgoing || message.status != MessageStatus.SENT || !answerable -> null
                latest.seenBy == 0u -> "Sent"
                now.group -> "Seen by ${latest.readers.joinToString(", ") { it.username }}"
                else -> "Seen"
            }
            Note(
                listOfNotNull("${dayName(context, message.sentAt)}, ${clockTime(message.sentAt)}", seen)
                    .joinToString(" · "),
            )
            // With one person, whose it is shows already.
            if (now.group && message.reactions.isNotEmpty()) {
                FlowRow(Modifier.padding(horizontal = 2.dp), Arrangement.spacedBy(16.dp), Arrangement.spacedBy(4.dp)) {
                    message.reactions.forEach {
                        Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
                            EmojiSign(it.what, whoWords, 20.sp, Modifier.semantics { contentDescription = it.what.spoken })
                            Text(it.names.joinToString(", "), style = whoWords)
                        }
                    }
                }
            }
            SaveEmojis(shown.all.made()) { one -> close { save(one) } }
            // What a picture or file has written with it can be copied too.
            val words = (body as? MessageBody.Text)?.text ?: files.mapNotNull { it.caption }.joinToString("\n").ifEmpty { null }
            Bunch {
                if (unsent.isNotEmpty()) {
                    if (now.canAnswer) RowButton("Try Again", Sign.RotateCw) { close { actions.resend(unsent) } }
                    RowButton("Delete", Sign.Trash2, colour = Shade.bad) { close { actions.discard(unsent) } }
                }
                if (answerable) {
                    RowButton("Reply", Sign.Reply) { close { actions.reply(message) } }
                    if (files.none { it.voice }) {
                        RowButton("Forward…", Sign.Forward) { close { actions.forward(shown.all.map { it.id }) } }
                    }
                }
                if (words != null) {
                    RowButton("Copy Text", Sign.Copy) { close { clipboard.setText(AnnotatedString(words)) } }
                    if (body is MessageBody.Text) RowButton("Select Text", Sign.TextSelect) { close { selecting = true } }
                }
                if (files.isNotEmpty() && files.none { it.voice }) {
                    RowButton(if (files.size > 1) "Save All ${files.size}" else "Save", Sign.Download) { close { actions.save(files) } }
                    RowButton("Share…", Sign.Share2) { close { actions.share(files) } }
                }
                if (answerable && message.outgoing) {
                    if (editable(message)) RowButton("Edit", Sign.Pencil) { close { actions.edit(message) } }
                    RowButton("Delete", Sign.Trash2, colour = Shade.bad) { close { actions.delete(shown.all) } }
                }
                if (!message.outgoing) RowButton("Report…", Sign.MessageSquareWarning) { close { actions.report(message) } }
            }
        }
    }
    if (picker) EmojiPicker({ picker = false }, ::react)
    saving?.let { one ->
        MakingEmoji(tether, client, Making.Theirs(one)) { name ->
            saving = null
            if (name != null) toast(context, "Saved as :$name:.")
        }
    }
    if (selecting && body is MessageBody.Text) {
        // Press and hold a word here to start selecting; drag the handles for more.
        Panel(
            "Select Text", { selecting = false },
            buttons = {
                QuietButton("Copy All", Modifier.weight(1f)) { selecting = false; clipboard.setText(AnnotatedString(body.text)) }
                MainButton("Done", Modifier.weight(1f)) { selecting = false }
            },
        ) { SelectionContainer { Text(body.text, style = look(16.0).written) } }
    }
}

/** A tap reacts; the last one opens every emoji. */
@Composable
private fun QuickReactions(mine: Emoji?, onMore: () -> Unit, onPick: (Emoji) -> Unit) {
    val hue = LocalMine.current
    // Yours is among them even when it's another, to take it back.
    val shown = QUICK_REACTIONS.let { if (mine == null || mine in it) it else listOf(mine) + it.dropLast(1) }
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        val room = Modifier.size(46.dp).clip(RoundedCornerShape(12.dp))
        shown.forEach { emoji ->
            Box(
                room.background(if (emoji == mine) hue.high else Color.Transparent)
                    .clickable(onClickLabel = if (emoji == mine) "take it back" else "react with it", role = Role.Button) { onPick(emoji) }
                    .semantics { contentDescription = emoji.spoken },
                Alignment.Center,
            ) { EmojiSign(emoji, quickWords, 32.sp) }
        }
        Box(room.background(Shade.higher).clickable(role = Role.Button, onClick = onMore), Alignment.Center) {
            Icon(Sign.Plus, "More Reactions")
        }
    }
}

/** The same as on iPhones. */
private val QUICK_REACTIONS = listOf("👍", "❤️", "😂", "😮", "😢", "🙏").map(::Emoji)

/**
 * Every emoji, to react with, and above them yours: an app can't open the
 * keyboard at its emoji. (In the message box, the keyboard's own do.)
 */
@Composable
private fun EmojiPicker(onDismiss: () -> Unit, onPick: (Emoji) -> Unit) = Sheet(onDismiss, scrolls = false) { close ->
    OwnEmojis(aside = 14.dp) { close { onPick(it) } }
    val context = LocalContext.current
    val settings = LocalConfiguration.current
    val choose by rememberUpdatedState { emoji: Emoji -> close { onPick(emoji) } }
    // It reads what there is while the sheet comes up. To draw all that takes several pictures, for which the sheet would stand still.
    val picker = remember(context) {
        // Its headings are a fixed height, and large text was cut in half.
        val sized = context.createConfigurationContext(Configuration(settings).apply { fontScale = minOf(fontScale, 1f) })
        EmojiPickerView(ContextThemeWrapper(sized, android.R.style.Theme_DeviceDefault)).apply { setOnEmojiPickedListener { choose(Emoji(it.emoji)) } }
    }
    val arrived = LocalArrived.current
    var made by remember { mutableStateOf(false) }
    val seen = animateFloatAsState(if (made) 1f else 0f, turns(), label = "emojis")
    // With a phone on its side there's less room. What can't be seen at all isn't drawn before.
    Box(Modifier.fillMaxWidth().weight(1f, fill = false).height(440.dp).graphicsLayer { alpha = maxOf(seen.value, 0.004f) }) {
        if (arrived) {
            AndroidView({ KeepsSwipes(it).apply { addView(picker) } }, Modifier.fillMaxSize())
            LaunchedEffect(Unit) {
                drawn()
                made = true
            }
        }
    }
}

/** What's in it scrolls, rather than the sheet it's on moving. (The sheet's handle still does.) */
private class KeepsSwipes(context: Context) : FrameLayout(context) {
    override fun onInterceptTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) parent?.requestDisallowInterceptTouchEvent(true)
        return false
    }
}
