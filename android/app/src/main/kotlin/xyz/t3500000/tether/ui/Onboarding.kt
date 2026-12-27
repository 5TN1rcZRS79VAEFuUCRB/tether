package xyz.t3500000.tether.ui

import android.content.ClipData
import android.content.Intent
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.TextAutoSize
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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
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
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import xyz.t3500000.tether.R
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.PendingLink
import xyz.t3500000.tether.look.Field
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.Page
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Rows
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.focusedAtOnce
import xyz.t3500000.tether.look.look

/** What a username may be. */
const val USERNAMES = "3 to 32 letters, numbers, dots or underscores, starting with a letter."

const val TERMS = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md"

private const val SIGN_UP = "sign up"
private const val LINK = "link"
private const val RESTORE = "restore"

/** The first start: an account to make, to join with this phone, or to bring back. */
@Composable
internal fun Onboarding(tether: Tether) {
    var pages by rememberSaveable { mutableStateOf(emptyList<String>()) }
    val back = { pages = emptyList() }
    Pages(pages, back) { page ->
        when (page) {
            null -> Welcome { pages = listOf(it) }
            SIGN_UP -> SignUp(tether, back)
            LINK -> LinkThisPhone(tether, back)
            else -> Restore(tether, back)
        }
    }
}

@Composable
private fun Welcome(onPage: (String) -> Unit) = BoxWithConstraints(Modifier.fillMaxSize().background(Shade.side).safeDrawingPadding(), Alignment.TopCenter) {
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
            Box(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(role = Role.Button) { onPage(RESTORE) }.heightIn(min = 46.dp),
                Alignment.Center,
            ) { Text("Restore with Recovery Key", color = Shade.dim, textAlign = TextAlign.Center, style = look(15.0, FontWeight.Medium)) }
        }
    }
}

/** As usernames are written, whatever is typed. */
private fun username(typed: String) = typed.lowercase().filterNot { it.isWhitespace() }.take(32)

@Composable
private fun SignUp(tether: Tether, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var username by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val may = searchedUsername(username) == username
    fun submit() {
        if (busy || !may) return
        busy = true
        error = null
        scope.launch {
            // Once that's done, the chats are here instead of this.
            runCatching { tether.signUp(username) }.onFailure {
                error = it.message ?: "That didn't work."
                busy = false
            }
        }
    }
    Page(
        "Create an Account",
        onBack,
        foot = {
            val link = LocalMine.current.line
            Text(
                buildAnnotatedString {
                    append("By creating an account, you agree to the ")
                    withLink(LinkAnnotation.Url(TERMS, TextLinkStyles(SpanStyle(link)))) { append("Terms of Use") }
                    append(". There's no tolerance for abuse or objectionable content, and you can block and report anyone.")
                },
                Modifier.padding(horizontal = 2.dp), Shade.dim, style = look(13.0),
            )
            MainButton("Agree and Create Account", Modifier.padding(top = 6.dp).fillMaxWidth(), enabled = may, busy = busy, onClick = ::submit)
        },
    ) { padding ->
        Rows(padding) {
            Column {
                Field(
                    username, { username = username(it); error = null }, "Username", Modifier.focusedAtOnce(), !busy, problem = error,
                    options = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Go),
                    actions = KeyboardActions(onGo = { submit() }),
                )
                // Plainer once it's something else.
                Note(
                    "People find you by it. $USERNAMES", Modifier.padding(top = 9.dp),
                    if (username.length >= 3 && !may) Shade.warned else Shade.dim,
                )
            }
        }
    }
}

@Composable
private fun Restore(tether: Tether, onBack: () -> Unit) {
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
            runCatching { tether.restore(username, key) }.onFailure {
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
                Field(
                    username, { username = username(it); error = null }, "Username", enabled = !busy,
                    options = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Next),
                )
                Field(
                    key, { key = it.uppercase(); error = null }, "Recovery key", enabled = !busy, problem = error,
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
private fun LinkThisPhone(tether: Tether, onBack: () -> Unit) {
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
    Page("Link This Phone", onBack) { padding ->
        Rows(padding) {
            Text("On a device that's already signed in, choose Link a Device in Tether's settings and enter this code.", style = look(15.5))
            val code = pending?.code().takeIf { error == null }
            Column(
                Modifier.fillMaxWidth().background(Shade.up, RoundedCornerShape(14.dp)).heightIn(min = 130.dp).padding(20.dp),
                Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                if (code != null) {
                    SelectionContainer {
                        Text(
                            code, style = look(28.0).copy(fontFamily = FontFamily.Monospace), maxLines = 1, softWrap = false,
                            autoSize = TextAutoSize.StepBased(14.sp, 28.sp, 0.5.sp),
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
