package xyz.t3500000.tether.ui

import android.Manifest
import android.content.ClipData
import android.content.Intent
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.CallEnd
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.MicOff
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.R
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.PendingLink
import xyz.t3500000.tether.core.TetherClient

/** Whether a call covers the app. */
val LocalCovered = compositionLocalOf { false }

@Composable
fun App(tether: Tether) {
    val client by tether.client.collectAsStateWithLifecycle()
    val starting by tether.starting.collectAsStateWithLifecycle()
    val problem by tether.problem.collectAsStateWithLifecycle()
    val signedOut by tether.signedOut.collectAsStateWithLifecycle()
    val call by tether.calls.active.collectAsStateWithLifecycle()
    val ringing by tether.calls.ringing.collectAsStateWithLifecycle()
    val askForCall = rememberCallPermissions()
    val answer by tether.answerRequest.collectAsStateWithLifecycle()
    LaunchedEffect(answer) {
        val request = answer ?: return@LaunchedEffect
        tether.answerRequest.value = null
        askForCall(request.video) { tether.calls.join(request.conversationId, request.callId, request.video) }
    }
    val callBack by tether.callRequest.collectAsStateWithLifecycle()
    LaunchedEffect(callBack) {
        val (conversation, video) = callBack ?: return@LaunchedEffect
        tether.callRequest.value = null
        tether.awaitClient() ?: return@LaunchedEffect
        if (tether.calls.active.value == null) askForCall(video) { tether.calls.start(conversation, video) }
    }
    // Calls cover everything, and leave the chat as it was underneath.
    // "Back to Chat" tucks the call into a bar above the app, and the bar
    // brings it back.
    val current = call
    val incoming = ringing
    val callHidden = current?.hidden?.collectAsStateWithLifecycle()?.value ?: false
    val bar = current != null && callHidden && incoming == null
    Surface(Modifier.fillMaxSize().focusWhenAsked(), color = MaterialTheme.colorScheme.background) {
        val signedIn = client
        // Screen readers don't read the chat behind a call.
        val covered = (current != null && !callHidden) || incoming != null
        // Nor does its keyboard stay over the call.
        val focus = LocalFocusManager.current
        LaunchedEffect(covered) { if (covered) focus.clearFocus() }
        CompositionLocalProvider(LocalCovered provides covered) {
        Column(Modifier.fillMaxSize().then(if (covered) Modifier.clearAndSetSemantics {} else Modifier)) {
            if (bar && current != null) CallBar(current, tether.calls, onReturn = { current.hidden.value = false })
            // The bar already keeps clear of the status bar.
            Box(Modifier.weight(1f).then(if (bar) Modifier.consumeWindowInsets(WindowInsets.statusBars) else Modifier)) {
                when {
                    starting -> Starting()
                    problem != null -> Message("Tether couldn't open your account on this phone.", problem!!)
                    signedIn == null -> Onboarding(tether)
                    signedOut -> SignedOut(tether, remember(signedIn) { signedIn.account().username })
                    else -> Signedin(
                        tether,
                        signedIn,
                        onCall = { conversation, video ->
                            // One call at a time: show the one going on.
                            val active = tether.calls.active.value
                            if (active != null) {
                                active.hidden.value = false
                            } else {
                                askForCall(video) { tether.calls.start(conversation, video) }
                            }
                        },
                        onJoin = { conversation, call, video ->
                            // Already on a call: show it.
                            val active = tether.calls.active.value
                            if (active != null) {
                                active.hidden.value = false
                            } else {
                                askForCall(video) { tether.calls.join(conversation, call, video) }
                            }
                        },
                    )
                }
            }
        }
        }
        if (current != null && !callHidden) {
            CallScreen(current, tether.calls, onHide = {
                tether.openRequest.value = current.conversationId
                current.hidden.value = true
            })
        } else if (incoming != null) {
            IncomingCall(incoming, tether.calls) { video -> askForCall(video) { tether.calls.answer(video) } }
        }
    }
}

/** Most often it's a blink, and then the chats are there: only say so when it isn't. */
@Composable
private fun Starting() {
    var late by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(800)
        late = true
    }
    if (late) Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
}

