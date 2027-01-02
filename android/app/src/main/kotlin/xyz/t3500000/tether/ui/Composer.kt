package xyz.t3500000.tether.ui

import android.net.Uri
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.content.ReceiveContentListener
import androidx.compose.foundation.content.consume
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isAltPressed
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import xyz.t3500000.tether.Outgoing
import xyz.t3500000.tether.Picks
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Account
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.MessageStatus
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.pastedAsFile
import xyz.t3500000.tether.look.About
import xyz.t3500000.tether.look.Anew
import xyz.t3500000.tether.look.AroundWords
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Climb
import xyz.t3500000.tether.look.Fades
import xyz.t3500000.tether.look.Fading
import xyz.t3500000.tether.look.Field
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.MakesWay
import xyz.t3500000.tether.look.OutFromBehind
import xyz.t3500000.tether.look.Prompt
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.RecordingDot
import xyz.t3500000.tether.look.RowButton
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.Strand
import xyz.t3500000.tether.look.Written
import xyz.t3500000.tether.look.eased
import xyz.t3500000.tether.look.edged
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.of
import xyz.t3500000.tether.look.ready
import xyz.t3500000.tether.look.rememberMakesWay
import xyz.t3500000.tether.look.saysButton
import xyz.t3500000.tether.look.signOf
import xyz.t3500000.tether.look.strandEnd
import xyz.t3500000.tether.look.turns
import xyz.t3500000.tether.look.written

/** How large your picture is beside the box. */
private const val YOU = 38

private val writtenWords = look(16.0)
private val errorWords = look(13.0)
private val answeringName = look(13.5, FontWeight.SemiBold)
private val answeringWords = look(13.5)
private val mentionWords = look(15.5, FontWeight.SemiBold)

