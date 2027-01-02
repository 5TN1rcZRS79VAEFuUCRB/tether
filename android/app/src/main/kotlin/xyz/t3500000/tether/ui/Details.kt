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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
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
import xyz.t3500000.tether.look.Ask
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Eases
import xyz.t3500000.tether.look.Fades
import xyz.t3500000.tether.look.Field
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.LongRows
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.Page
import xyz.t3500000.tether.look.PersonRow
import xyz.t3500000.tether.look.Ringed
import xyz.t3500000.tether.look.RowButton
import xyz.t3500000.tether.look.RowSwitch
import xyz.t3500000.tether.look.RowWords
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.SheetHead
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.among
import xyz.t3500000.tether.look.eased
import xyz.t3500000.tether.look.focusedAtOnce
import xyz.t3500000.tether.look.heading
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.origin
import xyz.t3500000.tether.look.row
import xyz.t3500000.tether.look.title
import xyz.t3500000.tether.look.written

/** What's asked about before it's done. */
private sealed interface Asking {
    data object Rename : Asking
    data object Leave : Asking
    data object Delete : Asking
    class Remove(val person: Person) : Asking
    class Block(val person: Person) : Asking
}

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
    onSafety: () -> Unit,
    onAddPeople: () -> Unit,
    onForward: (List<String>) -> Unit,
    onReport: (userId: String) -> Unit,
    /** You left it, or blocked them. */
    onGone: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var loaded by remember { mutableStateOf(runCatching { client.conversation(conversationId) }.getOrNull()) }
    /** The newest photos and videos. */
    var photos by remember { mutableStateOf<List<Message>>(emptyList()) }
    suspend fun reload() {
        withContext(Dispatchers.IO) {
            runCatching { client.conversation(conversationId) to client.shared(conversationId, SharedKind.MEDIA, null, 12u) }
        }.onSuccess { (conversation, newest) -> loaded = conversation; photos = newest }
    }
    LaunchedEffect(conversationId) {
        reload()
        tether.events.collect { if (it is Event.ConversationsChanged || it is Event.Message) reload() }
    }
    val conversation = loaded ?: return
    val me by tether.me.collectAsStateWithLifecycle()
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

    fun act(then: suspend () -> Unit = { reload() }, what: suspend () -> Unit) {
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

    Page(
        "Details",
        onBack,
        actions = { Fades(busy && asking == null) { CircularProgressIndicator(Modifier.padding(end = 10.dp).size(20.dp), strokeWidth = 2.dp) } },
        titled = false,
    ) { padding ->
        LongRows(padding) {
            among("who") {
                Eases(Modifier.fillMaxWidth(), middle = true) {
                    val change = if (group && active) Modifier.clip(CircleShape).clickable(enabled = !busy) { choosePicture() } else Modifier
                    // There's a row for that too.
                    Box(Modifier.clearAndSetSemantics {}.then(change)) { Ringed(conversation.title, 104.dp, picture, thick = 3.5.dp, gap = 3.dp) }
                    Text(
                        conversation.title, Modifier.eased().melts(conversation.title).padding(top = 14.dp).semantics { heading() },
                        textAlign = TextAlign.Center, style = title(22.0).written,
                    )
                    val under = when {
                        conversation.state == ConversationState.LEFT -> "You're no longer in it"
                        group -> "${conversation.members.size + 1} people"
                        person?.blocked == true -> "Blocked"
                        person?.verified == true -> "Safety number verified"
                        else -> null
                    }
                    under?.let { Text(it, Modifier.melts(it).padding(top = 2.dp), Shade.dim, textAlign = TextAlign.Center, style = look(15.0)) }
                    if (asking == null) error?.let {
                        Text(it, Modifier.padding(top = 10.dp), Shade.bad, textAlign = TextAlign.Center, style = look(14.0))
                    }
                    Row(
                        Modifier.padding(top = 18.dp).widthIn(max = 420.dp).fillMaxWidth(), Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                    ) {
                        if (active) {
                            Quick("Call", Sign.Phone, Hues.of(conversation.title)) { onCall(false) }
                            Quick("Video", Sign.Video) { onCall(true) }
                            Quick(if (conversation.muted) "Unmute" else "Mute", if (conversation.muted) Sign.Bell else Sign.BellOff) {
                                if (conversation.muted) act { client.setMuted(conversation.id, false, null) } else muting = true
                            }
                        }
                        Quick("Search", Sign.Search, onClick = onSearch)
                    }
                    if (conversation.muted) {
                        Note("${mutedNote(context, conversation).removeSuffix(".")}. Calls still ring.", Modifier.padding(top = 12.dp))
                    }
                }
            }
            among("about") {
                Bunch {
                    AllShared(client, photos, onShared) { viewing = it }
                    if (active && Build.VERSION.SDK_INT >= 30 && !conversation.muted) {
                        RowButton("Sound and Priority", Sign.BellRing, leaves = true) { openChatSettings(context, conversation.id) }
                    }
                    RowButton(if (group) "Safety Numbers" else "Safety Number", Sign.ShieldCheck, goes = true, onClick = onSafety)
                }
            }
            if (group) {
                heading("People")
                item(key = "you") { PersonRow("You", rememberPicture(tether, me?.userId), Modifier.among(this), me?.username.orEmpty()) }
                items(conversation.members, key = { it.userId }) { one ->
                    PersonRow(
                        one.username, rememberPicture(tether, one.userId), Modifier.among(this),
                        detail = if (one.blocked) "Blocked" else if (one.verified) "Safety number verified" else null,
                        onClick = { if (!busy) member = one },
                        end = { Icon(Sign.Ellipsis, null, Modifier.padding(end = 6.dp), Shade.faint, 18.dp) },
                    )
                }
            }
            if (group && active) {
                among("changes") {
                    Bunch {
                        RowButton("Add People", Sign.UserRoundPlus, onClick = onAddPeople)
                        RowButton("Rename", Sign.Pencil) { asking = Asking.Rename }
                        RowButton(if (picture == null) "Choose Picture" else "Change Picture", Sign.Image, enabled = !busy) { choosePicture() }
                        if (picture != null) {
                            RowButton("Remove Picture", Sign.Trash2, enabled = !busy) { act { client.setGroupPicture(conversation.id, null, "") } }
                        }
                    }
                }
                among("leave") { Bunch { RowButton("Leave Group", Sign.LogOut, colour = Shade.bad) { asking = Asking.Leave } } }
            }
            if (conversation.state == ConversationState.LEFT) {
                among("delete") { Bunch { RowButton("Delete Chat", Sign.Trash2, colour = Shade.bad) { asking = Asking.Delete } } }
            }
            if (person != null) among("person") {
                Bunch {
                    if (person.blocked) RowButton("Unblock", Sign.Ban, enabled = !busy) { act { client.unblock(person.userId) } }
                    else RowButton("Block", Sign.Ban, colour = Shade.bad) { asking = Asking.Block(person) }
                    RowButton("Report…", Sign.MessageSquareWarning, colour = Shade.bad) { onReport(person.userId) }
                }
            }
            among("safe") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Icon(Sign.LockKeyhole, null, Modifier.padding(top = 1.dp), Shade.dim, 15.dp)
                    Note("What you write and say here is locked on your device and opened on theirs. The server in between can't read it.")
                }
            }
        }
    }

    viewing?.let { one ->
        Viewer(client, sightsIn(photos), one, rememberSaver(client), onForward = { viewing = null; onForward(listOf(it.id)) }) { viewing = null }
    }
    if (muting) MuteFor({ muting = false }) { until -> act { client.setMuted(conversation.id, true, until) } }
    member?.let { one ->
        Sheet({ member = null }) { close ->
            SheetHead(one.username, rememberPicture(tether, one.userId))
            Bunch {
                if (one.blocked) RowButton("Unblock", Sign.Ban) { close { act { client.unblock(one.userId) } } }
                else RowButton("Message", Sign.MessageSquare) { close { act(then = {}) { onOpen(client.startDm(one.username)) } } }
                if (active) RowButton("Remove from Group", Sign.UserRoundMinus, colour = Shade.bad) { close { asking = Asking.Remove(one) } }
                if (!one.blocked) RowButton("Block", Sign.Ban, colour = Shade.bad) { close { asking = Asking.Block(one) } }
                RowButton("Report…", Sign.MessageSquareWarning, colour = Shade.bad) { close { onReport(one.userId) } }
            }
        }
    }

    val cancel = { if (!busy) { asking = null; error = null } }
    when (val what = asking) {
        null -> Unit
        Asking.Rename -> {
            var name by rememberSaveable { mutableStateOf(conversation.title) }
            val other = name.trim().let { it.isNotEmpty() && it != conversation.title }
            fun rename() { if (other && !busy) act { client.renameGroup(conversation.id, name.trim()) } }
            Ask("Rename Group", "Rename", other, cancel, ::rename, busy = busy, types = true) {
                Field(
                    name, { if (!busy) name = it }, "Group name", Modifier.focusedAtOnce(), problem = error,
                    options = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                    actions = KeyboardActions(onDone = { rename() }),
                )
            }
        }
        Asking.Leave -> Ask("Leave ${conversation.title}?", "Leave", true, cancel, { act({ onGone() }) { client.leave(conversation.id) } }, true, busy) {
            Text("You won't get its messages any more. Someone in it can add you back.")
            error?.let { Text(it, color = Shade.bad) }
        }
        Asking.Delete -> DeleteChat(client, conversation, cancel, onGone)
        is Asking.Remove -> Ask("Remove ${what.person.username}?", "Remove", true, cancel, {
            act { client.removeMember(conversation.id, what.person.userId) }
        }, true, busy) {
            Text("They won't get this group's messages any more. You can add them back later.")
            error?.let { Text(it, color = Shade.bad) }
        }
        is Asking.Block -> Ask("Block ${what.person.username}?", "Block", true, cancel, {
            act({ if (group) reload() else onGone() }) { client.block(what.person.userId) }
        }, true, busy) {
            Text(
                (if (group) "They can't message or call you, and you won't see what they write in groups. They aren't told. "
                else "They can't message or call you, and they aren't told. ") +
                    "You can unblock them in Settings, under Blocked People.",
            )
            error?.let { Text(it, color = Shade.bad) }
        }
    }
}

