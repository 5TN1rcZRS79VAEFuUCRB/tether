package xyz.t3500000.tether.ui

import android.content.Context
import android.content.res.Configuration
import android.os.Build
import android.os.SystemClock
import android.view.ViewTreeObserver
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.calls.Shown
import xyz.t3500000.tether.calls.clock
import xyz.t3500000.tether.calls.toAskForCall
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.Anew
import xyz.t3500000.tether.look.Ask
import xyz.t3500000.tether.look.Fades
import xyz.t3500000.tether.look.Ground
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.InSight
import xyz.t3500000.tether.look.LocalCovered
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Middle
import xyz.t3500000.tether.look.Nothing
import xyz.t3500000.tether.look.Pages
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Ringed
import xyz.t3500000.tether.look.Rise
import xyz.t3500000.tether.look.Rising
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.StaysPutAway
import xyz.t3500000.tether.look.TetherTheme
import xyz.t3500000.tether.look.drawn
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.passed
import xyz.t3500000.tether.toast

/** With [overLock], it may be over the lock screen, where a call came up. */
@Composable
fun App(tether: Tether, overLock: Boolean) {
    val client by tether.client.collectAsStateWithLifecycle()
    val starting by tether.starting.collectAsStateWithLifecycle()
    val problem by tether.problem.collectAsStateWithLifecycle()
    val signedOut by tether.signedOut.collectAsStateWithLifecycle()
    val call by tether.calls.active.collectAsStateWithLifecycle()
    val ringing by tether.calls.ringing.collectAsStateWithLifecycle()
    val askForCall = rememberCallPermissions()
    val context = LocalContext.current
    val density = LocalDensity.current
    StaysPutAway()
    val openings = remember(client, density) { client?.let { Openings(tether, it, density) } }
    // Opened by a notification, or to send something to a chat, it's there at once with that one and everything on it, which is read first.
    fun asked() = tether.openRequest.value ?: tether.shareRequest.value?.chat
    var ready by remember { mutableStateOf(asked() == null) }
    LaunchedEffect(openings) {
        if (openings == null) return@LaunchedEffect
        asked()?.let { openings.read(it, null) }
        ready = true
    }
    // Pressed on a notification. Tether may only just have been started by that: its account has to be open first.
    val ask by rememberUpdatedState(askForCall)
    LaunchedEffect(Unit) {
        tether.answerRequest.filterNotNull().collect { (conversation, call, video) ->
            tether.answerRequest.value = null
            tether.awaitClient() ?: return@collect
            ask(video) { tether.calls.join(conversation, call, video) }
        }
    }
    LaunchedEffect(Unit) {
        tether.callRequest.filterNotNull().collect { (conversation, video) ->
            tether.callRequest.value = null
            tether.awaitClient() ?: return@collect
            if (!inACall(tether, conversation, context)) ask(video) { tether.calls.start(conversation, video) }
        }
    }
    LaunchedEffect(Unit) {
        tether.joinRequest.filterNotNull().collect { conversation ->
            tether.joinRequest.value = null
            val going = tether.callIn(conversation)
            when {
                inACall(tether, conversation, context) -> Unit
                going == null -> toast(context, "The call is over.")
                else -> ask(false) { tether.calls.join(conversation, going.callId, false) }
            }
        }
    }
    // Calls cover everything, and leave the chat as it was underneath.
    // "Back to Chat" tucks the call into a bar above the app, and the bar
    // brings it back. Writing to them opens their chat, too.
    val current = call
    val incoming = ringing
    val callHidden = current?.hidden?.collectAsStateWithLifecycle()?.value ?: false
    val shrunk = shrunk()
    val over = current?.takeIf { !callHidden } ?: incoming
    val scope = rememberCoroutineScope()
    val rise = remember { Rise<Any>(over) }
    // Over a locked phone there's only the call to be seen. It stays until the lock screen is back.
    val locked = overLock && over == null && phoneIsLocked()
    InSight.Follow { tether.openRequest.first { it == null } }
    if (!locked) rise.go(over, Looks.jumps || shrunk)
    // The bar is there before the call has gone down to it, and only goes once that's over it again.
    val bars = remember { arrayOf<Call?>(null) }
    if (over == null || rise.covers) bars[0] = current?.takeIf { callHidden }
    val bar = bars[0]
    // Whoever rang stays on the page when they're answered.
    val lately = (current ?: rise.page).let { (it as? Call)?.rang ?: it }
    val page = remember(lately) { CallPage() }
    DisposableEffect(current) { onDispose(Shown::forget) }
    val me by tether.me.collectAsStateWithLifecycle()
    // Tether's own colour, until there's somebody, and their chats.
    TetherTheme(me?.takeIf { client != null }?.let { Hues.of(it.username) } ?: Hue.of(1)) {
    Box(Modifier.fillMaxSize().background(Shade.side).focusWhenAsked()) {
        val signedIn = client
        val waits = starting || signedIn != null && !ready
        // Words, as Android can close Tether and bring back which pages were open: the same ones have to lead there.
        val kind = when {
            waits -> "starting"
            problem != null -> "problem"
            signedIn == null -> "welcome"
            signedOut -> "out"
            else -> "chats"
        }
        HoldsBack(waits && over == null)
        // Screen readers don't read the chat behind a call.
        val covered = over != null || locked
        // Nor does its keyboard stay over the call.
        val focus = LocalFocusManager.current
        LaunchedEffect(covered) { if (covered) focus.clearFocus() }
        CompositionLocalProvider(LocalCovered provides (covered || shrunk), LocalEmojis provides tether.emojis) {
        AsItWas(shrunk) {
        Column(
            Modifier.fillMaxSize().then(if (covered) Modifier.clearAndSetSemantics {} else Modifier)
                .then(if (locked) passed.drawWithContent {} else Modifier),
        ) {
            // When the call is over, everything goes up with it; under a page that's nothing to look at.
            val part = animateFloatAsState(
                if (bar != null) 1f else 0f, if (bar != null || covered || Looks.still) snap() else tween(250), label = "bar",
            )
            val goes by remember { derivedStateOf { part.value > 0f } }
            val last = lasting(bar)
            val shown = bar ?: last.takeIf { goes }
            if (shown != null) key(shown) {
                CallBar(tether, shown, { if (bar != null) 1f else part.value }, goes = bar == null) { shown.hidden.value = false }
            }
            // The bar already keeps clear of the status bar.
            val freed by rememberUpdatedState { if (bar == null && goes) 1 - part.value else 0f }
            CompositionLocalProvider(LocalFreed provides { freed() }) {
                Box(Modifier.weight(1f).then(if (shown != null) Modifier.consumeWindowInsets(WindowInsets.statusBars) else Modifier)) {
                    Anew(kind, Modifier.fillMaxSize()) {
                        when {
                            waits -> Starting()
                            problem != null -> NotOpened(tether, problem!!)
                            signedIn == null || openings == null -> Onboarding(tether)
                            signedOut -> SignedOut(tether, remember(signedIn) { signedIn.account().username })
                            else -> Signedin(
                                tether,
                                signedIn,
                                openings,
                                onCall = { conversation, video ->
                                    if (!inACall(tether, conversation, context)) {
                                        askForCall(video) { tether.calls.start(conversation, video) }
                                    }
                                },
                                onJoin = { conversation, call, video ->
                                    if (!inACall(tether, conversation, context)) {
                                        askForCall(video) { tether.calls.join(conversation, call, video) }
                                    }
                                },
                            )
                        }
                    }
                }
            }
        }
        }
        }
        // There's no room for these in the small window.
        if (!shrunk) Rising(rise) { what ->
            if (what is Call) {
                val hide = {
                    Shown.keep()
                    what.hidden.value = true
                }
                CallScreen(what, page, tether.calls, there = rise.up, onHide = { context.unlocked(hide) }) {
                    context.unlocked {
                        // Their chat is already there when the call goes down.
                        scope.launch {
                            tether.openRequest.value = what.conversationId
                            withTimeoutOrNull(700) {
                                tether.openRequest.first { it == null }
                                drawn()
                            }
                            hide()
                        }
                    }
                }
            } else if (what is Ringing) {
                IncomingCall(what, page, tether.calls, there = rise.up) { video ->
                    tether.calls.answering()
                    askForCall(video) { tether.calls.answer(video) }
                }
            }
        }
        SmallWindow(tether, current, page, shrunk)
    }
    }
}