/** Where you write, at the end of the line: beside your picture, and what goes with it above. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun Composer(
    tether: Tether,
    client: TetherClient,
    you: Account,
    field: TextFieldState,
    error: String?,
    /** Pictures and files pasted, dropped here, or from the keyboard, as GIFs are, go there too. */
    picks: Picks,
    onLook: (Outgoing) -> Unit,
    /** There are messages, whose line ends here. */
    begun: Boolean,
    enabled: Boolean,
    /** Who it goes to. */
    to: String?,
    /** Who can be mentioned. */
    people: List<Person>,
    replyingTo: Message?,
    /** Brings the cursor here. */
    focus: FocusRequester,
    /** Goes up when Reply is chosen: that does, too. */
    replies: Int,
    /** Something else is in front, a message's menu, say: whether something was being written here with the keyboard up. */
    onLeft: (Boolean) -> Unit,
    /** What was sent isn't among the messages yet: until it is, nothing here gets lower. */
    waits: () -> Boolean,
    /** What it was a moment ago goes to the chat. */
    written: Written,
    climb: Climb,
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
    val mine = LocalMine.current
    val source = remember { MutableInteractionSource() }
    val writing by source.collectIsFocusedAsState()
    val window = LocalWindowInfo.current
    val ime = WindowInsets.ime
    val density = LocalDensity.current
    val left by rememberUpdatedState(onLeft)
    LaunchedEffect(window, ime, density) {
        snapshotFlow { window.isWindowFocused }.collect { here -> if (!here) left(writing && ime.getBottom(density) > 0) }
    }
    val draft = field.text.toString()
    if (draft.isNotEmpty()) SideEffect { climb.hops.overwritten() }
    val lit = animateFloatAsState(if (writing) 1f else 0f, turns(), label = "lit")
    val words = animateFloatAsState(if (recorder == null) 1f else 0f, turns(), label = "words")
    val own by LocalEmojis.current.own.collectAsStateWithLifecycle()
    /** The microphone button is held down. Let go early, or slid up, it records by itself. */
    var held by remember { mutableStateOf(false) }
    var slid by remember { mutableFloatStateOf(0f) }
    val keyboard = LocalSoftwareKeyboardController.current
    val way = rememberMakesWay()
    LaunchedEffect(replies) {
        if (replies > 0) runCatching {
            focus.requestFocus()
            // It may have been put away while the cursor was here.
            keyboard?.show()
        }
    }
    Column(
        Modifier.fillMaxWidth().besideTheEdges().then(if (begun) Modifier.strandEnd(mine, 13f + YOU / 2, YOU / 2f) { climb.cut } else Modifier)
            .padding(end = 10.dp, top = 4.dp, bottom = 8.dp),
    ) {
        val beside = Modifier.padding(start = Strand.WORDS.dp, bottom = 6.dp)
        OutFromBehind(replyingTo, waits(), climb.goes) { Answering(client, it, written, beside, onCancelReply) }
        OutFromBehind(error) { Text(it, beside.semantics { liveRegion = LiveRegionMode.Polite }, Shade.bad, style = errorWords) }
        OutFromBehind(picks.takeIf { recorder == null && it.any }, waits(), climb.goes) {
            Box(beside.height(PICKED.dp)) { PickedRow(it, written, onLook) }
        }
        // What's written has its place before these get theirs: with a phone on its side there may be none.
        val room = Modifier.weight(1f, fill = false)
        Mentions(tether, field, if (recorder == null && writing) people else emptyList(), room, beside)
        if (recorder == null) Offers(tether, client, remember(field) { FieldDraft(field) }, writing, room, beside) {
            runCatching { focus.requestFocus() }
            keyboard?.show()
        }
        Row(verticalAlignment = Alignment.Bottom) {
            Avatar(
                you.username, YOU.dp, rememberPicture(tether, you.userId),
                Modifier.padding(start = (Strand.X - YOU / 2).dp, end = 6.dp, bottom = 5.dp),
            )
            val round = 14.dp
            // The buttons stay at the bottom as the text grows.
            Row(
                Modifier.weight(1f).background(Shade.up, RoundedCornerShape(round)).edged(Shade.highest, round) { lit.value }.padding(5.dp),
                verticalAlignment = Alignment.Bottom,
            ) {
                Attach(enabled, recorder != null, held, way, onCamera, onMedia, onFile, onCancelRecording)
                Box(Modifier.weight(1f)) {
                    // Under the recording it's still there: the keyboard would go with it, and the button from under the finger.
                    Row(
                        Modifier.graphicsLayer { alpha = words.value }.then(if (recorder != null) Modifier.clearAndSetSemantics {} else Modifier),
                        verticalAlignment = Alignment.Bottom,
                    ) {
                        BasicTextField(
                            field,
                            Modifier.weight(1f).eased(waits = waits, quick = climb::quick)
                                .contentReceiver(rememberPasted(picks, field)).focusRequester(focus)
                                .semantics { contentDescription = to?.let { "Message $it" } ?: "Message" }
                                .onPreviewKeyEvent { event ->
                                    val up = event.type == KeyEventType.KeyDown && event.key == Key.DirectionUp &&
                                        !event.isShiftPressed && !event.isCtrlPressed && !event.isAltPressed
                                    if (up && draft.isEmpty()) onEditLast()
                                    up && draft.isEmpty()
                                },
                            enabled = enabled,
                            textStyle = writtenWords.written.copy(Shade.ink),
                            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                            lineLimits = TextFieldLineLimits.MultiLine(maxHeightInLines = 6),
                            outputTransformation = ownInColour(own, mine.line),
                            onTextLayout = { written.looks = it },
                            interactionSource = source,
                            cursorBrush = SolidColor(mine.line),
                            decorator = { words ->
                                Box(Modifier.heightIn(min = 38.dp).padding(horizontal = 4.dp, vertical = 8.dp), Alignment.CenterStart) {
                                    val prompt = to?.let { "Message $it" } ?: "Message"
                                    Prompt(prompt, draft.isEmpty(), writtenWords, Modifier.graphicsLayer { alpha = climb.hops.clear })
                                    Box(Modifier.onPlaced { written.place = it }) { words() }
                                }
                            },
                            scrollState = written.scroll,
                        )
                        Fades(draft.isEmpty()) {
                            SignButton("Take Photo", Sign.Camera, room = 38.dp, tint = Shade.dim, enabled = enabled) {
                                way.go()
                                onCamera()
                            }
                        }
                    }
                    Fading(recorder?.let { Recorded(it, held, slid) }, Modifier.matchParentSize()) { RecordingBar(it, Modifier.fillMaxSize()) }
                }
                Box(Modifier.size(38.dp)) {
                    val speaks = recorder != null || draft.isBlank() && !picks.any
                    // Whichever is to be there is over the other one while they change places.
                    Fades(speaks, Modifier.zIndex(if (speaks) 1f else 0f)) {
                        RecordButton(recorder, held, enabled, onRecord, { held = it }, { slid = it }, onCancelRecording, onSendRecording)
                    }
                    // Once everything that's meant to go is ready.
                    Fades(!speaks, Modifier.zIndex(if (speaks) 0f else 1f)) { SendButton(enabled && picks.preparing.isEmpty(), onSend) }
                }
            }
        }
    }
}

