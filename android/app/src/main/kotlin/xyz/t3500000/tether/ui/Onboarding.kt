package xyz.t3500000.tether.ui

import android.content.ClipData
import android.content.Intent
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import xyz.t3500000.tether.R
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.FoundServer
import xyz.t3500000.tether.core.PendingLink
import xyz.t3500000.tether.core.TetherException
import xyz.t3500000.tether.core.findServer
import xyz.t3500000.tether.core.isServerAddress
import xyz.t3500000.tether.core.serverName
import xyz.t3500000.tether.look.Field
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.OutFromBehind
import xyz.t3500000.tether.look.Page
import xyz.t3500000.tether.look.Pages
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Rows
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.eased
import xyz.t3500000.tether.look.fits
import xyz.t3500000.tether.look.focusedAtOnce
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts

/** What a username may be. */
const val USERNAMES = "3 to 32 letters, numbers, dots or underscores, starting with a letter."

const val TERMS = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md"

private const val SIGN_UP = "sign up"
private const val LINK = "link"
private const val RESTORE = "restore"
private const val SERVER = "server"

private val serverSaver = listSaver<FoundServer?, Any>(
    { server -> server?.let { listOf(it.url, it.name, it.inviteOnly) }.orEmpty() },
    { kept -> if (kept.isEmpty()) null else FoundServer(kept[0] as String, kept[1] as String, kept[2] as Boolean) },
)

/** The first start: an account to make, to join with this phone, or to bring back. */
@Composable
internal fun Onboarding(tether: Tether) {
    var pages by rememberSaveable { mutableStateOf(emptyList<String>()) }
    /** Another one than Tether's own. */
    var server by rememberSaveable(stateSaver = serverSaver) { mutableStateOf(null) }
    val back = { pages = emptyList() }
    val url = server?.url ?: tether.serverUrl
    Pages(pages, back) { page ->
        when (page) {
            null -> Welcome(server) { pages = listOf(it) }
            SIGN_UP -> SignUp(tether, url, server?.inviteOnly == true, back)
            LINK -> LinkThisPhone(tether, url, back)
            SERVER -> AnotherServer(server, back) { chosen ->
                server = chosen?.takeIf { it.url != tether.serverUrl }
                back()
            }
            else -> Restore(tether, url, back)
        }
    }
}

@Composable
private fun Welcome(
    server: FoundServer?, onPage: (String) -> Unit,
) = BoxWithConstraints(Modifier.fillMaxSize().background(Shade.side).windowInsetsPadding(edges()), Alignment.TopCenter) {
    Column(
        // It scrolls where a small screen leaves too little room.
        Modifier.verticalScroll(rememberScrollState()).heightIn(min = maxHeight).widthIn(max = 480.dp).fillMaxWidth()
            .padding(start = 24.dp, end = 24.dp, bottom = 12.dp),
        Arrangement.SpaceBetween,
        Alignment.CenterHorizontally,
    ) {
        Spacer(Modifier)
        Column(Modifier.padding(vertical = 32.dp), Arrangement.spacedBy(24.dp), Alignment.CenterHorizontally) {
            Image(
                painterResource(R.drawable.drawn_name), "Tether", Modifier.widthIn(max = 250.dp).fillMaxWidth().semantics { heading() },
                contentScale = ContentScale.FillWidth,
            )
            Text(
                "Messages and calls only the people in them can read.", color = Shade.dim, textAlign = TextAlign.Center, style = look(17.0),
            )
        }
        Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
            MainButton("Create an Account", Modifier.fillMaxWidth()) { onPage(SIGN_UP) }
            QuietButton("I Already Have One", Modifier.fillMaxWidth()) { onPage(LINK) }
            QuietLine({ onPage(RESTORE) }) { Text("Restore with Recovery Key", color = Shade.dim, textAlign = TextAlign.Center, style = quietWords) }
            QuietLine({ onPage(SERVER) }) {
                if (server == null) {
                    Text("Use Another Server", color = Shade.dim, textAlign = TextAlign.Center, style = quietWords)
                } else {
                    Text("Server: ", color = Shade.dim, style = quietWords)
                    Text(
                        server.name, Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.MiddleEllipsis,
                        style = look(15.0, FontWeight.SemiBold),
                    )
                    Icon(Sign.Pencil, "Change", Modifier.padding(start = 8.dp), Shade.dim, 15.dp)
                }
            }
        }
    }
}

private val quietWords = look(15.0, FontWeight.Medium)

/** Something to do that few people are here for. */
@Composable
private fun QuietLine(onClick: () -> Unit, words: @Composable RowScope.() -> Unit) = Row(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClick = onClick).heightIn(min = 46.dp).padding(horizontal = 8.dp),
    Arrangement.Center, Alignment.CenterVertically, words,
)