/** The bar over the app while a call goes on behind it: back to it, or mute and hang up from here. */
@Composable
private fun CallBar(call: Call, calls: Calls, onReturn: () -> Unit) {
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val status by call.status.collectAsStateWithLifecycle()
    LightSigns(navigation = false)
    Surface(
        Modifier.fillMaxWidth().clickable(onClickLabel = "go back to the call", onClick = onReturn),
        color = CallGreen,
        contentColor = Color.White,
        shadowElevation = 4.dp,
    ) {
        Row(
            // Held sideways, the camera is at its end.
            Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .padding(start = 16.dp, end = 8.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Default.Call, null, Modifier.size(20.dp))
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(call.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
                Text(
                    status ?: callClock(call) ?: "On a call",
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            IconButton({ calls.setMicrophone(!microphone) }) {
                Icon(if (microphone) Icons.Default.Mic else Icons.Default.MicOff, if (microphone) "Mute" else "Unmute")
            }
            FilledIconButton(
                { calls.hangUp() },
                Modifier.size(40.dp),
                colors = IconButtonDefaults.filledIconButtonColors(containerColor = Color(0xFFD93F3F), contentColor = Color.White),
            ) { Icon(Icons.Default.CallEnd, "Hang Up", Modifier.size(20.dp)) }
        }
    }
}

/** Ask for what a call needs, then go ahead whatever the answer: without the
 * microphone you can still listen and watch. */
@Composable
private fun rememberCallPermissions(): (Boolean, () -> Unit) -> Unit {
    var then by remember { mutableStateOf<(() -> Unit)?>(null) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        then?.invoke()
        then = null
    }
    return { video, next ->
        val wanted = buildList {
            add(Manifest.permission.RECORD_AUDIO)
            if (video) add(Manifest.permission.CAMERA)
            if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
        }
        then = next
        launcher.launch(wanted.toTypedArray())
    }
}

@Composable
private fun Signedin(
    tether: Tether,
    client: TetherClient,
    onCall: (String, Boolean) -> Unit,
    onJoin: (String, String, Boolean) -> Unit,
) {
    // The pages over the list of chats, the last one on top.
    // Opened by a notification: at once at its chat, not by way of the list.
    var pages by rememberSaveable { mutableStateOf(listOfNotNull(tether.openRequest.value?.let { CHAT + it })) }
    /** The pages about the chat that's open, over it, so it's still there as it was underneath. */
    var over by rememberSaveable { mutableStateOf(emptyList<String>()) }
    /** The message a chat should open at, for the moment that takes. */
    var goTo by remember { mutableStateOf<Pair<String, String>?>(null) }
    val focus = LocalFocusManager.current
    fun back() { pages = pages.dropLast(1); over = emptyList() }
    fun overBack() { over = over.dropLast(1) }
    fun go(page: String) { focus.clearFocus(); over = over + page }
    fun openChat(id: String, message: String? = null) {
        goTo = message?.let { id to it }
        pages = listOf(CHAT + id)
        over = emptyList()
    }
    val requested by tether.openRequest.collectAsStateWithLifecycle()
    LaunchedEffect(requested) {
        requested?.let { openChat(it) }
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
            pages = listOf(SHARE)
            over = emptyList()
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
                selected = pages.firstOrNull()?.takeIf { wide && it.startsWith(CHAT) }?.removePrefix(CHAT),
                onOpen = ::openChat,
                onClose = { pages = emptyList(); over = emptyList() },
                // With the camera only if you turn it on.
                onJoin = { conversation, call -> onJoin(conversation, call, false) },
                onNew = { pages = listOf(NEW_CHAT); over = emptyList() },
                onAccount = { pages = listOf(ACCOUNT); over = emptyList() },
            )
        }
    }
    val content: @Composable () -> Unit = {
        Pages(pages, ::back) { page ->
            when {
                page == null && wide -> Message("Tether", "Choose a chat, or start a new one.")
                page == null -> list()
                page == NEW_CHAT -> NewChatPage(tether, client, ::back, onGroup = { pages = pages + NEW_GROUP }, onOpen = { openChat(it) })
                page == NEW_GROUP -> NewGroupPage(tether, client, ::back, onOpen = { openChat(it) })
                page == ACCOUNT -> AccountPage(
                    tether, client, ::back,
                    onLink = { pages = pages + LINK },
                    onNotifications = { pages = pages + NOTIFICATIONS },
                    onBlocked = { pages = pages + BLOCKED },
                )
                page == NOTIFICATIONS -> NotificationsPage(tether, client, ::back)
                page == BLOCKED -> BlockedPage(tether, client, ::back)
                page == LINK -> LinkDevicePage(client, ::back)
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
                    val conversation = page.removePrefix(CHAT)
                    // Screen readers don't read what's covered.
                    Box(if (over.isEmpty()) Modifier else Modifier.clearAndSetSemantics {}) {
                        Chat(
                            tether, client, conversation,
                            goTo = goTo?.takeIf { it.first == conversation }?.second,
                            onThere = { goTo = null },
                            onBack = ::back,
                            onDetails = { go(DETAILS) },
                            onForward = { go(FORWARD + it.joinToString(",")) },
                            onCall = { video -> onCall(conversation, video) },
                            onJoin = { call, video -> onJoin(conversation, call, video) },
                        )
                    }
                    Pages(over, ::overBack) { top ->
                        when {
                            top == null -> Box(Modifier.fillMaxSize())
                            top == DETAILS -> DetailsPage(
                                tether, client, conversation, ::overBack,
                                onOpen = { openChat(it) },
                                onCall = { video -> onCall(conversation, video) },
                                onSearch = { go(SEARCH) },
                                onShared = { go(SHARED) },
                                onAddPeople = { go(ADD_PEOPLE) },
                                onForward = { go(FORWARD + it.joinToString(",")) },
                                onGone = ::back,
                            )
                            top == SEARCH -> SearchChatPage(tether, client, conversation, ::overBack) { openChat(conversation, it) }
                            top == SHARED -> SharedPage(
                                client, conversation, ::overBack,
                                onShow = { openChat(conversation, it) },
                                onForward = { go(FORWARD + it.joinToString(",")) },
                            )
                            top == ADD_PEOPLE -> AddPeoplePage(tether, client, conversation, ::overBack)
                            else -> ForwardPage(tether, client, conversation, top.removePrefix(FORWARD).split(','), ::overBack)
                        }
                    }
                }
            }
        }
    }
    if (wide) {
        Row(Modifier.fillMaxSize()) {
            Box(Modifier.width(340.dp).fillMaxHeight()) { list() }
            VerticalDivider()
            Box(Modifier.weight(1f).fillMaxHeight()) { content() }
        }
    } else {
        content()
    }
}

