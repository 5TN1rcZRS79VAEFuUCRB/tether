package xyz.t3500000.tether.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Files
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.Above
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Eases
import xyz.t3500000.tether.look.Field
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LongRows
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Middle
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.Nothing
import xyz.t3500000.tether.look.Page
import xyz.t3500000.tether.look.PersonRow
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.RowButton
import xyz.t3500000.tether.look.SearchField
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.TickRow
import xyz.t3500000.tether.look.among
import xyz.t3500000.tether.look.eased
import xyz.t3500000.tether.look.heading
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.rememberKeyboard

/** For what sits at the bottom of a page: over the keyboard and the system's buttons, and beside the camera. */
@Composable
internal fun Modifier.besideTheEdges(): Modifier = windowInsetsPadding(
    WindowInsets.systemBars.union(WindowInsets.displayCutout).only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom)
        .union(rememberKeyboard()),
)

/** Start a chat: with someone you know, by username, or with several. */
@Composable
fun NewChatPage(tether: Tether, client: TetherClient, onBack: () -> Unit, onGroup: () -> Unit, onOpen: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    // Null until they've been read.
    var known by remember { mutableStateOf<List<Person>?>(null) }
    var search by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(client) {
        val people = withContext(Dispatchers.IO) { knownPeople(client) }
        known = people
        // Nobody to pick yet: straight to typing.
        if (people.isEmpty()) runCatching { focus.requestFocus() }
    }
    fun start(username: String) {
        if (busy) return
        busy = true
        error = null
        scope.launch {
            runCatching { client.startDm(username) }.onSuccess(onOpen).onFailure { error = it.message ?: "That didn't work." }
            busy = false
        }
    }
    val wanted = tidy(search)
    val found = known.orEmpty().filter { it.username.contains(wanted) }.sortedBy { !it.username.startsWith(wanted) }
    val username = searchedUsername(search)?.takeIf { name -> found.none { it.username == name } }
    Page("New Chat", onBack) { padding ->
        Column(Modifier.fillMaxSize()) {
            Above(padding) {
                SearchField(
                    search, if (known?.isEmpty() == true) "Type a username" else "Search or type a username", Modifier.focusRequester(focus), busy,
                    // Whoever it's surely about: the only one found, or that username.
                    onGo = { (found.singleOrNull()?.username ?: searchedUsername(search))?.let(::start) },
                ) { search = it; error = null }
                Eases { error?.let { Note(it, Modifier.padding(top = 7.dp), Shade.bad) } }
            }
            LongRows(padding, by = listOf(known == null, wanted.isEmpty(), username, found.map { it.userId })) {
                if (wanted.isEmpty()) among("ways") {
                    Bunch {
                        RowButton("New Group", Sign.UsersRound, onClick = onGroup)
                        RowButton("Invite a Friend", Sign.UserRoundPlus) { Files.invite(context, tether, client) }
                    }
                }
                if (username != null) item(key = "start") {
                    PersonRow("Message @$username", null, avatarName = username, detail = "Start a new chat", onClick = { start(username) })
                }
                if (found.isNotEmpty()) {
                    heading("People You Know")
                    items(found, key = { it.userId }) { person ->
                        PersonRow(person.username, rememberPicture(tether, person.userId), onClick = { start(person.username) })
                    }
                } else if (known != null && wanted.isEmpty()) {
                    item(key = "nobody") {
                        Nothing("Nobody Here Yet", Sign.UserRound, "People you've talked to show up here. For anyone else, type their username.")
                    }
                }
            }
        }
    }
}

/** People picked for a group: by ticking someone you know, or by username. */
private class Picked {
    var names by mutableStateOf<List<String>>(emptyList())

    /** Added by username, not among those you know. */
    var others by mutableStateOf<List<String>>(emptyList())
    var search by mutableStateOf("")

    fun toggle(name: String) {
        names = if (name in names) names - name else names + name
    }

    /** Who's typed joins the list, ticked. */
    fun add(name: String) {
        others = listOf(name) + others
        names = names + name
        search = ""
    }

    /** Those who were added, and those of the ones you [known], by what's typed. */
    fun found(known: List<Person>?): Pair<List<String>, List<Person>> {
        val wanted = tidy(search)
        return others.filter { it.contains(wanted) } to
            known.orEmpty().filter { it.username.contains(wanted) }.sortedBy { !it.username.startsWith(wanted) }
    }

    /** What's typed, if it could be someone who isn't in the list. */
    fun stranger(known: List<Person>): String? =
        searchedUsername(search)?.takeIf { name -> name !in others && known.none { it.username == name } }
}