/** Not everybody is on Tether's own server: here they type the address of theirs. */
@Composable
private fun AnotherServer(chosen: FoundServer?, onBack: () -> Unit, onServer: (FoundServer?) -> Unit) {
    var address by rememberSaveable { mutableStateOf(chosen?.name.orEmpty()) }
    var found by remember { mutableStateOf<FoundServer?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    /** Whoever typed it is done, and waits. */
    var going by remember { mutableStateOf(false) }
    val complete = isServerAddress(address)
    LaunchedEffect(address) {
        found = null
        problem = null
        going = false
        if (!complete) return@LaunchedEffect
        // They may still be typing.
        delay(ASK_AFTER_MS)
        try {
            val server = findServer(address)
            found = server
            if (going) onServer(server)
        } catch (failure: CancellationException) {
            throw failure
        } catch (failure: Exception) {
            problem = failure.message ?: "That didn't work."
            going = false
        }
    }
    val looking = complete && found == null && problem == null
    Page(
        "Server",
        onBack,
        foot = {
            if (chosen != null) QuietButton("Use Tether's Own Server", Modifier.fillMaxWidth()) { onServer(null) }
            MainButton("Use This Server", Modifier.fillMaxWidth(), enabled = found != null || going, busy = going) { found?.let(onServer) }
        },
    ) { padding ->
        Rows(padding) {
            Column {
                Field(
                    address, { address = it }, "chat.example.org", Modifier.focusedAtOnce(), says = "The server's address", problem = problem,
                    options = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                    actions = KeyboardActions(onGo = { found?.let(onServer) ?: run { going = looking } }),
                    after = { if (looking) CircularProgressIndicator(Modifier.padding(end = 10.dp).size(18.dp), Shade.dim, strokeWidth = 2.dp) },
                )
                OutFromBehind(found) { KindOf(it) }
                OutFromBehind(Unit.takeIf { found == null }) {
                    Note(
                        "Most people are on Tether's own server. If you or somebody you know runs another one, type its address.",
                        Modifier.padding(top = 16.dp),
                    )
                }
                Note("You can only talk to people who are on the same server.", Modifier.padding(top = 10.dp))
            }
        }
    }
}

/** Who may sign up on a server. */
@Composable
private fun KindOf(server: FoundServer) = Column(
    Modifier.padding(bottom = 6.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
) {
    val colour = LocalMine.current.line
    Row(Modifier.padding(start = 2.dp, top = 11.dp, bottom = 7.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Icon(if (server.inviteOnly) Sign.LockKeyhole else Sign.Globe, null, tint = colour, across = 18.dp)
        Text("This is a ${if (server.inviteOnly) "private" else "public"} server", color = colour, style = look(15.0, FontWeight.Medium))
    }
    Note(
        if (server.inviteOnly) "To make an account there, you need an invite code from whoever runs it." else "Anyone can make an account there.",
    )
}

private const val ASK_AFTER_MS = 500L

/** As usernames are written, whatever is typed. */
private fun username(typed: String) = typed.lowercase().filterNot { it.isWhitespace() }.take(32)

@Composable
private fun SignUp(tether: Tether, server: String, inviteOnly: Boolean, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var username by rememberSaveable { mutableStateOf("") }
    /** Only for servers that want one. */
    var code by rememberSaveable { mutableStateOf("") }
    var asked by rememberSaveable { mutableStateOf(inviteOnly) }
    val typesCode = remember { FocusRequester() }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<Throwable?>(null) }
    val fits = searchedUsername(username) == username
    val may = fits && (!asked || code.isNotBlank())
    fun submit() {
        if (busy || !may) return
        busy = true
        error = null
        scope.launch {
            // Once that's done, the chats are here instead of this.
            runCatching { tether.signUp(server, username, code.takeIf { asked }) }.onFailure {
                error = it
                busy = false
                if (it is TetherException.InviteNeeded) asked = true
            }
        }
    }
    fun why(aboutCode: Boolean) = error?.takeIf { it is TetherException.InviteNeeded == aboutCode }?.let { it.message ?: "That didn't work." }
    LaunchedEffect(error) { if (error is TetherException.InviteNeeded) typesCode.requestFocus() }
    Page(
        "Create an Account",
        onBack,
        foot = {
            Text(
                buildAnnotatedString {
                    append("By creating an account, you agree to the ")
                    withLink(LinkAnnotation.Url(TERMS, TextLinkStyles(SpanStyle(Shade.link)))) { append("Terms of Use") }
                    append(". There's no tolerance for abuse or objectionable content, and you can block and report anyone.")
                },
                Modifier.padding(horizontal = 2.dp), Shade.dim, style = look(13.0),
            )
            MainButton("Agree and Create Account", Modifier.padding(top = 6.dp).fillMaxWidth(), enabled = may, busy = busy, onClick = ::submit)
        },
    ) { padding ->
        Rows(padding) {
            Column {
                // The keyboard stays meanwhile: there may be something to put right.
                Field(
                    username, { if (!busy) { username = username(it); error = null } }, "Username", Modifier.focusedAtOnce(), problem = why(false),
                    options = KeyboardOptions(autoCorrectEnabled = false, imeAction = if (asked) ImeAction.Next else ImeAction.Go),
                    actions = KeyboardActions(onGo = { submit() }, onNext = { typesCode.requestFocus() }),
                )
                // Plainer once it's something else.
                Note(
                    "People find you by it. $USERNAMES", Modifier.padding(top = 9.dp),
                    if (username.length >= 3 && !fits) Shade.warned else Shade.dim,
                )
                OutFromBehind(Unit.takeIf { asked }) {
                    Column(Modifier.padding(top = 18.dp)) {
                        Field(
                            code, { if (!busy) { code = it; error = null } }, "Invite code", Modifier.focusRequester(typesCode), problem = why(true),
                            // Keyboards have a row of digits for passwords, and don't make words of them.
                            options = KeyboardOptions(KeyboardCapitalization.None, false, KeyboardType.Password, ImeAction.Go),
                            actions = KeyboardActions(onGo = { submit() }),
                        )
                        Note("Your invite code for ${serverName(server)}. It works once.", Modifier.padding(top = 9.dp))
                    }
                }
            }
        }
    }
}

@Composable
private fun Restore(tether: Tether, server: String, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var username by rememberSaveable { mutableStateOf("") }
    var key by remember { mutableStateOf("") }
    // Long, and typed off paper: you can look at what you have so far.
    var shown by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    fun submit() {
        if (busy || username.isBlank() || key.isBlank()) return
        busy = true
        error = null
        scope.launch {
            runCatching { tether.restore(server, username, key) }.onFailure {
                error = it.message ?: "That didn't work."
                busy = false
            }
        }
    }
    Page(
        "Restore Account",
        onBack,
        foot = {
            MainButton(
                "Restore Account", Modifier.fillMaxWidth(), enabled = username.isNotBlank() && key.isNotBlank(), busy = busy, onClick = ::submit,
            )
        },
    ) { padding ->
        Rows(padding) {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                // The keyboard stays meanwhile, here too.
                Field(
                    username, { if (!busy) { username = username(it); error = null } }, "Username",
                    options = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Next),
                )
                Field(
                    key, { if (!busy) { key = it.uppercase(); error = null } }, "Recovery key", problem = error,
                    options = KeyboardOptions(KeyboardCapitalization.Characters, false, KeyboardType.Password, ImeAction.Go),
                    actions = KeyboardActions(onGo = { submit() }),
                    seen = if (shown) VisualTransformation.None else PasswordVisualTransformation(),
                    after = {
                        SignButton(if (shown) "Hide Key" else "Show Key", if (shown) Sign.EyeOff else Sign.Eye, across = 20.dp, tint = Shade.dim) {
                            shown = !shown
                        }
                    },
                )
                Note(
                    "For when you've lost every device with Tether on it. Your chats come back, and the people in them add this phone as they " +
                        "come online. Any other device of yours is signed out.",
                )
            }
        }
    }
}