/** Behind white text: a call that's going on. */
internal val CallGreen = Color(0xFF1E7B4A)

private const val CHAT = "chat:"
private const val NEW_CHAT = "new chat"
private const val NEW_GROUP = "new group"
private const val ACCOUNT = "account"
private const val LINK = "link"
private const val NOTIFICATIONS = "notifications"
private const val BLOCKED = "blocked"
private const val SHARE = "share"
private const val DETAILS = "details"
private const val SEARCH = "search"
private const val SHARED = "shared"
private const val ADD_PEOPLE = "add people"
private const val FORWARD = "forward:"

/** A page, and how many are under it. */
private data class Place(val page: String?, val depth: Int)

/**
 * The page on top (null: none over the list). One comes in from the side and
 * goes back there; swiping back from the edge of the screen shows what's
 * underneath on the way.
 */
@Composable
private fun Pages(pages: List<String>, onBack: () -> Unit, content: @Composable (String?) -> Unit) {
    val top = Place(pages.lastOrNull(), pages.size)
    val moving = remember { SeekableTransitionState(top) }
    val transition = rememberTransition(moving, "pages")
    var swiped by remember { mutableFloatStateOf(0f) }
    var swiping by remember { mutableStateOf(false) }
    PredictiveBackHandler(pages.isNotEmpty()) { events ->
        swiped = 0f
        try {
            events.collect {
                swiping = true
                swiped = it.progress
            }
            onBack()
        } finally {
            swiping = false
        }
    }
    if (swiping) {
        val under = Place(pages.dropLast(1).lastOrNull(), pages.size - 1)
        LaunchedEffect(swiped) { moving.seekTo(swiped, under) }
    } else {
        LaunchedEffect(top) {
            if (moving.currentState != top) {
                moving.animateTo(top)
            } else {
                // Let go again: back to where it was.
                animate(moving.fraction, 0f, animationSpec = tween(180)) { at, _ ->
                    this@LaunchedEffect.launch { if (at > 0f) moving.seekTo(at) else moving.snapTo(top) }
                }
            }
        }
    }
    transition.AnimatedContent(
        transitionSpec = {
            val way = if (targetState.depth < initialState.depth) -1 else 1
            (fadeIn(tween(180)) + slideInHorizontally(tween(220)) { way * it / 8 }) togetherWith
                (fadeOut(tween(120)) + slideOutHorizontally(tween(220)) { -way * it / 8 })
        },
    ) { content(it.page) }
}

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

@Composable
private fun Message(title: String, detail: String) {
    Column(
        Modifier.fillMaxSize().safeDrawingPadding().padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
        Text(detail, Modifier.padding(top = 12.dp), textAlign = TextAlign.Center)
    }
}