/** One of the things most done with a chat, side by side at the top: a sign on a tile, with a word under it. */
@Composable
private fun RowScope.Quick(name: String, sign: Sign, hue: Hue? = null, onClick: () -> Unit) {
    val shape = RoundedCornerShape(13.dp)
    Column(
        Modifier.weight(1f, fill = false).widthIn(max = 99.dp).fillMaxWidth().clip(shape).clickable(role = Role.Button, onClick = onClick)
            .melts(name),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterHorizontally,
    ) {
        Box(Modifier.fillMaxWidth().height(46.dp).background(hue?.middle ?: LocalGround.current.row, shape), Alignment.Center) {
            Icon(sign, null, tint = hue?.line ?: Shade.ink, across = 22.dp)
        }
        Text(name, Modifier.padding(bottom = 4.dp), Shade.dim, style = look(12.5), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** The way to everything that was sent, and the newest of it. */
@Composable
private fun AllShared(client: TetherClient, photos: List<Message>, onAll: () -> Unit, onOne: (Sight) -> Unit) {
    Eases(Modifier.clickable(role = Role.Button, onClick = onAll).row()) {
        Row(Modifier.heightIn(min = 36.dp), verticalAlignment = Alignment.CenterVertically) {
            RowWords("Photos, Files and Links", Sign.Images)
            Icon(Sign.ChevronRight, null, Modifier.padding(start = 10.dp), Shade.faint, 18.dp)
        }
        if (photos.isNotEmpty()) Row(Modifier.padding(top = 8.dp, bottom = 6.dp), Arrangement.spacedBy(4.dp)) {
            photos.take(4).forEach { message ->
                val attachment = (message.body as MessageBody.Attachment).attachment
                val sight = Sight(attachment, message)
                Box(
                    Modifier.weight(1f, fill = false).widthIn(max = 84.dp).aspectRatio(1f).origin(sight.id, 9.dp).clip(RoundedCornerShape(9.dp))
                        .background(LocalGround.current.button)
                        .clickable { if (attachment.viewable) onOne(sight) else onAll() },
                    Alignment.Center,
                ) { SmallPicture(client, attachment) }
            }
        }
    }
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
        error?.let { Text(it, color = Shade.bad) }
    }
}

/** The numbers to compare with someone, to be sure it's them. */
@Composable
fun SafetyPage(client: TetherClient, conversationId: String, onBack: () -> Unit) {
    val people = remember { runCatching { client.conversation(conversationId).members }.getOrDefault(emptyList()) }
    var verified by remember { mutableStateOf(people.filter { it.verified }.map { it.userId }.toSet()) }
    Page(if (people.size == 1) "Safety Number" else "Safety Numbers", onBack) { padding ->
        LongRows(padding) {
            among("how") {
                Text("Compare these in person or on a call. If they're the same on both sides, nobody is in between.", color = Shade.dim, style = look(15.0))
            }
            items(people, key = { it.userId }) { person ->
                Column(Modifier.padding(horizontal = 18.dp, vertical = 12.dp)) {
                    Bunch(person.username) {
                        SelectionContainer(Modifier.row()) {
                            Text(
                                remember { runCatching { client.safetyNumber(person.userId) }.getOrDefault("Unknown") }, Modifier.padding(vertical = 6.dp),
                                style = look(16.0).copy(fontFamily = FontFamily.Monospace),
                            )
                        }
                        RowSwitch("They're the Same", person.userId in verified) { on ->
                            runCatching { client.setVerified(person.userId, on) }
                                .onSuccess { verified = if (on) verified + person.userId else verified - person.userId }
                        }
                    }
                }
            }
        }
    }
}
