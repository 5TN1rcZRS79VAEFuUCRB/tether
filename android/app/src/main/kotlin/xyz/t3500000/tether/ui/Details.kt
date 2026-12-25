package xyz.t3500000.tether.ui

import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.outlined.Chat
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.outlined.Block
import androidx.compose.material.icons.outlined.Call
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.NotificationsOff
import androidx.compose.material.icons.outlined.PersonAdd
import androidx.compose.material.icons.outlined.PersonRemove
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material.icons.outlined.Report
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.VerifiedUser
import androidx.compose.material.icons.outlined.Videocam
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.SharedKind
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.toast

private enum class Asking { Rename, Safety, Leave, Delete, Block, Report, Remove }

/** Who's in a conversation, and everything to do with it that isn't a message. */
@Composable
fun DetailsPage(
    tether: Tether,
    client: TetherClient,
    conversationId: String,
    onBack: () -> Unit,
    onOpen: (String) -> Unit,
    onCall: (Boolean) -> Unit,
    onSearch: () -> Unit,
    onShared: () -> Unit,
    onAddPeople: () -> Unit,
    onForward: (List<String>) -> Unit,
    /** You left it, or blocked them. */
    onGone: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var loaded by remember { mutableStateOf(runCatching { client.conversation(conversationId) }.getOrNull()) }
    /** The newest few photos and videos. */
    var photos by remember { mutableStateOf<List<Message>>(emptyList()) }
    suspend fun reload() {
        withContext(Dispatchers.IO) {
            runCatching { client.conversation(conversationId) to client.shared(conversationId, SharedKind.MEDIA, null, 12u) }
        }.onSuccess { (conversation, newest) -> loaded = conversation; photos = newest }
    }
    val onChanged: () -> Unit = { scope.launch { reload() } }
    LaunchedEffect(conversationId) {
        reload()
        tether.events.collect { if (it is Event.ConversationsChanged || it is Event.Message) reload() }
    }
    val conversation = loaded ?: return
    val group = conversation.kind == ConversationKind.GROUP
    val active = conversation.state == ConversationState.ACTIVE
    val person = conversation.members.firstOrNull().takeIf { !group }
    var asking by remember { mutableStateOf<Asking?>(null) }
    var muting by remember { mutableStateOf(false) }
    /** Someone in the group who was tapped. */
    var member by remember { mutableStateOf<Person?>(null) }
    var viewing by remember { mutableStateOf<Sight?>(null) }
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
    fun choosePicture() = pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))

    Page("Details", onBack) { padding ->
        LazyColumn(Modifier.fillMaxSize().padding(padding), contentPadding = PaddingValues(bottom = 24.dp)) {
            item(key = "who") {
                Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    val change = if (group && active) {
                        Modifier.clip(CircleShape).clickable(enabled = !busy, onClickLabel = "change your picture", role = Role.Button) { choosePicture() }
                    } else {
                        Modifier
                    }
                    Box(change, contentAlignment = Alignment.Center) {
                        Avatar(conversation.title, 112.dp, picture)
                        if (busy && asking == null) CircularProgressIndicator(Modifier.size(112.dp))
                    }
                    Text(
                        conversation.title,
                        Modifier.padding(top = 12.dp),
                        style = MaterialTheme.typography.headlineSmall,
                        textAlign = TextAlign.Center,
                    )
                    val under = when {
                        conversation.state == ConversationState.LEFT -> "You're no longer in it"
                        group -> "${conversation.members.size + 1} people"
                        person?.blocked == true -> "Blocked"
                        person?.verified == true -> "Safety number verified"
                        else -> null
                    }
                    under?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                    if (asking == null) error?.let {
                        Text(it, Modifier.padding(top = 8.dp), color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center)
                    }
                }
            }
            item(key = "actions") {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                ) {
                    if (active) {
                        QuickButton("Call", Icons.Outlined.Call) { onCall(false) }
                        QuickButton("Video", Icons.Outlined.Videocam) { onCall(true) }
                        QuickButton(
                            if (conversation.muted) "Unmute" else "Mute",
                            if (conversation.muted) Icons.Outlined.Notifications else Icons.Outlined.NotificationsOff,
                        ) { if (conversation.muted) act { client.setMuted(conversation.id, false, null) } else muting = true }
                    }
                    QuickButton("Search", Icons.Outlined.Search, onSearch)
                }
            }
            if (conversation.muted) item(key = "muted") {
                Text(
                    mutedNote(context, conversation),
                    Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 8.dp),
                    style = MaterialTheme.typography.bodySmall,
                    textAlign = TextAlign.Center,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            item(key = "shared") {
                SheetRow("Photos, Files and Links", Icons.Outlined.PhotoLibrary, more = true, onClick = onShared)
                if (photos.isNotEmpty()) {
                    LazyRow(
                        Modifier.padding(bottom = 8.dp),
                        contentPadding = PaddingValues(horizontal = 24.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        items(photos, key = { it.id }) { message ->
                            val attachment = (message.body as MessageBody.Attachment).attachment
                            Box(
                                Modifier.size(84.dp).clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surfaceVariant)
                                    .clickable { if (attachment.viewable) viewing = Sight(attachment, message) else onShared() },
                                contentAlignment = Alignment.Center,
                            ) { SmallPicture(client, attachment) }
                        }
                    }
                }
                if (active && Build.VERSION.SDK_INT >= 30 && !conversation.muted) {
                    SheetRow("Sound and Priority", Icons.Outlined.MusicNote, more = true) { openChatSettings(context, conversation.id) }
                }
                SheetRow(if (group) "Safety Numbers" else "Safety Number", Icons.Outlined.VerifiedUser) { asking = Asking.Safety }
            }
            if (group) {
                item(key = "people") {
                    SheetHeading("People")
                    if (active) IconRow("Add People", Icons.Outlined.PersonAdd, onAddPeople)
                    val me = remember(client) { client.account() }
                    PersonRow("You", rememberPicture(tether, me.userId), avatarName = me.username)
                }
                items(conversation.members, key = { it.userId }) { one ->
                    PersonRow(
                        one.username,
                        rememberPicture(tether, one.userId),
                        detail = when {
                            one.blocked -> "Blocked"
                            one.verified -> "Safety number verified"
                            else -> null
                        },
                        onClick = if (busy) null else ({ member = one }),
                    )
                }
            }
            if (group && active) item(key = "group") {
                SheetHeading("Group")
                SheetRow("Rename", Icons.Outlined.Edit) { asking = Asking.Rename }
                SheetRow(if (picture == null) "Choose Picture" else "Change Picture", Icons.Outlined.Image, onClick = ::choosePicture)
                if (picture != null) {
                    SheetRow("Remove Picture", Icons.Outlined.DeleteOutline) { act { client.setGroupPicture(conversation.id, null, "") } }
                }
                SheetRow("Leave Group", Icons.AutoMirrored.Outlined.Logout, MaterialTheme.colorScheme.error) { asking = Asking.Leave }
            }
            if (conversation.state == ConversationState.LEFT) item(key = "left") {
                HorizontalDivider(Modifier.padding(vertical = 8.dp))
                SheetRow("Delete Chat", Icons.Outlined.DeleteOutline, MaterialTheme.colorScheme.error) { asking = Asking.Delete }
            }
            if (person != null) item(key = "person") {
                HorizontalDivider(Modifier.padding(vertical = 8.dp))
                SheetRow(
                    if (person.blocked) "Unblock ${person.username}" else "Block ${person.username}",
                    Icons.Outlined.Block,
                    MaterialTheme.colorScheme.error,
                ) { if (person.blocked) act { client.unblock(person.userId) } else asking = Asking.Block }
                SheetRow("Report ${person.username}", Icons.Outlined.Report, MaterialTheme.colorScheme.error) { asking = Asking.Report }
            }
        }
    }

    viewing?.let { one ->
        Viewer(client, sightsIn(photos), one, rememberSaver(client), onForward = { viewing = null; onForward(listOf(it.id)) }) { viewing = null }
    }
    member?.let { one ->
        if (asking == null) BottomSheet({ if (asking == null) member = null }) { close ->
            PersonRow(one.username, rememberPicture(tether, one.userId))
            if (one.blocked) SheetRow("Unblock", Icons.Outlined.Block) {
                close { act { client.unblock(one.userId) } }
            } else SheetRow("Message", Icons.AutoMirrored.Outlined.Chat) {
                close { scope.launch { runCatching { client.startDm(one.username) }.onSuccess(onOpen).onFailure { error = it.message } } }
            }
            if (active) SheetRow("Remove from Group", Icons.Outlined.PersonRemove, MaterialTheme.colorScheme.error) {
                close { member = one; asking = Asking.Remove }
            }
            if (!one.blocked) SheetRow("Block", Icons.Outlined.Block, MaterialTheme.colorScheme.error) {
                close { member = one; asking = Asking.Block }
            }
            SheetRow("Report", Icons.Outlined.Report, MaterialTheme.colorScheme.error) {
                close { member = one; asking = Asking.Report }
            }
        }
    }
    if (muting) MuteFor({ muting = false }) { until -> act { client.setMuted(conversation.id, true, until) } }

    val cancel = { if (!busy) { asking = null; member = null; error = null } }
    // Who to block or report: whoever was tapped, in a group.
    val whom = person ?: member
    when (asking) {
        null -> Unit
        Asking.Rename -> {
            var name by remember { mutableStateOf(conversation.title) }
            val ready = !busy && name.isNotBlank() && name.trim() != conversation.title
            val rename: () -> Unit = { act { client.renameGroup(conversation.id, name.trim()) } }
            Ask("Rename Group", "Rename", ready, cancel, rename) {
                NameField(name, "Name", !busy, { if (ready) rename() }) { name = it }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        }
        Asking.Safety -> SafetyNumbers(client, conversation.members, onChanged) { asking = null }
        Asking.Leave -> Ask("Leave ${conversation.title}?", "Leave", !busy, cancel, { act(onGone) { client.leave(conversation.id) } }, danger = true) {
            Text("You won't get its messages any more. Someone in it can add you back.")
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
        Asking.Delete -> DeleteChat(client, conversation, cancel, onGone)
        Asking.Remove -> member?.let { one ->
            Ask("Remove ${one.username}?", "Remove", !busy, cancel, {
                act({ member = null; onChanged() }) { client.removeMember(conversation.id, one.userId) }
            }, danger = true) {
                Text("They won't get this group's messages any more. You can add them back later.")
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        }
        Asking.Block -> whom?.let { one ->
            val then = { if (group) { member = null; onChanged() } else onGone() }
            Ask("Block ${one.username}?", "Block", !busy, cancel, { act(then) { client.block(one.userId) } }, danger = true) {
                Text(
                    (if (group) "They can't message or call you, and you won't see what they write in groups. They aren't told. "
                    else "They can't message or call you, and they aren't told. ") +
                        "You can unblock them in Account, under Blocked People.",
                )
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        }
        Asking.Report -> whom?.let { one ->
            var reason by remember { mutableStateOf(REASONS.first()) }
            var note by remember { mutableStateOf("") }
            var block by remember { mutableStateOf(true) }
            val send = {
                val then = {
                    member = null
                    if (block && !group) onGone() else { toast(context, "Report sent."); onChanged() }
                }
                act(then) {
                    // Blocked first: that can be repeated, and a report shouldn't be sent twice.
                    if (block && !one.blocked) client.block(one.userId)
                    client.report(one.userId, if (note.isBlank()) reason else "$reason: ${note.trim()}", emptyList())
                }
            }
            Ask("Report ${one.username}", "Send", !busy, cancel, send) {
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
                if (!one.blocked) {
                    Row(Modifier.fillMaxWidth().clickable(role = Role.Checkbox) { block = !block }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(block, null, Modifier.padding(8.dp))
                        Text("Block ${one.username}")
                    }
                }
                Text(
                    "Goes to the people who run this Tether server, with your username. They can't read your conversations, only " +
                        "what you send here. ${one.username} isn't told.",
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

/** One of the things most done with a chat, side by side at the top. */
@Composable
private fun RowScope.QuickButton(text: String, icon: ImageVector, onClick: () -> Unit) {
    Surface(
        onClick,
        Modifier.weight(1f).widthIn(max = 112.dp),
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Column(
            Modifier.padding(vertical = 12.dp, horizontal = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
            Text(text, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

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

/**
 * A sheet from the bottom, in reach of a thumb. What's chosen on it happens
 * once it has slid away: `close(then)`.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BottomSheet(onDone: () -> Unit, content: @Composable ColumnScope.(close: (then: () -> Unit) -> Unit) -> Unit) {
    // Not over a call.
    if (LocalCovered.current) return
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

/** A name to change, in [Ask]: the keyboard is there at once, and starts at its end. */
@Composable
internal fun NameField(
    name: String,
    label: String,
    enabled: Boolean,
    onDone: () -> Unit,
    username: Boolean = false,
    problem: String? = null,
    below: String? = problem,
    onName: (String) -> Unit,
) {
    var field by remember { mutableStateOf(TextFieldValue(name, TextRange(name.length))) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    OutlinedTextField(
        field,
        {
            field = if (username) it.copy(text = it.text.trim().lowercase()) else it
            onName(field.text)
        },
        Modifier.focusRequester(focus),
        label = { Text(label) },
        singleLine = true,
        enabled = enabled,
        isError = problem != null,
        supportingText = below?.let { { Text(it) } },
        keyboardOptions = if (username) {
            KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done)
        } else {
            KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done)
        },
        keyboardActions = KeyboardActions(onDone = { onDone() }),
    )
}

/** Take a group you're out of off the list. */
@Composable
internal fun DeleteChat(client: TetherClient, conversation: Conversation, onCancel: () -> Unit, onDeleted: () -> Unit) {
    var error by remember { mutableStateOf<String?>(null) }
    Ask("Delete ${conversation.title}?", "Delete", true, onCancel, {
        runCatching { client.forget(conversation.id) }
            .onSuccess { onCancel(); onDeleted() }
            .onFailure { error = it.message ?: "That didn't work." }
    }, danger = true) {
        Text("It goes from your list, with all its messages on this phone. The others keep theirs.")
        error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
    }
}

@Composable
internal fun SheetHeading(text: String, start: Dp = 24.dp) {
    Text(
        text,
        Modifier.fillMaxWidth().padding(start = start, end = 24.dp, top = 16.dp, bottom = 4.dp),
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
    /** It leads to a page of its own. */
    more: Boolean = false,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).padding(horizontal = 24.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        Icon(icon, null, tint = if (color == MaterialTheme.colorScheme.onSurface) MaterialTheme.colorScheme.onSurfaceVariant else color)
        Column(Modifier.weight(1f)) {
            Text(text, style = MaterialTheme.typography.bodyLarge, color = color)
            detail?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        if (more) Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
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
            .then(if (onClick != null) Modifier.clickable(onClickLabel = "message them", onClick = onClick) else Modifier)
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