/** In place of the chats, which whoever has this phone now shouldn't get to read. */
@Composable
private fun SignedOut(tether: Tether, username: String) {
    val scope = rememberCoroutineScope()
    var erasing by remember { mutableStateOf(false) }
    Column(
        Modifier.fillMaxSize().safeDrawingPadding().verticalScroll(rememberScrollState()).padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(Icons.AutoMirrored.Outlined.Logout, null, Modifier.size(56.dp), tint = MaterialTheme.colorScheme.primary)
        Text(
            "Signed Out",
            Modifier.padding(top = 16.dp).semantics { heading() },
            style = MaterialTheme.typography.headlineMedium,
            textAlign = TextAlign.Center,
        )
        Text(
            "This phone isn't part of $username's account any more: it was removed on another device, or the account was " +
                "restored somewhere else or deleted. Messages and calls don't come in here.",
            Modifier.padding(top = 12.dp, bottom = 32.dp).widthIn(max = 420.dp),
            textAlign = TextAlign.Center,
        )
        Button({ erasing = true }, Modifier.widthIn(max = 420.dp).fillMaxWidth()) { Text("Erase and Start Over") }
    }
    if (erasing) {
        Ask("Erase Tether on this phone?", "Erase", true, { erasing = false }, { scope.launch { tether.erase() } }, danger = true) {
            Text("The chats on it are erased. Any on your other devices stay there.")
        }
    }
}

private enum class Step { Welcome, SignUp, Link, Restore }

@Composable
private fun Onboarding(tether: Tether) {
    var step by rememberSaveable { mutableStateOf(Step.Welcome) }
    if (step != Step.Welcome) BackHandler { step = Step.Welcome }
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
        // In the middle, and scrolling where a small screen or the keyboard leaves too little room.
        Column(
            Modifier.align(Alignment.Center).widthIn(max = 468.dp).verticalScroll(rememberScrollState()).padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            if (step == Step.Welcome) {
                Box(
                    Modifier.padding(bottom = 16.dp).size(88.dp).clip(RoundedCornerShape(24.dp)).background(Color(0xFF2B4C7E)),
                    contentAlignment = Alignment.Center,
                ) { Image(painterResource(R.drawable.ic_launcher_foreground), null, Modifier.requiredSize(132.dp)) }
                Text("Tether", style = MaterialTheme.typography.displaySmall)
                Text(
                    "Messages and calls only the people in them can read.",
                    Modifier.padding(top = 8.dp, bottom = 32.dp),
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.bodyLarge,
                )
            } else {
                Text(
                    when (step) {
                        Step.SignUp -> "Create an Account"
                        Step.Link -> "Link This Phone"
                        else -> "Restore Your Account"
                    },
                    Modifier.padding(bottom = 16.dp).semantics { heading() },
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.headlineMedium,
                )
            }
            when (step) {
                Step.Welcome -> {
                    Button({ step = Step.SignUp }, Modifier.fillMaxWidth()) { Text("Create an Account") }
                    OutlinedButton({ step = Step.Link }, Modifier.fillMaxWidth().padding(top = 8.dp)) {
                        Text("I Already Have One")
                    }
                    TextButton({ step = Step.Restore }, Modifier.padding(top = 8.dp)) {
                        Text("Restore with Recovery Key")
                    }
                }
                Step.SignUp -> SignUp(tether)
                Step.Link -> Link(tether)
                Step.Restore -> Restore(tether)
            }
        }
        if (step != Step.Welcome) {
            IconButton({ step = Step.Welcome }, Modifier.align(Alignment.TopStart).padding(4.dp)) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back")
            }
        }
    }
}

@Composable
private fun SignUp(tether: Tether) {
    val scope = rememberCoroutineScope()
    var username by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val ready = searchedUsername(username) == username
    // Ready to type.
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    val submit = {
        if (!busy && ready) {
            busy = true
            error = null
            scope.launch {
                try {
                    tether.signUp(username)
                } catch (failure: Exception) {
                    error = failure.message
                    busy = false
                }
            }
        }
    }
    OutlinedTextField(
        value = username,
        onValueChange = { username = it.lowercase().filter { char -> !char.isWhitespace() }.take(32); error = null },
        label = { Text("Username") },
        // What it may be, plainer once it's something else.
        supportingText = { Text(error ?: "People find you by it. $USERNAMES") },
        isError = error != null || (!ready && username.length >= 3),
        singleLine = true,
        enabled = !busy,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go),
        keyboardActions = KeyboardActions(onGo = { submit() }),
        modifier = Modifier.fillMaxWidth().focusRequester(focus),
    )
    Text(
        "By creating an account, you agree to the Terms of Use. There's no tolerance for abuse or " +
            "objectionable content, and you can block and report anyone.",
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.padding(top = 8.dp),
    )
    val links = LocalUriHandler.current
    TextButton({ links.openUri(TERMS) }) { Text("Read the Terms of Use") }
    Button({ submit() }, Modifier.fillMaxWidth(), enabled = !busy && ready) {
        Text(if (busy) "Creating…" else "Agree and Create Account")
    }
}

