package xyz.t3500000.tether.ui

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardCapitalization
import kotlinx.coroutines.launch
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Choice
import xyz.t3500000.tether.look.Field
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.Page
import xyz.t3500000.tether.look.RowSwitch
import xyz.t3500000.tether.look.Rows
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.toast

private val REASONS = listOf(
    "Spam or a scam", "Harassment or threats", "Sexual content I didn't want", "Harming a child", "Something else illegal", "Other",
)

/** Tell whoever runs the server about somebody, and about a message of theirs if that's what it's about. */
@Composable
fun ReportPage(
    client: TetherClient,
    conversationId: String,
    userId: String,
    messageId: String?,
    onBack: () -> Unit,
    onSent: (blocked: Boolean) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val person = remember { runCatching { client.person(userId) }.getOrNull() }
    val message = remember { messageId?.let { runCatching { client.message(conversationId, it) }.getOrNull() } }
    /** What it says, as it's sent along. */
    val words = message?.let { (it.body as? MessageBody.Text)?.text ?: it.preview }
    var reason by rememberSaveable { mutableStateOf(REASONS.first()) }
    var details by rememberSaveable { mutableStateOf("") }
    var include by rememberSaveable { mutableStateOf(true) }
    var block by rememberSaveable { mutableStateOf(true) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    if (person == null) return LaunchedEffect(Unit) { onBack() }
    fun send() {
        busy = true
        error = null
        scope.launch {
            runCatching {
                // Blocked first: that can be repeated, and a report shouldn't be sent twice.
                if (block && !person.blocked) client.block(person.userId)
                client.report(
                    person.userId, if (details.isBlank()) reason else "$reason: ${details.trim()}", listOfNotNull(words.takeIf { include }),
                )
            }.onSuccess {
                toast(context, "Report sent.")
                onSent(block && !person.blocked)
            }.onFailure { error = it.message ?: "Couldn't send it." }
            busy = false
        }
    }
    Page(
        "Report ${person.username}",
        onBack,
        foot = {
            error?.let { Note(it, colour = Shade.bad) }
            MainButton("Send", Modifier.fillMaxWidth(), busy = busy, onClick = ::send)
        },
    ) { padding ->
        Rows(padding) {
            Bunch("What's Wrong") { REASONS.forEach { Choice(it, it == reason) { reason = it } } }
            Field(
                details, { details = it }, "Details (optional)", enabled = !busy, lines = 6,
                options = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            )
            Bunch(
                note = "Goes to the people who run this Tether server, with your username. They can't read your conversations, only what you " +
                    "send here. ${person.username} isn't told.",
            ) {
                if (words != null) RowSwitch("Include This Message", include, detail = words) { include = it }
                if (!person.blocked) RowSwitch("Block ${person.username}", block) { block = it }
            }
        }
    }
}