/** One call at a time: this shows the one going on, if there's any. */
private fun inACall(tether: Tether, wanted: String, context: Context): Boolean {
    val active = tether.calls.active.value ?: return false
    active.hidden.value = false
    if (active.conversationId != wanted) toast(context, "Leave the current call first.")
    return true
}

/**
 * While Tether is only the small window, everything else stays as it was, at
 * its size: beside the list on a tablet, a chat would lose its place.
 */
@Composable
private fun AsItWas(shrunk: Boolean, content: @Composable () -> Unit) {
    val now = LocalConfiguration.current
    val was = remember { Was(now) }
    if (!shrunk) was.looks = now
    CompositionLocalProvider(LocalConfiguration provides was.looks) {
        Box(
            Modifier.layout { measurable, room ->
                if (!shrunk) was.room = room
                val all = measurable.measure(was.room ?: room)
                layout(room.maxWidth, room.maxHeight) { if (!shrunk) all.place(0, 0) }
            },
        ) { content() }
    }
}

private class Was(var looks: Configuration, var room: Constraints? = null)

/** Most often it's a blink, and then the chats are there: only say so when it isn't. */
@Composable
private fun Starting() {
    var late by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(LATE)
        late = true
    }
    Fades(late, Modifier.fillMaxSize()) { Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() } }
}