@Composable
private fun rememberKnown(client: TetherClient, without: Set<String> = emptySet()): List<Person>? {
    val known by produceState<List<Person>?>(null, client) {
        value = withContext(Dispatchers.IO) { knownPeople(client).filter { it.userId !in without } }
    }
    return known
}

@Composable
private fun PickedSearch(picked: Picked, known: List<Person>?, focus: FocusRequester) = SearchField(
    picked.search, if (known?.isEmpty() == true) "Type a username" else "Search or type a username", Modifier.focusRequester(focus),
    onGo = { picked.stranger(known.orEmpty())?.let(picked::add) },
) { picked.search = it }

/** Everyone you know, and whoever was added by username. */
private fun LazyListScope.people(tether: Tether, known: List<Person>?, picked: Picked, enabled: Boolean) {
    val (others, found) = picked.found(known)
    val stranger = picked.stranger(known.orEmpty())
    if (stranger != null || others.isNotEmpty() || found.isNotEmpty()) heading("People")
    if (stranger != null) item(key = "stranger") {
        PersonRow(
            "Add @$stranger", null, Modifier.among(this), avatarName = stranger, onClick = { picked.add(stranger) },
            end = { Icon(Sign.Plus, null, Modifier.padding(end = 6.dp), Hues.of(stranger).line, 22.dp) },
        )
    }
    items(others, key = { "other $it" }) { name ->
        TickRow(name, null, name in picked.names, Modifier.among(this), enabled) { picked.toggle(name) }
    }
    items(found, key = { it.userId }) { person ->
        TickRow(person.username, rememberPicture(tether, person.userId), person.username in picked.names, Modifier.among(this), enabled) {
            picked.toggle(person.username)
            // Found, so on to the next.
            picked.search = ""
        }
    }
    if (known?.isEmpty() == true && stranger == null && others.isEmpty()) {
        item(key = "nobody") { Nothing("Nobody Here Yet", Sign.UserRound, "Add people by typing their usernames.", Modifier.among(this)) }
    }
}

/** Those who are ticked: some of them may be out of sight. */
@Composable
internal fun Ticked(names: List<String>) {
    if (names.size > 1) {
        Text(
            names.joinToString(", "), Modifier.eased().melts(names).padding(horizontal = 2.dp), Shade.dim,
            style = look(13.5), maxLines = 2, overflow = TextOverflow.Ellipsis,
        )
    }
}

/** A group: its name, and who's in it. */
@Composable
fun NewGroupPage(tether: Tether, client: TetherClient, onBack: () -> Unit, onOpen: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val known = rememberKnown(client)
    val picked = remember { Picked() }
    var name by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    fun create() {
        busy = true
        error = null
        scope.launch {
            runCatching { client.createGroup(name.trim(), picked.names) }.onSuccess(onOpen).onFailure { error = it.message ?: "That didn't work." }
            busy = false
        }
    }
    Page(
        "New Group",
        onBack,
        foot = {
            error?.let { Note(it, colour = Shade.bad) }
            Ticked(picked.names)
            MainButton(
                "Create Group", Modifier.fillMaxWidth(), enabled = name.isNotBlank() && picked.names.isNotEmpty(), busy = busy, onClick = ::create,
            )
        },
    ) { padding ->
        LongRows(padding) {
            among("name") {
                Field(
                    name, { if (!busy) name = it }, "Group name",
                    options = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
                )
                Spacer(Modifier.height(10.dp))
                PickedSearch(picked, known, focus)
            }
            people(tether, known, picked, !busy)
        }
    }
}

/** More people for a group there is already. */
@Composable
fun AddPeoplePage(tether: Tether, client: TetherClient, conversationId: String, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    val inIt = remember { runCatching { client.conversation(conversationId).members }.getOrDefault(emptyList()).mapTo(HashSet()) { it.userId } }
    val known = rememberKnown(client, without = inIt)
    val picked = remember { Picked() }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(known) { if (known?.isEmpty() == true) runCatching { focus.requestFocus() } }
    fun add() {
        busy = true
        error = null
        scope.launch {
            runCatching { client.addMembers(conversationId, picked.names) }.onSuccess { onBack() }.onFailure { error = it.message ?: "That didn't work." }
            busy = false
        }
    }
    Page(
        "Add People",
        onBack,
        foot = {
            error?.let { Note(it, colour = Shade.bad) }
            Ticked(picked.names)
            MainButton(
                if (picked.names.size > 1) "Add ${picked.names.size}" else "Add", Modifier.fillMaxWidth(),
                enabled = picked.names.isNotEmpty(), busy = busy, onClick = ::add,
            )
        },
    ) { padding ->
        Column(Modifier.fillMaxSize()) {
            Above(padding) { PickedSearch(picked, known, focus) }
            LongRows(padding, by = picked.found(known)) { people(tether, known, picked, !busy) }
        }
    }
}