/** This phone joins an account: it shows a code to type on a device that's in it. */
@Composable
private fun LinkThisPhone(tether: Tether, server: String, onBack: () -> Unit) {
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
            val link = tether.startLinking(server)
            pending = link
            tether.finishLinking(link)
        } catch (failure: CancellationException) {
            throw failure
        } catch (failure: Exception) {
            error = failure.message ?: "That didn't work."
        }
    }
    Page("Link This Phone", onBack) { padding ->
        Rows(padding) {
            Text("On a device that's already signed in, choose Link a Device in Tether's settings and enter this code.", style = look(15.5))
            val code = pending?.code().takeIf { error == null }
            Column(
                Modifier.fillMaxWidth().background(Shade.up, RoundedCornerShape(14.dp)).eased().melts(code ?: error).heightIn(min = 130.dp).padding(20.dp),
                Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                if (code != null) {
                    SelectionContainer {
                        Text(
                            code, style = look(28.0).copy(fontFamily = FontFamily.Monospace), maxLines = 1, softWrap = false,
                            autoSize = fits(14.0, 28.0),
                        )
                    }
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        QuietButton("Copy", sign = Sign.Copy, small = true) {
                            scope.launch { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Tether link code", code))) }
                        }
                        QuietButton("Send to My Computer", sign = Sign.Share2, small = true) {
                            val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, code)
                            context.startActivity(Intent.createChooser(send, "Send the link code"))
                        }
                    }
                } else if (error == null) {
                    CircularProgressIndicator(Modifier.size(28.dp), strokeWidth = 2.5.dp)
                } else {
                    Text(error!!, color = Shade.bad, textAlign = TextAlign.Center, style = look(15.0))
                    QuietButton("Get a New Code", sign = Sign.RotateCw) { tries += 1 }
                }
            }
            if (code != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(16.dp), Shade.dim, strokeWidth = 2.dp)
                    Text("Waiting for the other device…", color = Shade.dim, style = look(14.5))
                }
            }
        }
    }
}