private const val LATE = 800L

/** As long as Tether [waits] at its start, Android's own picture with the sign stays, and then gives way to what there is to see. */
@Composable
private fun HoldsBack(waits: Boolean) {
    val view = LocalView.current
    val now by rememberUpdatedState(waits)
    DisposableEffect(view) {
        val till = SystemClock.uptimeMillis() + LATE
        val first = object : ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                if (now && SystemClock.uptimeMillis() < till) return false
                view.viewTreeObserver.removeOnPreDrawListener(this)
                return true
            }
        }
        view.viewTreeObserver.addOnPreDrawListener(first)
        onDispose { view.viewTreeObserver.removeOnPreDrawListener(first) }
    }
}

/** How much of the status bar's place, of 1, a call's bar has given free on its way up: as much of it has the colour of what's under it. */
internal val LocalFreed = staticCompositionLocalOf { { 0f } }

/** Over everything while a call goes on behind it: back to it, or mute and leave from here. At the end it [goes], and there's only [part] of it. */
@Composable
private fun CallBar(tether: Tether, call: Call, part: () -> Float, goes: Boolean, onReturn: () -> Unit) {
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val status by call.status.collectAsStateWithLifecycle()
    val chats by tether.chats.collectAsStateWithLifecycle()
    val hue = Hues.of(call.title)
    val above = WindowInsets.statusBars
    Row(
        Modifier.layout { measurable, room ->
            val bar = measurable.measure(room)
            // What's under it looks after the status bar by itself again once it's gone.
            val high = lerp(above.getTop(this), bar.height, part())
            layout(bar.width, high) { bar.placeWithLayer(0, high - bar.height) { alpha = (part() * 2 - 1).coerceIn(0f, 1f) } }
        }.then(if (goes) passed.clearAndSetSemantics {} else Modifier).fillMaxWidth()
            // Held sideways, the camera is at its end.
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .padding(start = 10.dp, end = 10.dp, top = 2.dp, bottom = 7.dp).clip(RoundedCornerShape(13.dp)).background(hue.middle)
            .clickable(onClickLabel = "go back to the call", role = Role.Button, onClick = onReturn)
            .heightIn(min = 48.dp).padding(start = 10.dp, end = 5.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        val picture = rememberPicture(tether, chats?.firstOrNull { it.id == call.conversationId }?.let(::pictureId))
        Ringed(call.title, 32.dp, picture, thick = 2.dp, gap = 1.5.dp)
        Column(Modifier.weight(1f)) {
            Text(call.title, Modifier.melts(call.title), style = look(14.0, FontWeight.Bold), maxLines = 1, overflow = TextOverflow.Ellipsis)
            val lasts = callLasts(call)
            val says = status ?: lasts?.let(::minutesSoFar)?.let { "On a call for $it" } ?: "On a call"
            Text(
                status ?: lasts?.let(::clock) ?: "On a call", Modifier.clearAndSetSemantics { text = AnnotatedString(says) }.melts(status),
                color = hue.line, maxLines = 1, overflow = TextOverflow.Ellipsis,
                style = look(12.5).copy(fontFeatureSettings = "tnum"),
            )
        }
        Row {
            SignButton(if (microphone) "Mute" else "Unmute", if (microphone) Sign.Mic else Sign.MicOff) { tether.calls.setMicrophone(!microphone) }
            SignButton("Leave", Sign.PhoneOff, tint = Shade.bad) { tether.calls.hangUp() }
        }
    }
}

/** Ask for what a call needs, then go ahead whatever the answer: without the
 * microphone you can still listen and watch. */
@Composable
private fun rememberCallPermissions(): (Boolean, () -> Unit) -> Unit {
    var then by remember { mutableStateOf<(() -> Unit)?>(null) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { answers ->
        // Without any, the question itself is gone: Tether was opened anew, from a notification.
        if (answers.isNotEmpty()) {
            then?.invoke()
            then = null
        }
    }
    val context = LocalContext.current
    return { video, next ->
        val wanted = context.toAskForCall(video)
        if (wanted.isEmpty()) {
            next()
        } else {
            then = next
            launcher.launch(wanted.toTypedArray())
        }
    }
}

@Composable
private fun Signedin(
    tether: Tether,
    client: TetherClient,
    openings: Openings,
    onCall: (String, Boolean) -> Unit,
    onJoin: (String, String, Boolean) -> Unit,
) {
    /** Opened by a notification or for something to send: at once there, not by way of the list or what was open when Android closed Tether. */
    val first = remember {
        val share = tether.shareRequest.value
        val chat = tether.openRequest.value ?: share?.chat?.takeIf(openings::has)
        chat?.let { CHAT + it } ?: SHARE.takeIf { share != null && share.chat == null }
    }
    val saved = rememberSaveable { mutableStateOf(emptyList<String>()) }
    val savedOver = rememberSaveable { mutableStateOf(emptyList<String>()) }
    /** The pages over the list of chats, the last one on top, */
    var pages by remember { saved.apply { if (first != null) value = listOf(first) } }
    /** and those about the chat that's open, over it, so it's still there as it was underneath. */
    var over by remember { savedOver.apply { if (first != null) value = emptyList() } }
    /** The message a chat should open at, for the moment that takes. */
    var goTo by remember { mutableStateOf<Pair<String, String>?>(null) }
    /** A chat that's just being read, to be opened then. */
    val coming = remember { arrayOf<Job?>(null) }
    val focus = LocalFocusManager.current
    val partOf by tether.partOf.collectAsStateWithLifecycle()
    /** The chat a page shows, or the one that this has become part of. */
    fun chatOn(page: String) = page.removePrefix(CHAT).let { partOf[it] ?: it }
    fun show(vararg now: String) { coming[0]?.cancel(); pages = now.toList(); over = emptyList() }
    fun back() = show(*pages.dropLast(1).toTypedArray())
    fun overBack() { over = over.dropLast(1) }
    fun go(page: String) { focus.clearFocus(); over = over + page }
    val scope = rememberCoroutineScope()
    /** At that message, if there's one. Its page comes in with everything on it: that's read first, which takes no time anybody would notice. */
    fun openChat(id: String, message: String? = null) {
        coming[0]?.cancel()
        fun open() {
            goTo = message?.let { id to it }
            pages = listOf(CHAT + id)
            over = emptyList()
        }
        if (pages == listOf(CHAT + id)) return open()
        coming[0] = scope.launch {
            openings.read(partOf[id] ?: id, message)
            open()
        }
    }
    val requested by tether.openRequest.collectAsStateWithLifecycle()
    LaunchedEffect(requested) {
        requested?.let { openChat(it) }
        coming[0]?.join()
        // Now it's there.
        tether.openRequest.value = null
    }
    val shared by tether.shareRequest.collectAsStateWithLifecycle()
    LaunchedEffect(shared) {
        val now = shared ?: return@LaunchedEffect
        // Straight into the chat that was chosen in the share sheet, if one was.
        val chat = now.chat?.takeIf {
            withContext(Dispatchers.IO) { runCatching { client.conversation(it).state == ConversationState.ACTIVE }.getOrDefault(false) }
        }
        if (chat == null) {
            show(SHARE)
        } else {
            tether.sharing.value = chat to now
            tether.shareRequest.value = null
            openChat(chat)
        }
    }

    // On a tablet the list stays beside what's open.
    val window = LocalConfiguration.current
    val wide = window.smallestScreenWidthDp >= 600 && window.screenWidthDp >= 720
    // The list is where you left it when you come back.
    val places = rememberSaveableStateHolder()
    val list: @Composable () -> Unit = {
        places.SaveableStateProvider("list") {
            Conversations(
                tether, client,
                selected = pages.firstOrNull()?.takeIf { wide && it.startsWith(CHAT) }?.let(::chatOn),
                onOpen = ::openChat,
                onClose = { show() },
                // With the camera only if you turn it on.
                onJoin = { conversation, call -> onJoin(conversation, call, false) },
                onNew = { show(NEW_CHAT) },
                onAccount = { show(ACCOUNT) },
            )
        }
    }
    val content: @Composable () -> Unit = {
        Pages(pages, ::back) { page ->
            when {
                page == null && wide -> {
                    val chats by tether.chats.collectAsStateWithLifecycle()
                    if (chats?.isEmpty() == true) Message("Your chats open here.", Sign.MessagesSquare)
                    else Message("Pick Up Where You Left Off", Sign.MessagesSquare, "Choose a chat from the list, or start a new one.") {
                        QuietButton("New Chat", sign = Sign.SquarePen) { show(NEW_CHAT) }
                    }
                }
                page == null -> list()
                page == NEW_CHAT -> NewChatPage(tether, client, ::back, onGroup = { pages = pages + NEW_GROUP }, onOpen = { openChat(it) })
                page == NEW_GROUP -> NewGroupPage(tether, client, ::back, onOpen = { openChat(it) })
                page == ACCOUNT -> AccountPage(
                    tether, client, ::back,
                    onLink = { pages = pages + LINK },
                    onEmojis = { pages = pages + EMOJIS },
                    onBlocked = { pages = pages + BLOCKED },
                    onCredits = { pages = pages + CREDITS },
                )
                page == EMOJIS -> EmojisPage(tether, client, ::back)
                page == BLOCKED -> BlockedPage(tether, client, ::back)
                page == CREDITS -> CreditsPage(::back)
                page == LINK -> LinkDevicePage(tether, client, ::back)
                page == SHARE -> {
                    SharePage(tether, client, ::back) { chat ->
                        tether.sharing.value = tether.shareRequest.value?.let { chat to it }
                        tether.shareRequest.value = null
                        openChat(chat)
                    }
                    // Left without choosing: forget it.
                    DisposableEffect(Unit) { onDispose { tether.shareRequest.value = null } }
                }
                else -> {
                    val conversation = chatOn(page)
                    Pages(over, ::overBack) { top ->
                        when {
                            top == null -> Chat(
                                tether, client, conversation,
                                openings,
                                goTo = goTo?.takeIf { chatOn(it.first) == conversation }?.second,
                                onThere = { goTo = null },
                                beside = wide,
                                onBack = ::back,
                                onDetails = { go(DETAILS) },
                                onForward = { go(FORWARD + it.joinToString(",")) },
                                onReport = { user, message -> go("$REPORT$user:${message.orEmpty()}") },
                                onCall = { video -> onCall(conversation, video) },
                                onJoin = { call, video -> onJoin(conversation, call, video) },
                            )
                            top == DETAILS -> DetailsPage(
                                tether, client, conversation, ::overBack,
                                onOpen = { openChat(it) },
                                onCall = { video -> onCall(conversation, video) },
                                onSearch = { go(SEARCH) },
                                onShared = { go(SHARED) },
                                onSafety = { go(SAFETY) },
                                onAddPeople = { go(ADD_PEOPLE) },
                                onForward = { go(FORWARD + it.joinToString(",")) },
                                onReport = { go("$REPORT$it:") },
                                onGone = ::back,
                            )
                            top == SEARCH -> SearchChatPage(tether, client, conversation, ::overBack) { openChat(conversation, it) }
                            top == SHARED -> SharedPage(
                                client, conversation, ::overBack,
                                onShow = { openChat(conversation, it) },
                                onForward = { go(FORWARD + it.joinToString(",")) },
                            )
                            top == SAFETY -> SafetyPage(client, conversation, ::overBack)
                            top == ADD_PEOPLE -> AddPeoplePage(tether, client, conversation, ::overBack)
                            top.startsWith(REPORT) -> {
                                val (user, message) = top.removePrefix(REPORT).split(':', limit = 2)
                                ReportPage(client, conversation, user, message.ifEmpty { null }, ::overBack) { blocked ->
                                    // A chat with somebody who's blocked is gone.
                                    val alone = runCatching { client.conversation(conversation).kind == ConversationKind.DM }.getOrDefault(false)
                                    if (blocked && alone) back() else overBack()
                                }
                            }
                            else -> ForwardPage(tether, client, conversation, top.removePrefix(FORWARD).split(','), ::overBack)
                        }
                    }
                }
            }
        }
    }
    if (wide) {
        val edges = WindowInsets.safeDrawing
        Row(Modifier.fillMaxSize()) {
            Box(Modifier.width(340.dp).fillMaxHeight().consumeWindowInsets(edges.only(WindowInsetsSides.End))) { list() }
            Box(Modifier.weight(1f).fillMaxHeight().consumeWindowInsets(edges.only(WindowInsetsSides.Start))) {
                CompositionLocalProvider(LocalGround provides Ground.Beside) { content() }
            }
        }
    } else {
        content()
    }
}

private const val CHAT = "chat:"
private const val NEW_CHAT = "new chat"
private const val NEW_GROUP = "new group"
private const val ACCOUNT = "account"
private const val LINK = "link"
private const val CREDITS = "credits"
private const val EMOJIS = "emojis"
private const val BLOCKED = "blocked"
private const val SHARE = "share"
private const val DETAILS = "details"
private const val SEARCH = "search"
private const val SHARED = "shared"
private const val SAFETY = "safety"
private const val ADD_PEOPLE = "add people"
private const val FORWARD = "forward:"
private const val REPORT = "report:"

/**
 * Before Android 9, the first thing that can have the focus is handed it
 * whenever nothing else has it. A field brings the keyboard along: on opening
 * the app, on coming back to the chats, over a call. So here a field gets it
 * only by a tap, or when the app itself asks.
 */
@Composable
private fun Modifier.focusWhenAsked(): Modifier {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) return this
    val input = LocalInputModeManager.current
    return focusProperties {
        onEnter = {
            // With the keys of a keyboard, the focus moves as it should.
            if (requestedFocusDirection != FocusDirection.Enter && input.inputMode == InputMode.Touch) cancelFocusChange()
        }
    }.focusGroup()
}

/** Nothing else to show but this. */
@Composable
private fun Message(title: String, sign: Sign, text: String? = null, actions: (@Composable ColumnScope.() -> Unit)? = null) {
    Box(Modifier.fillMaxSize().background(LocalGround.current.under).windowInsetsPadding(edges())) {
        Middle(PaddingValues()) { Nothing(title, sign, text, actions = actions) }
    }
}

/** The account on this phone can't be opened: why, and the ways on. */
@Composable
private fun NotOpened(tether: Tether, problem: String) {
    var erasing by remember { mutableStateOf(false) }
    Message("Couldn't Open Your Account", Sign.TriangleAlert, problem) {
        MainButton("Try Again", onClick = tether::open)
        QuietButton("Erase and Start Over") { erasing = true }
    }
    if (erasing) AskToErase(tether) { erasing = false }
}

/** In place of the chats, which whoever has this phone now shouldn't get to read. */
@Composable
private fun SignedOut(tether: Tether, username: String) {
    var erasing by remember { mutableStateOf(false) }
    Message(
        "Signed Out", Sign.LogOut,
        "This phone isn't part of $username's account any more: it was removed on another device, or the account was restored somewhere " +
            "else or deleted. Messages and calls don't come in here.",
    ) { MainButton("Erase and Start Over") { erasing = true } }
    if (erasing) AskToErase(tether) { erasing = false }
}

@Composable
private fun AskToErase(tether: Tether, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    Ask("Erase Tether on this phone?", "Erase", true, onDone, { scope.launch { tether.erase() } }, danger = true) {
        Text("The chats on it are erased. Any on your other devices stay there.")
    }
}