/** What's pasted or dropped is picked to send when it isn't text, or too long for a message. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun rememberPasted(picks: Picks, field: TextFieldState): ReceiveContentListener = remember(picks, field) {
    ReceiveContentListener { content ->
        val files = mutableListOf<Uri>()
        val rest = content.consume { item ->
            val text = item.text?.toString()
            // It replaces what's selected.
            val selected = field.selection
            if (text != null && pastedAsFile(field.text.removeRange(selected.min, selected.max).toString(), text)) {
                picks.addText(text)
                field.edit { replace(selected.min, selected.max, "") }
                true
            } else item.uri?.takeIf { it.scheme == "content" }?.let(files::add) ?: false
        }
        picks.add(files)
        rest
    }
}

/** What the next message answers. */
@Composable
private fun Answering(client: TetherClient, message: Message, written: Written, modifier: Modifier, onCancel: () -> Unit) {
    val hue = if (message.outgoing) LocalMine.current else Hues.of(message.senderUsername)
    Row(modifier.fillMaxWidth().heightIn(min = 36.dp).melts(message.id), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).onPlaced { written.answered = it }.clearAndSetSemantics {
                val words = signOf(message.preview)?.second ?: message.preview
                contentDescription = "Replying to ${if (message.outgoing) "yourself" else message.senderUsername}: $words"
            },
            Arrangement.spacedBy(6.dp),
            Alignment.CenterVertically,
        ) {
            Icon(Sign.Reply, null, Modifier.padding(end = 2.dp), hue.line, 16.dp)
            Text(
                if (message.outgoing) "You" else message.senderUsername, style = answeringName.of(hue),
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            (message.body as? MessageBody.Attachment)?.attachment?.takeIf { it.mime.startsWith("image/") }
                ?.let { QuotedPicture(client, it, 24.dp) }
            About(message.preview, answeringWords, Shade.dim)
        }
        SignButton("Cancel Reply", Sign.X, across = 18.dp, room = 36.dp, tint = Shade.dim, onClick = onCancel)
    }
}

