package xyz.t3500000.tether.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.AlternateEmail
import androidx.compose.material.icons.outlined.Block
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.DeleteForever
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Devices
import androidx.compose.material.icons.outlined.Group
import androidx.compose.material.icons.outlined.GroupAdd
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.Smartphone
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.InputChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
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
import xyz.t3500000.tether.core.Device
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.TetherClient

/** For what sits at the bottom of a page: over the keyboard and the system's buttons, and beside the camera. */
@Composable
internal fun Modifier.besideTheEdges(): Modifier =
    windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))

/** A page over the list of chats: its name, the way back, and what's on it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Page(
    title: String,
    onBack: () -> Unit,
    /** Stays under the page, over the keyboard. */
    bottom: @Composable () -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(title, Modifier.semantics { heading() }) },
                navigationIcon = { IconButton(onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
            )
        },
        bottomBar = { Box(Modifier.fillMaxWidth().besideTheEdges()) { bottom() } },
        content = content,
    )
}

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
    val wanted = search.trim().removePrefix("@").lowercase()
    val found = known.orEmpty().filter { it.username.contains(wanted) }.sortedBy { !it.username.startsWith(wanted) }
    val username = searchedUsername(search)?.takeIf { name -> found.none { it.username == name } }
    Page("New Chat", onBack) { padding ->
        LazyColumn(Modifier.fillMaxSize().padding(padding)) {
            item(key = "search") {
                SearchBox(
                    search,
                    if (known.isNullOrEmpty()) "Type a username" else "Search or type a username",
                    focus,
                    busy = busy,
                    // Whoever it's surely about: the only one found, or that username.
                    onGo = { (found.singleOrNull()?.username ?: searchedUsername(search))?.let(::start) },
                ) { search = it; error = null }
            }
            error?.let { problem ->
                item(key = "error") {
                    Text(problem, Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp), color = MaterialTheme.colorScheme.error)
                }
            }
            if (wanted.isEmpty()) {
                item(key = "group") { IconRow("New Group", Icons.Outlined.GroupAdd, onClick = onGroup) }
                item(key = "invite") {
                    IconRow("Invite a Friend", Icons.Outlined.Share) { Files.invite(context, client) }
                }
            }
            if (username != null) {
                item(key = "start") {
                    PersonRow("Message @$username", null, avatarName = username, detail = "Start a new chat", onClick = { start(username) })
                }
            }
            if (found.isNotEmpty()) {
                item(key = "heading") { SheetHeading("People you know") }
                items(found, key = { it.userId }) { person ->
                    PersonRow(person.username, rememberPicture(tether, person.userId), onClick = { start(person.username) })
                }
            } else if (known != null && wanted.isEmpty()) {
                item(key = "nobody") {
                    Text(
                        "People you've talked to show up here. For anyone else, type their username.",
                        Modifier.fillMaxWidth().padding(32.dp),
                        textAlign = TextAlign.Center,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

/** People picked for a group: by ticking someone you know, or by username. */
private class Picked {
    var names by mutableStateOf<List<String>>(emptyList())
    var search by mutableStateOf("")

    fun toggle(name: String) {
        names = if (name in names) names - name else names + name
    }
}

/** Who's picked, a box to find more, and everyone you know. */
private fun LazyListScope.people(tether: Tether, known: List<Person>, picked: Picked, focus: FocusRequester?, enabled: Boolean) {
    item(key = "search") {
        SearchBox(picked.search, if (known.isEmpty()) "Type a username" else "Search or type a username", focus) { picked.search = it }
    }
    if (picked.names.isNotEmpty()) item(key = "picked") {
        FlowRow(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            picked.names.forEach { name ->
                val picture = known.firstOrNull { it.username == name }?.let { rememberPicture(tether, it.userId) }
                InputChip(
                    selected = true,
                    onClick = { picked.toggle(name) },
                    label = { Text(name) },
                    enabled = enabled,
                    avatar = { Avatar(name, 24.dp, picture) },
                    trailingIcon = { Icon(Icons.Default.Close, "Remove $name", Modifier.size(18.dp)) },
                )
            }
        }
    }
    val wanted = picked.search.trim().removePrefix("@").lowercase()
    val found = known.filter { it.username.contains(wanted) }.sortedBy { !it.username.startsWith(wanted) }
    val username = searchedUsername(picked.search)?.takeIf { name -> name !in picked.names && known.none { it.username == name } }
    if (username != null) item(key = "other") {
        PersonRow("Add @$username", null, avatarName = username, onClick = { picked.toggle(username); picked.search = "" })
    }
    if (found.isNotEmpty()) {
        item(key = "heading") { SheetHeading("People you know") }
        items(found, key = { it.userId }) { person ->
            TickRow(person.username, rememberPicture(tether, person.userId), person.username in picked.names, enabled) {
                picked.toggle(person.username)
                // Found, so on to the next.
                picked.search = ""
            }
        }
    } else if (username == null && picked.names.isEmpty()) {
        item(key = "nobody") { Nothing("Add people by typing their usernames.") }
    }
}

/** A group: its name, and who's in it. */
@Composable
fun NewGroupPage(tether: Tether, client: TetherClient, onBack: () -> Unit, onOpen: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val known = remember { knownPeople(client) }
    val picked = remember { Picked() }
    var name by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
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
        bottom = {
            Column(Modifier.fillMaxWidth().padding(16.dp)) {
                error?.let { Text(it, Modifier.padding(bottom = 8.dp), color = MaterialTheme.colorScheme.error) }
                Button(::create, Modifier.fillMaxWidth(), enabled = !busy && name.isNotBlank() && picked.names.isNotEmpty()) {
                    Text(
                        when {
                            busy -> "Creating…"
                            picked.names.isEmpty() -> "Create Group"
                            else -> "Create Group of ${picked.names.size + 1}"
                        },
                    )
                }
            }
        },
    ) { padding ->
        LazyColumn(Modifier.fillMaxSize().padding(padding), contentPadding = PaddingValues(bottom = 16.dp)) {
            item(key = "name") {
                Row(
                    Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    if (name.isBlank()) {
                        Box(Modifier.size(52.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape), contentAlignment = Alignment.Center) {
                            Icon(Icons.Outlined.Group, null, tint = MaterialTheme.colorScheme.onPrimaryContainer)
                        }
                    } else {
                        Avatar(name.trim(), 52.dp)
                    }
                    OutlinedTextField(
                        name, { name = it },
                        label = { Text("Group name") },
                        singleLine = true,
                        enabled = !busy,
                        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
                        modifier = Modifier.weight(1f),
                    )
                }
            }
            people(tether, known, picked, null, !busy)
        }
    }
}

/** More people for a group there is already. */
@Composable
fun AddPeoplePage(tether: Tether, client: TetherClient, conversationId: String, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    val known = remember {
        val inIt = runCatching { client.conversation(conversationId).members }.getOrDefault(emptyList()).map { it.userId }.toSet()
        knownPeople(client).filter { it.userId !in inIt }
    }
    val picked = remember { Picked() }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { if (known.isEmpty()) runCatching { focus.requestFocus() } }
    Page(
        "Add People",
        onBack,
        bottom = {
            Column(Modifier.fillMaxWidth().padding(16.dp)) {
                error?.let { Text(it, Modifier.padding(bottom = 8.dp), color = MaterialTheme.colorScheme.error) }
                Button(
                    {
                        busy = true
                        error = null
                        scope.launch {
                            runCatching { client.addMembers(conversationId, picked.names) }.onSuccess { onBack() }
                                .onFailure { error = it.message ?: "That didn't work." }
                            busy = false
                        }
                    },
                    Modifier.fillMaxWidth(),
                    enabled = !busy && picked.names.isNotEmpty(),
                ) {
                    Text(
                        when {
                            busy -> "Adding…"
                            picked.names.size == 1 -> "Add ${picked.names.first()}"
                            picked.names.size > 1 -> "Add ${picked.names.size} People"
                            else -> "Add"
                        },
                    )
                }
            }
        },
    ) { padding ->
        LazyColumn(Modifier.fillMaxSize().padding(padding), contentPadding = PaddingValues(bottom = 16.dp)) {
            people(tether, known, picked, focus, !busy)
        }
    }
}

/** Another device of yours: the code it shows, typed here. */
@Composable
fun LinkDevicePage(client: TetherClient, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var code by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var linked by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    val ready = !busy && code.count { it.isDigit() } == 12
    fun link() {
        if (!ready) return
        busy = true
        error = null
        scope.launch {
            runCatching { client.approveLink(code) }.onSuccess { linked = true }.onFailure { error = it.message ?: "That didn't work." }
            busy = false
        }
    }
    Page("Link a Device", onBack) { padding ->
        Column(
            Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(Icons.Outlined.Devices, null, Modifier.size(56.dp), tint = MaterialTheme.colorScheme.primary)
            if (linked) {
                Text("Linked", style = MaterialTheme.typography.titleLarge)
                Text("Your chats appear on it in a moment.", textAlign = TextAlign.Center)
                Button(onBack, Modifier.fillMaxWidth()) { Text("Done") }
                return@Column
            }
            Text(
                "On the new device, choose “I Already Have One”, then type the 12-digit code it shows.\n\n" +
                    "Only do this for your own devices: they can read your messages.",
                textAlign = TextAlign.Center,
            )
            OutlinedTextField(
                value = code,
                // As it's shown there: in groups of four.
                onValueChange = { typed -> code = typed.filter { it.isDigit() || it == '-' || it == ' ' }.take(16); error = null },
                label = { Text("Link code") },
                placeholder = {
                    Text("1234-5678-9012", Modifier.fillMaxWidth(), style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
                },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Phone, imeAction = ImeAction.Go),
                keyboardActions = KeyboardActions(onGo = { link() }),
                textStyle = MaterialTheme.typography.headlineSmall.copy(textAlign = TextAlign.Center),
                singleLine = true,
                isError = error != null,
                supportingText = error?.let { { Text(it) } },
                enabled = !busy,
                modifier = Modifier.fillMaxWidth().focusRequester(focus),
            )
            Button(::link, Modifier.fillMaxWidth(), enabled = ready) { Text(if (busy) "Linking…" else "Link") }
        }
    }
}

/** Your name and picture (which you can change here), and everything about the account. */
@Composable
fun AccountPage(
    tether: Tether,
    client: TetherClient,
    onBack: () -> Unit,
    onLink: () -> Unit,
    onNotifications: () -> Unit,
    onBlocked: () -> Unit,
) {
    var me by remember(client) { mutableStateOf(client.account()) }
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var signingOut by remember { mutableStateOf(false) }
    // Empty until it's known, and with a server too old to say.
    var devices by remember(client) { mutableStateOf<List<Device>>(emptyList()) }
    suspend fun loadDevices() { runCatching { client.devices() }.onSuccess { devices = it } }
    LaunchedEffect(client) {
        loadDevices()
        // One linked or removed meanwhile changes who's in the chats.
        tether.events.collect { if (it is Event.ConversationsChanged) loadDevices() }
    }
    val picture = rememberPicture(tether, me.userId)
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val uris = LocalUriHandler.current
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() }
    fun apply(image: Pair<ByteArray, String>?) {
        busy = true
        error = null
        scope.launch {
            runCatching { client.setPicture(image?.first, image?.second ?: "") }
                .onFailure { error = it.message ?: "Couldn't change your picture." }
            busy = false
        }
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val image = withContext(Dispatchers.Default) { runCatching { squarePicture(context, uri) }.getOrNull() }
            if (image == null) error = "Couldn't read that picture." else apply(image)
        }
    }
    fun choose() = pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
    Page("Account", onBack) { padding ->
        Column(
            Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(bottom = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier.padding(top = 8.dp).clip(CircleShape)
                    .clickable(enabled = !busy, onClickLabel = "choose a picture", role = Role.Button) { choose() },
                contentAlignment = Alignment.Center,
            ) {
                Avatar(me.username, 112.dp, picture)
                if (busy) CircularProgressIndicator(Modifier.size(112.dp))
            }
            Text("@${me.username}", Modifier.padding(top = 12.dp), style = MaterialTheme.typography.headlineSmall)
            Text(
                "Only the people you talk to can see your picture.",
                Modifier.padding(horizontal = 32.dp, vertical = 4.dp),
                style = MaterialTheme.typography.bodySmall,
                textAlign = TextAlign.Center,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            error?.let { Text(it, Modifier.padding(horizontal = 24.dp), color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center) }
            SheetHeading("You")
            SheetRow("Change Username", Icons.Outlined.AlternateEmail) { renaming = true }
            SheetRow(if (picture == null) "Choose Picture" else "Change Picture", Icons.Outlined.Image) { if (!busy) choose() }
            if (picture != null) SheetRow("Remove Picture", Icons.Outlined.DeleteOutline) { if (!busy) apply(null) }
            SheetRow("Invite a Friend", Icons.Outlined.Share) { Files.invite(context, client) }
            SheetHeading("This phone")
            SheetRow("Notifications", Icons.Outlined.Notifications, more = true, onClick = onNotifications)
            SheetHeading("Privacy")
            SheetRow("Blocked People", Icons.Outlined.Block, more = true, onClick = onBlocked)
            SheetHeading("Devices")
            for (device in devices) DeviceRow(client, device) { scope.launch { loadDevices() } }
            SheetRow("Link a Device", Icons.Outlined.Devices, detail = "Use Tether on a computer or another phone too", more = true, onClick = onLink)
            SheetHeading("Recovery key")
            RecoverySection(client, enabled = !busy)
            SheetHeading("About")
            SheetRow("Privacy Policy", Icons.Outlined.Lock) { runCatching { uris.openUri(PRIVACY) } }
            SheetRow("Terms of Use", Icons.Outlined.Description) { runCatching { uris.openUri(TERMS) } }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            if (devices.isNotEmpty()) SheetRow("Sign Out", Icons.AutoMirrored.Outlined.Logout) { signingOut = true }
            SheetRow("Delete Account", Icons.Outlined.DeleteForever, MaterialTheme.colorScheme.error) { deleting = true }
            Text(
                listOfNotNull(version?.let { "Tether $it" }, tether.serverUrl.substringAfter("://")).joinToString(" · "),
                Modifier.padding(top = 16.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    if (deleting) DeleteAccount(tether, me.username) { deleting = false }
    if (signingOut) SignOut(tether, client, alone = devices.size == 1) { signingOut = false }
    if (renaming) RenameSelf(client, me.username, onDone = { renaming = false }) { me = client.account(); renaming = false }
}

/** One of your devices; any but this phone can be signed out. */
@Composable
private fun DeviceRow(client: TetherClient, device: Device, onRemoved: () -> Unit) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var removing by remember(device.id) { mutableStateOf(false) }
    var busy by remember(device.id) { mutableStateOf(false) }
    var error by remember(device.id) { mutableStateOf<String?>(null) }
    val phone = device.platform == "ios" || device.platform == "android"
    Row(
        Modifier.fillMaxWidth().padding(start = 24.dp, end = 12.dp).heightIn(min = 64.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        Icon(if (phone) Icons.Outlined.Smartphone else Icons.Outlined.Computer, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Column(Modifier.weight(1f)) {
            Text(device.name, style = MaterialTheme.typography.bodyLarge)
            Text(
                if (device.current) "This phone" else lastUsed(context, device.lastUsed),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (!device.current) {
            TextButton({ removing = true }, Modifier.semantics { contentDescription = "Remove ${device.name}" }) { Text("Remove") }
        }
    }
    if (removing) {
        Ask("Remove ${device.name}?", if (busy) "Removing…" else "Remove", !busy, { if (!busy) removing = false }, {
            busy = true
            error = null
            scope.launch {
                runCatching { client.removeDevice(device.id) }
                    .onSuccess { removing = false; onRemoved() }
                    .onFailure { error = it.message ?: "Couldn't remove it." }
                busy = false
            }
        }, danger = true) {
            Text("It's signed out at once, and no messages or calls reach it any more. If you still have it, you can link it again.")
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
    }
}

/** Only this phone leaves the account, unless there would be no way back into it. */
@Composable
private fun SignOut(tether: Tether, client: TetherClient, alone: Boolean, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var recoverable by remember { mutableStateOf(if (alone) null else true) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) {
        if (alone) runCatching { client.recoveryEnabled() }.onSuccess { recoverable = it }.onFailure { error = it.message }
    }
    if (recoverable == false) {
        return AlertDialog(
            onDismissRequest = onDone,
            title = { Text("Set up a recovery key first") },
            text = { Text("This is your only device. Without a recovery key, signing out would lose your account and chats for good.") },
            confirmButton = { TextButton(onDone) { Text("OK") } },
        )
    }
    Ask("Sign out of this phone?", if (busy) "Signing Out…" else "Sign Out", !busy && recoverable == true, { if (!busy) onDone() }, {
        busy = true
        error = null
        scope.launch {
            runCatching { tether.signOut() }.onFailure { error = it.message ?: "Couldn't sign out." }
            busy = false
        }
    }, danger = true) {
        Text(
            if (alone) {
                "Everything in Tether on this phone is erased. It's your only device: only your username and recovery key bring your " +
                    "account and chats back, so make sure you have the key."
            } else {
                "Everything in Tether on this phone is erased. Your account and chats stay on your other devices."
            },
        )
        error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
    }
}

/** Everyone you've blocked, to let back in. */
@Composable
fun BlockedPage(tether: Tether, client: TetherClient, onBack: () -> Unit) {
    var blocked by remember(client) { mutableStateOf(runCatching { client.blocked() }.getOrDefault(emptyList())) }
    var busy by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    Page("Blocked People", onBack) { padding ->
        if (blocked.isEmpty()) {
            Column(
                Modifier.fillMaxSize().padding(padding).padding(32.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text("Nobody's Blocked", style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
                Text(
                    "People you block can't message or call you, and they aren't told.",
                    Modifier.padding(top = 12.dp),
                    textAlign = TextAlign.Center,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        } else LazyColumn(Modifier.fillMaxSize().padding(padding), contentPadding = PaddingValues(bottom = 24.dp)) {
            item(key = "about") {
                Text(
                    error ?: "They can't message or call you, and they aren't told.",
                    Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (error == null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error,
                )
            }
            items(blocked, key = { it.userId }) { one ->
                Row(Modifier.fillMaxWidth().animateItem().padding(end = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { PersonRow(one.username, rememberPicture(tether, one.userId)) }
                    TextButton({
                        busy = one.userId
                        error = null
                        scope.launch {
                            runCatching { client.unblock(one.userId) }
                                .onSuccess { blocked = client.blocked() }
                                .onFailure { error = it.message ?: "Couldn't unblock ${one.username}." }
                            busy = null
                        }
                    }, enabled = busy == null) { Text("Unblock") }
                }
            }
        }
    }
}

/** For good, so it takes typing your username. */
@Composable
private fun DeleteAccount(tether: Tether, username: String, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var typed by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    Ask(
        "Delete your account?",
        if (busy) "Deleting…" else "Delete Account",
        !busy && typed.trim().lowercase() == username,
        { if (!busy) onDone() },
        {
            busy = true
            error = null
            scope.launch {
                runCatching { tether.deleteAccount(username) }.onFailure { error = it.message ?: "Couldn't delete it." }
                busy = false
            }
        },
        danger = true,
    ) {
        Text(
            "This can't be undone. Your account, its backup and the files you sent are deleted from the server, all your devices are " +
                "signed out, and everything in Tether on this phone is erased. People keep the messages you already sent them.",
        )
        OutlinedTextField(
            typed, { typed = it },
            label = { Text("Type $username to go on") },
            singleLine = true,
            enabled = !busy,
            isError = error != null,
            supportingText = error?.let { { Text(it) } },
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
        )
    }
}

private const val PRIVACY = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/PRIVACY.md"

@Composable
private fun RenameSelf(client: TetherClient, current: String, onDone: () -> Unit, onChanged: () -> Unit) {
    val scope = rememberCoroutineScope()
    var wanted by remember { mutableStateOf(current) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    fun change() {
        busy = true
        error = null
        scope.launch {
            runCatching { client.changeUsername(wanted) }.onSuccess { onChanged() }
                .onFailure { error = it.message ?: "Couldn't change your username." }
            busy = false
        }
    }
    Ask("Change Username", "Change", !busy && wanted.length >= 3 && wanted != current, { if (!busy) onDone() }, ::change) {
        OutlinedTextField(
            value = wanted,
            onValueChange = { wanted = it.trim().lowercase() },
            label = { Text("New username") },
            singleLine = true,
            enabled = !busy,
            isError = error != null,
            supportingText = (error ?: USERNAMES.takeIf { wanted.length >= 3 && searchedUsername(wanted) != wanted })?.let { { Text(it) } },
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
        )
        Text(
            "Everyone you talk to will see the new one. Your old username stays reserved for you for 30 days, and you can change it once a week.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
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
        Column(Modifier.fillMaxSize().padding(padding)) {
            val all = chats ?: return@Column
            if (all.size > 6) SearchBox(search, "Search") { search = it }
            val found = matching(all, search)
            LazyColumn(Modifier.fillMaxSize()) {
                items(found, key = { it.id }) { chat ->
                    PersonRow(chat.title, rememberPicture(tether, pictureId(chat)), onClick = { onOpen(chat.id) })
                }
                if (found.isEmpty()) item {
                    Text(
                        if (all.isEmpty()) "You have no chats to send it to yet." else "No chats found.",
                        Modifier.fillMaxWidth().padding(32.dp),
                        textAlign = TextAlign.Center,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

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
            Modifier.fillMaxWidth().padding(bottom = 8.dp)
                .background(MaterialTheme.colorScheme.surfaceContainerHighest).padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(Icons.Outlined.CloudOff, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Text("No connection. Messages go once it's back.", style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/** A row with its icon in a circle, lined up with the people under it. */
@Composable
internal fun IconRow(text: String, icon: ImageVector, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).padding(horizontal = 24.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Box(Modifier.size(40.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = MaterialTheme.colorScheme.onPrimaryContainer)
        }
        Text(text, style = MaterialTheme.typography.bodyLarge)
    }
}

/** What to add to a message, as big buttons in reach of a thumb. */
@Composable
fun AttachSheet(onDone: () -> Unit, onCamera: () -> Unit, onMedia: () -> Unit, onFile: () -> Unit) {
    BottomSheet(onDone) { close ->
        Row(
            Modifier.fillMaxWidth().widthIn(max = 480.dp).padding(horizontal = 24.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceEvenly,
        ) {
            AttachButton("Camera", Icons.Outlined.PhotoCamera) { close(onCamera) }
            AttachButton("Photos", Icons.Outlined.Image) { close(onMedia) }
            AttachButton("File", Icons.Outlined.Description) { close(onFile) }
        }
    }
}

@Composable
private fun AttachButton(text: String, icon: ImageVector, onClick: () -> Unit) {
    Column(
        Modifier.clip(MaterialTheme.shapes.large).clickable(role = Role.Button, onClick = onClick).padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.size(60.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape), contentAlignment = Alignment.Center) {
            Icon(icon, null, Modifier.size(28.dp), tint = MaterialTheme.colorScheme.onPrimaryContainer)
        }
        Text(text, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
