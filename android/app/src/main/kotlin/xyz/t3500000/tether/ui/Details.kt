package xyz.t3500000.tether.ui

import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.outlined.Block
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.NotificationsOff
import androidx.compose.material.icons.outlined.PersonAdd
import androidx.compose.material.icons.outlined.Report
import androidx.compose.material.icons.outlined.VerifiedUser
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.TetherClient

private enum class Asking { AddPeople, Rename, Safety, Leave, Block, Report }

/** Who's in a conversation, and everything to do with it that isn't a message. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Details(
    tether: Tether,
    client: TetherClient,
    conversation: Conversation,
    onOpen: (String) -> Unit,
    /** Something here changed it. */
    onChanged: () -> Unit,
    /** You left it, or blocked them. */
    onGone: () -> Unit,
    onDone: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val group = conversation.kind == ConversationKind.GROUP
    val active = conversation.state == ConversationState.ACTIVE
    val person = conversation.members.firstOrNull().takeIf { !group }
    var asking by remember { mutableStateOf<Asking?>(null) }
    var muting by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val picture = rememberPicture(tether, pictureId(conversation))

    fun act(then: () -> Unit = onChanged, what: suspend () -> Unit) {
        busy = true
        error = null
        scope.launch {
            runCatching { what() }.onSuccess { asking = null; then() }.onFailure { error = it.message ?: "That didn't work." }
            busy = false
        }
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        act {
            val (bytes, mime) = withContext(Dispatchers.Default) { runCatching { squarePicture(context, uri) }.getOrNull() }
                ?: error("Couldn't read that picture.")
            client.setGroupPicture(conversation.id, bytes, mime)
        }
    }

    ModalBottomSheet(onDone, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Avatar(conversation.title, 96.dp, picture)
            Text(
                conversation.title,
                Modifier.padding(horizontal = 24.dp, vertical = 12.dp),
                style = MaterialTheme.typography.headlineSmall,
                textAlign = TextAlign.Center,
            )
            if (asking == null) error?.let {
                Text(it, Modifier.padding(horizontal = 24.dp), color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center)
            }
            if (group) {
                SheetHeading("People")
                val me = remember(client) { client.account() }
                PersonRow("You", rememberPicture(tether, me.userId), avatarName = me.username)
                conversation.members.forEach { member ->
                    PersonRow(
                        member.username,
                        rememberPicture(tether, member.userId),
                        detail = if (member.verified) "Safety number verified" else null,
                        onClick = if (busy) null else ({ scope.launch {
                            runCatching { client.startDm(member.username) }.onSuccess { onDone(); onOpen(it) }.onFailure { error = it.message }
                        } }),
                    )
                }
                SheetHeading("Group")
            }
            if (group && active) {
                SheetRow("Add People", Icons.Outlined.PersonAdd) { asking = Asking.AddPeople }
                SheetRow("Rename", Icons.Outlined.Edit) { asking = Asking.Rename }
                SheetRow("Change Picture", Icons.Outlined.Image) {
                    pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                }
                if (picture != null) {
                    SheetRow("Remove Picture", Icons.Outlined.DeleteOutline) { act { client.setGroupPicture(conversation.id, null, "") } }
                }
            }
            if (active) {
                SheetRow(
                    if (conversation.muted) "Unmute" else "Mute…",
                    if (conversation.muted) Icons.Outlined.Notifications else Icons.Outlined.NotificationsOff,
                    detail = if (conversation.muted) mutedNote(context, conversation) else null,
                ) { if (conversation.muted) act { client.setMuted(conversation.id, false, null) } else muting = true }
                if (Build.VERSION.SDK_INT >= 30 && !conversation.muted) {
                    SheetRow("Sound and Priority", Icons.Outlined.MusicNote) { openChatSettings(context, conversation.id) }
                }
            }
            SheetRow(if (group) "Safety Numbers" else "Safety Number", Icons.Outlined.VerifiedUser) { asking = Asking.Safety }
            if (group && active) {
                SheetRow("Leave Group", Icons.AutoMirrored.Outlined.Logout, MaterialTheme.colorScheme.error) { asking = Asking.Leave }
            }
            if (person != null) {
                SheetRow(if (person.blocked) "Unblock" else "Block", Icons.Outlined.Block, MaterialTheme.colorScheme.error) {
                    if (person.blocked) act { client.unblock(person.userId) } else asking = Asking.Block
                }
                SheetRow("Report", Icons.Outlined.Report, MaterialTheme.colorScheme.error) { asking = Asking.Report }
            }
        }
    }

    if (muting) MuteFor({ muting = false }) { until -> act { client.setMuted(conversation.id, true, until) } }

    val cancel = { if (!busy) { asking = null; error = null } }
    when (asking) {
        null -> Unit
        Asking.AddPeople -> {
            val inIt = conversation.members.map { it.userId }.toSet()
            val known = remember { knownPeople(client).filter { it.userId !in inIt } }
            var chosen by remember { mutableStateOf<List<String>>(emptyList()) }
            Ask("Add People", "Add", chosen.isNotEmpty() && !busy, cancel, { act { client.addMembers(conversation.id, chosen) } }) {
                PeoplePicker(tether, known) { chosen = it }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        }
        Asking.Rename -> {
            var name by remember { mutableStateOf(conversation.title) }
            val ready = !busy && name.isNotBlank() && name.trim() != conversation.title
            Ask("Rename Group", "Rename", ready, cancel, { act { client.renameGroup(conversation.id, name.trim()) } }) {
                OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true, enabled = !busy)
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        }
        Asking.Safety -> SafetyNumbers(client, conversation.members, onChanged) { asking = null }
        Asking.Leave -> Ask("Leave ${conversation.title}?", "Leave", !busy, cancel, { act(onGone) { client.leave(conversation.id) } }, danger = true) {
            Text("You won't get its messages any more. Someone in it can add you back.")
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
        Asking.Block -> person?.let {
            Ask("Block ${person.username}?", "Block", !busy, cancel, { act(onGone) { client.block(person.userId) } }, danger = true) {
                Text("They can't message or call you, and they aren't told.")
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        }
        Asking.Report -> person?.let {
            var reason by remember { mutableStateOf(REASONS.first()) }
            var note by remember { mutableStateOf("") }
            var block by remember { mutableStateOf(true) }
            val send = {
                act(if (block) onGone else onDone) {
                    // Blocked first: that can be repeated, and a report shouldn't be sent twice.
                    if (block) client.block(person.userId)
                    client.report(person.userId, if (note.isBlank()) reason else "$reason: ${note.trim()}", emptyList())
                }
            }
            Ask("Report ${person.username}", "Send", !busy, cancel, send) {
                REASONS.forEach { choice ->
                    Row(
                        Modifier.fillMaxWidth().clickable(role = Role.RadioButton) { reason = choice },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(reason == choice, null, Modifier.padding(8.dp))
                        Text(choice)
                    }
                }
                OutlinedTextField(note, { note = it }, label = { Text("Details (optional)") }, maxLines = 4, enabled = !busy)
                Row(Modifier.fillMaxWidth().clickable(role = Role.Checkbox) { block = !block }, verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(block, null, Modifier.padding(8.dp))
                    Text("Block ${person.username}")
                }
                Text(
                    "Goes to the people who run this Tether server, with your username. They can't read your conversations, only " +
                        "what you send here. ${person.username} isn't told.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        }
    }
}

private val REASONS = listOf(
    "Spam or a scam", "Harassment or threats", "Sexual content I didn't want", "Harming a child", "Something else illegal", "Other",
)

/** The numbers to compare with someone, to be sure it's them. */
@Composable
private fun SafetyNumbers(client: TetherClient, people: List<Person>, onChanged: () -> Unit, onDone: () -> Unit) {
    var verified by remember { mutableStateOf(people.filter { it.verified }.map { it.userId }.toSet()) }
    AlertDialog(
        onDismissRequest = onDone,
        title = { Text(if (people.size == 1) "Safety Number" else "Safety Numbers") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text("Compare these in person or on a call. If they're the same on both sides, nobody is in between.")
                people.forEach { person ->
                    val number = remember(person.userId) { runCatching { client.safetyNumber(person.userId) }.getOrDefault("Unknown") }
                    if (people.size > 1) Text(person.username, style = MaterialTheme.typography.titleSmall)
                    SelectionContainer { Text(number, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodyLarge) }
                    val on = person.userId in verified
                    Row(
                        Modifier.fillMaxWidth().clickable(role = Role.Checkbox) {
                            if (runCatching { client.setVerified(person.userId, !on) }.isSuccess) {
                                verified = if (on) verified - person.userId else verified + person.userId
                                onChanged()
                            }
                        },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(on, null, Modifier.padding(8.dp))
                        Text("They're the same")
                    }
                }
            }
        },
        confirmButton = { TextButton(onDone) { Text("Done") } },
    )
}

/** Everyone you share a chat with, by name. */
fun knownPeople(client: TetherClient): List<Person> = runCatching { client.conversations() }.getOrDefault(emptyList())
    .filter { it.state == ConversationState.ACTIVE }
    .flatMap { it.members }
    .filter { !it.blocked }
    .distinctBy { it.userId }
    .sortedBy { it.username }

/** People to tick, and a box for usernames that aren't among them. */
@Composable
fun PeoplePicker(tether: Tether, known: List<Person>, scrolls: Boolean = true, onChange: (List<String>) -> Unit) {
    var ticked by remember { mutableStateOf<Set<String>>(emptySet()) }
    var others by remember { mutableStateOf("") }
    fun tell() {
        val typed = others.lowercase().split(' ', ',', '\n').map { it.trim().removePrefix("@") }.filter { it.isNotEmpty() }
        onChange((ticked + typed).toList())
    }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (known.isNotEmpty()) {
            // Its own scrolling in a dialog; a page scrolls as a whole.
            Column(if (scrolls) Modifier.heightIn(max = 260.dp).verticalScroll(rememberScrollState()) else Modifier) {
                known.forEach { person ->
                    val on = person.username in ticked
                    Row(
                        Modifier.fillMaxWidth().clickable(role = Role.Checkbox) {
                            ticked = if (on) ticked - person.username else ticked + person.username
                            tell()
                        }.padding(vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Avatar(person.username, 36.dp, rememberPicture(tether, person.userId))
                        Text(person.username, Modifier.weight(1f).padding(start = 12.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Checkbox(on, null)
                    }
                }
            }
        }
        OutlinedTextField(
            value = others,
            onValueChange = { others = it; tell() },
            label = { Text(if (known.isEmpty()) "Usernames" else "Other usernames") },
            supportingText = { Text("Separated by spaces") },
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

/**
 * A sheet from the bottom, in reach of a thumb. What's chosen on it happens
 * once it has slid away: `close(then)`.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BottomSheet(onDone: () -> Unit, content: @Composable ColumnScope.(close: (then: () -> Unit) -> Unit) -> Unit) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    ModalBottomSheet(onDone, sheetState = state) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 16.dp)) {
            content { then ->
                scope.launch { state.hide() }.invokeOnCompletion {
                    onDone()
                    then()
                }
            }
        }
    }
}

@Composable
internal fun Ask(
    title: String,
    action: String,
    ready: Boolean,
    onCancel: () -> Unit,
    onAction: () -> Unit,
    danger: Boolean = false,
    content: @Composable () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(title) },
        text = { Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) { content() } },
        confirmButton = {
            TextButton(onAction, enabled = ready) {
                Text(action, color = if (danger && ready) MaterialTheme.colorScheme.error else Color.Unspecified)
            }
        },
        dismissButton = { TextButton(onCancel) { Text("Cancel") } },
    )
}

@Composable
internal fun SheetHeading(text: String) {
    Text(
        text,
        Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, top = 16.dp, bottom = 4.dp),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.primary,
    )
}

@Composable
internal fun SheetRow(
    text: String,
    icon: ImageVector,
    color: Color = MaterialTheme.colorScheme.onSurface,
    detail: String? = null,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).padding(horizontal = 24.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        Icon(icon, null, tint = if (color == MaterialTheme.colorScheme.onSurface) MaterialTheme.colorScheme.onSurfaceVariant else color)
        Column {
            Text(text, style = MaterialTheme.typography.bodyLarge, color = color)
            detail?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
}

@Composable
internal fun PersonRow(
    name: String,
    picture: androidx.compose.ui.graphics.ImageBitmap?,
    avatarName: String = name,
    detail: String? = null,
    onClick: (() -> Unit)? = null,
) {
    Row(
        Modifier.fillMaxWidth()
            .then(if (onClick != null) Modifier.clickable(onClickLabel = "Message $name", onClick = onClick) else Modifier)
            .padding(horizontal = 24.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Avatar(avatarName, 40.dp, picture)
        Column {
            Text(name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            detail?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
}