/** What a username may be. */
const val USERNAMES = "3 to 32 letters, numbers, dots or underscores, starting with a letter."

const val TERMS = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md"

@Composable
private fun Restore(tether: Tether) {
    val scope = rememberCoroutineScope()
    var username by rememberSaveable { mutableStateOf("") }
    var key by remember { mutableStateOf("") }
    var shown by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val ready = !busy && username.isNotBlank() && key.isNotBlank()
    val submit = {
        if (ready) {
            busy = true
            error = null
            scope.launch {
                try {
                    tether.restore(username, key)
                } catch (failure: Exception) {
                    error = failure.message
                    busy = false
                }
            }
        }
    }
    Text(
        "For when you've lost every device with Tether on it. Your chats come back, and the people in them add this phone " +
            "as they come online. Any other device of yours is signed out.",
        textAlign = TextAlign.Center,
        style = MaterialTheme.typography.bodyMedium,
    )
    OutlinedTextField(
        value = username,
        onValueChange = { username = it.lowercase().filter { char -> !char.isWhitespace() } },
        label = { Text("Username") },
        singleLine = true,
        enabled = !busy,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next),
        modifier = Modifier.fillMaxWidth().padding(top = 16.dp),
    )
    OutlinedTextField(
        value = key,
        onValueChange = { key = it.uppercase() },
        label = { Text("Recovery key") },
        supportingText = error?.let { { Text(it) } },
        isError = error != null,
        singleLine = true,
        enabled = !busy,
        // Long, and typed off paper: you can look at what you have so far.
        visualTransformation = if (shown) VisualTransformation.None else PasswordVisualTransformation(),
        trailingIcon = {
            IconButton({ shown = !shown }) {
                if (shown) Icon(Icons.Outlined.VisibilityOff, "Hide Key") else Icon(Icons.Outlined.Visibility, "Show Key")
            }
        },
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.Characters,
            autoCorrectEnabled = false,
            keyboardType = KeyboardType.Password,
            imeAction = ImeAction.Go,
        ),
        keyboardActions = KeyboardActions(onGo = { submit() }),
        modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
    )
    Button({ submit() }, Modifier.fillMaxWidth().padding(top = 8.dp), enabled = ready) {
        Text(if (busy) "Restoring…" else "Restore Account")
    }
}

@Composable
private fun Link(tether: Tether) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    var pending by remember { mutableStateOf<PendingLink?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    /** How many codes were asked for: one that ran out makes way for the next. */
    var tries by remember { mutableIntStateOf(0) }
    LaunchedEffect(tries) {
        pending = null
        error = null
        try {
            val link = tether.startLinking()
            pending = link
            tether.finishLinking(link)
        } catch (failure: CancellationException) {
            throw failure
        } catch (failure: Exception) {
            error = failure.message ?: "That didn't work."
        }
    }
    val code = pending?.code()
    Text(
        "On a device that's already signed in, choose Link a Device in Tether's settings and enter this code.",
        textAlign = TextAlign.Center,
    )
    when {
        error != null -> {
            Text(error!!, Modifier.padding(vertical = 16.dp), color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center)
            Button({ tries += 1 }, Modifier.fillMaxWidth()) { Text("Get a New Code") }
        }
        code == null -> CircularProgressIndicator(Modifier.padding(top = 24.dp))
        else -> {
            Surface(
                Modifier.fillMaxWidth().padding(top = 16.dp).semantics { contentDescription = "Link code" },
                color = MaterialTheme.colorScheme.surfaceVariant,
                shape = MaterialTheme.shapes.medium,
            ) {
                SelectionContainer {
                    Text(
                        code,
                        Modifier.fillMaxWidth().padding(16.dp),
                        fontFamily = FontFamily.Monospace,
                        style = MaterialTheme.typography.headlineMedium,
                        textAlign = TextAlign.Center,
                    )
                }
            }
            TextButton({ scope.launch { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Tether link code", code))) } }) {
                Text("Copy")
            }
            TextButton({
                val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, code)
                context.startActivity(Intent.createChooser(send, "Send the link code"))
            }) { Text("Send to My Computer") }
            Text("Waiting for the other device…", Modifier.padding(top = 8.dp), style = MaterialTheme.typography.bodySmall)
        }
    }
}