/** "@" and the start of a name, right before the cursor: whom it could be. */
@Composable
private fun Mentions(tether: Tether, field: TextFieldState, people: List<Person>, room: Modifier, modifier: Modifier) {
    val start = nameBegun(field)
    val meant = if (start == null) emptyList() else people.filter { it.username.startsWith(start) && it.username != start }.take(5)
    Meant(meant.takeIf { it.isNotEmpty() }, room, modifier) { those ->
        those.forEach { person ->
            Row(
                Modifier.fillMaxWidth().clickable(role = Role.Button) {
                    val begun = nameBegun(field) ?: return@clickable
                    val draft = field.text.toString()
                    val typed = draft.take(field.selection.start)
                    val before = typed.dropLast(begun.length) + person.username + " "
                    field.edit {
                        replace(0, length, before + draft.drop(typed.length).trimStart())
                        selection = TextRange(before.length)
                    }
                }.heightIn(min = MEANT.dp).padding(horizontal = 10.dp),
                Arrangement.spacedBy(10.dp),
                Alignment.CenterVertically,
            ) {
                Avatar(person.username, 28.dp, rememberPicture(tether, person.userId))
                Text(
                    person.username, style = mentionWords.of(Hues.of(person.username)), maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/**
 * A list over what's being written, of who or what that may mean. It takes the
 * [room] there is, and none if that's too low for one of them. What's [last]
 * is always in sight, however many come before it.
 */
@Composable
internal fun <T : Any> Meant(
    what: T?,
    room: Modifier,
    modifier: Modifier,
    last: (@Composable ColumnScope.() -> Unit)? = null,
    content: @Composable ColumnScope.(T) -> Unit,
) = OutFromBehind(what, modifier = room) { those ->
    Column(
        modifier.fillMaxWidth().layout { list, there ->
            val all = list.measure(there)
            val least = if (last == null) MEANT else 2 * MEANT
            if (all.height < least.dp.roundToPx()) layout(all.width, 0) {} else layout(all.width, all.height) { all.place(0, 0) }
        }.clip(RoundedCornerShape(14.dp)).background(Shade.higher),
    ) {
        Anew(those, Modifier.weight(1f, fill = false).eased()) { Column(Modifier.verticalScroll(rememberScrollState())) { content(those) } }
        last?.invoke(this)
    }
}

/** How high one in that list is at least. */
internal const val MEANT = 44

/** What's written of a name so far. */
private fun nameBegun(field: TextFieldState): String? =
    if (field.selection.collapsed) NAME_STARTS.find(field.text.take(field.selection.start))?.groupValues?.get(1)?.lowercase() else null

private val NAME_STARTS = Regex("(?:^|\\s)@([A-Za-z0-9_.]*)$")

/** What to add to a message, or while it records, the way out of that. */
@Composable
private fun RowScope.Attach(
    enabled: Boolean,
    recording: Boolean,
    held: Boolean,
    way: MakesWay,
    onCamera: () -> Unit,
    onMedia: () -> Unit,
    onFile: () -> Unit,
    onThrowAway: () -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    val throwAway = "Throw Away the Recording"
    Box(
        Modifier.align(Alignment.Bottom).size(40.dp, 38.dp).then(
            if (recording) Modifier.saysButton(throwAway, does = onThrowAway)
            else Modifier.saysButton("Send a File", enabled) { open = true },
        ).melts(recording to (recording && held)),
        Alignment.Center,
    ) {
        when {
            recording && held -> RecordingDot()
            recording -> SignButton(throwAway, Sign.Trash2, across = 20.dp, room = 38.dp, tint = Shade.bad, onClick = onThrowAway)
            else -> SignButton("Send a File", Sign.Plus, across = 22.dp, room = 38.dp, tint = Shade.dim, enabled = enabled) { open = true }
        }
    }
    if (open) {
        Sheet({ open = false }) { close ->
            Bunch {
                fun opens(what: () -> Unit) {
                    way.go()
                    close(what)
                }
                RowButton("Take Photo", Sign.Camera) { opens(onCamera) }
                RowButton("Photos and Videos", Sign.Image) { opens(onMedia) }
                RowButton("File", Sign.Folder) { opens(onFile) }
            }
        }
    }
}

@Composable
internal fun SendButton(ready: Boolean, onSend: () -> Unit) {
    val mine = LocalMine.current
    Box(
        Modifier.size(38.dp).ready(ready).clip(RoundedCornerShape(10.dp)).background(mine.line)
            .clickable(enabled = ready, role = Role.Button, onClick = onSend),
        Alignment.Center,
    ) { Icon(Sign.ArrowUp, "Send", tint = mine.on) }
}

/** Yours, text, and sent (or on its way). */
internal fun editable(message: Message): Boolean =
    message.outgoing && message.body is MessageBody.Text && message.status != MessageStatus.FAILED

/** How many lines of a message there's room for where it's changed, */
internal const val EDITED = 10

/** and how high each of them is. */
internal val editedLine = writtenWords.lineHeight

/**
 * Changing a message where it is. On a keyboard, Enter saves, Shift+Enter
 * starts a new line and Escape puts it back.
 */
@Composable
internal fun EditBox(
    tether: Tether, client: TetherClient, original: String, around: AroundWords?, onSave: (String) -> Unit, onCancel: () -> Unit,
) {
    var field by remember { mutableStateOf(TextFieldValue(original, TextRange(original.length))) }
    val focus = remember { FocusRequester() }
    var writing by remember { mutableStateOf(false) }
    val keyboard = LocalSoftwareKeyboardController.current
    val mine = LocalMine.current
    val own by LocalEmojis.current.own.collectAsStateWithLifecycle()
    val draft = remember {
        object : Draft {
            override val text get() = field.text
            override val cursor get() = field.selection.takeIf { it.collapsed }?.start
            override fun put(letters: Int, text: String) {
                val end = field.selection.start
                val all = field.text.replaceRange(end - letters, end + swallowed(field.text, end, text), text)
                field = TextFieldValue(all, TextRange(end - letters + text.length))
            }
        }
    }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    Column(Modifier.fillMaxWidth().padding(vertical = AroundWords.OVER.dp)) {
        // A chat has no end to its height, but this needs one to scroll.
        Offers(tether, client, draft, writing, Modifier.heightIn(max = 300.dp), Modifier.padding(bottom = 8.dp)) {
            runCatching { focus.requestFocus() }
            keyboard?.show()
        }
        Field(
            field, { field = it }, "Edit Message",
            Modifier.focusRequester(focus).onFocusChanged { writing = it.isFocused }.onPreviewKeyEvent { event ->
                if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                when {
                    event.key == Key.Enter && !event.isShiftPressed -> { onSave(field.text); true }
                    event.key == Key.Escape -> { onCancel(); true }
                    else -> false
                }
            },
            lines = EDITED,
            style = writtenWords,
            seen = remember(own, mine) { if (own.isEmpty()) VisualTransformation.None else ownSeenInColour(own, mine.line) },
            around = around,
        )
        Row(
            Modifier.align(Alignment.End).padding(top = 8.dp).graphicsLayer { alpha = around?.shown?.coerceIn(0f, 1f) ?: 1f },
            Arrangement.spacedBy(8.dp),
        ) {
            QuietButton("Cancel", small = true, onClick = onCancel)
            MainButton("Save", small = true) { onSave(field.text) }
        }
    }
}