/** Everyone you share a chat with, by name. */
fun knownPeople(client: TetherClient): List<Person> = runCatching { client.conversations() }.getOrDefault(emptyList())
    .filter { it.state == ConversationState.ACTIVE }
    .flatMap { it.members }
    .filter { !it.blocked }
    .distinctBy { it.userId }
    .sortedBy { it.username }

/** Everyone you've blocked, to let back in. */
@Composable
fun BlockedPage(tether: Tether, client: TetherClient, onBack: () -> Unit) {
    var blocked by remember(client) { mutableStateOf(runCatching { client.blocked() }.getOrDefault(emptyList())) }
    var busy by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun unblock(person: Person) {
        busy = person.userId
        error = null
        scope.launch {
            runCatching { client.unblock(person.userId) }
                .onSuccess { blocked = client.blocked() }
                .onFailure { error = it.message ?: "Couldn't unblock ${person.username}." }
            busy = null
        }
    }
    Page("Blocked People", onBack) { padding ->
        Box(Modifier.fillMaxSize().melts(blocked.isEmpty())) {
            if (blocked.isEmpty()) Middle(padding) {
                Nothing("Nobody's Blocked", Sign.Ban, "People you block can't message or call you, and they aren't told.")
            } else LongRows(padding) {
                items(blocked, key = { it.userId }) { person ->
                    PersonRow(
                        person.username, rememberPicture(tether, person.userId), Modifier.among(this),
                        end = { QuietButton("Unblock", small = true, enabled = busy == null, busy = busy == person.userId) { unblock(person) } },
                    )
                }
                among("about") {
                    Note(error ?: "They can't message or call you, and they aren't told.", colour = if (error == null) Shade.dim else Shade.bad)
                }
            }
        }
    }
}

/** Something shared from another app: whom it's for. It's shown in their chat before it goes. */
@Composable
fun SharePage(tether: Tether, client: TetherClient, onBack: () -> Unit, onOpen: (String) -> Unit) {
    var chats by remember { mutableStateOf<List<Conversation>?>(null) }
    var search by rememberSaveable { mutableStateOf("") }
    LaunchedEffect(client) {
        chats = withContext(Dispatchers.IO) { runCatching { client.conversations() }.getOrDefault(emptyList()) }
            .filter { it.state == ConversationState.ACTIVE }
    }
    Page("Send to…", onBack) { padding ->
        val all = chats
        Column(Modifier.fillMaxSize().melts(all?.isEmpty())) {
            if (all == null) return@Column
            if (all.isEmpty()) return@Column Middle(padding) {
                Nothing("No Chats Yet", Sign.MessagesSquare, "Once you've started one, you can send it there.")
            }
            Above(padding) { SearchField(search, "Search") { search = it } }
            val found = matching(all, search)
            LongRows(padding, by = found.map { it.id }) {
                items(found, key = { it.id }) { chat ->
                    PersonRow(chat.title, rememberPicture(tether, pictureId(chat)), onClick = { onOpen(chat.id) })
                }
                if (found.isEmpty()) item(key = "nobody") { NobodyFound(search) }
            }
        }
    }
}

@Composable
internal fun NobodyFound(search: String) = Nothing("Nobody Found", Sign.Search, "No chat or person is called “${search.trim()}”.")

/** Says so while the phone has no connection at all. */
@Composable
fun ColumnScope.OfflineBar(tether: Tether) {
    val online by tether.online.collectAsStateWithLifecycle()
    // Switching from Wi-Fi to mobile data takes a moment: that's not news.
    var shown by remember { mutableStateOf(!online) }
    LaunchedEffect(online) {
        if (!online && !shown) delay(1500)
        shown = !online
    }
    AnimatedVisibility(shown) {
        Row(
            Modifier.fillMaxWidth().background(Shade.up).padding(horizontal = 14.dp, vertical = 8.dp),
            Arrangement.spacedBy(9.dp, Alignment.CenterHorizontally),
            Alignment.CenterVertically,
        ) {
            Icon(Sign.WifiOff, null, tint = Shade.warned, across = 17.dp)
            Text("No connection. Messages go once it's back.", color = Shade.warned, style = look(13.5))
        }
    }
}
