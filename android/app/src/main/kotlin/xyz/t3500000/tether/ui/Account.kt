package xyz.t3500000.tether.ui

import android.content.ClipData
import android.content.Intent
import android.os.PersistableBundle
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.RawRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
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
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Files
import xyz.t3500000.tether.Notifications
import xyz.t3500000.tether.R
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.VERSION_FROM
import xyz.t3500000.tether.core.Account
import xyz.t3500000.tether.core.Device
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.NotificationContent
import xyz.t3500000.tether.core.NotificationSettings
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.serverName
import xyz.t3500000.tether.look.Above
import xyz.t3500000.tether.look.Ask
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Choice
import xyz.t3500000.tether.look.Eases
import xyz.t3500000.tether.look.Field
import xyz.t3500000.tether.look.Heading
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.MainRow
import xyz.t3500000.tether.look.Middle
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.Nothing
import xyz.t3500000.tether.look.Page
import xyz.t3500000.tether.look.Panel
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Ringed
import xyz.t3500000.tether.look.RowButton
import xyz.t3500000.tether.look.RowSwitch
import xyz.t3500000.tether.look.RowWords
import xyz.t3500000.tether.look.Rows
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.drawn
import xyz.t3500000.tether.look.eased
import xyz.t3500000.tether.look.fits
import xyz.t3500000.tether.look.focusedAtOnce
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.row
import xyz.t3500000.tether.look.title

private enum class Tab(val title: String, val sign: Sign) {
    You("You", Sign.UserRound), Devices("Devices", Sign.Smartphone), Look("Look", Sign.Palette), Notifications("Notifications", Sign.Bell)
}

/** You, your devices, and how Tether looks and tells you about things. */
@Composable
fun AccountPage(
    tether: Tether,
    client: TetherClient,
    onBack: () -> Unit,
    onLink: () -> Unit,
    onEmojis: () -> Unit,
    onBlocked: () -> Unit,
    onCredits: () -> Unit,
) {
    var tab by rememberSaveable { mutableStateOf(Tab.You) }
    // Empty until it's known, and with a server too old to say.
    var devices by remember(client) { mutableStateOf(emptyList<Device>()) }
    suspend fun load() { runCatching { client.devices() }.onSuccess { devices = it } }
    LaunchedEffect(client) {
        load()
        // One linked or removed meanwhile changes who's in the chats.
        tether.events.collect { if (it is Event.ConversationsChanged) load() }
    }
    val scope = rememberCoroutineScope()
    Page("Settings", onBack) { padding ->
        Column {
            Above(padding) { Tabs(tab) { tab = it } }
            // Each has its own place to be scrolled to.
            Box(Modifier.melts(tab)) {
                when (tab) {
                    Tab.You -> Rows(padding) { AboutYou(tether, client, onEmojis, onBlocked, onCredits) }
                    Tab.Devices -> Rows(padding) {
                        Bunch(note = "Your chats and calls are on each of them.") {
                            for (device in devices) key(device.id) { DeviceRow(client, device) { scope.launch { load() } } }
                            MainRow("Link a Device", Sign.Plus, onClick = onLink)
                        }
                        if (devices.isNotEmpty()) SignOut(tether, client, alone = devices.size == 1, onKey = { tab = Tab.You })
                    }
                    Tab.Look -> Rows(padding) { HowItLooks() }
                    Tab.Notifications -> Rows(padding) { WhatItTells(tether, client) }
                }
            }
        }
    }
}

@Composable
private fun Tabs(chosen: Tab, onChoose: (Tab) -> Unit) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp)) {
        for (tab in Tab.entries) {
            val on = tab == chosen
            val words = if (on) Shade.ink else Shade.dim
            Column(
                Modifier.weight(1f).clip(RoundedCornerShape(10.dp)).melts(on).background(if (on) Shade.higher else Color.Transparent)
                    .selectable(on, role = Role.Tab) { onChoose(tab) }.heightIn(min = 54.dp).padding(horizontal = 3.dp, vertical = 6.dp),
                Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                Icon(tab.sign, null, tint = words, across = 21.dp)
                Text(
                    tab.title, color = words, style = look(12.0, FontWeight.Medium), maxLines = 1, softWrap = false,
                    autoSize = fits(9.0, 12.0),
                )
            }
        }
    }
}

// You.

/** Your picture and your name, and everything about the account. */
@Composable
private fun AboutYou(tether: Tether, client: TetherClient, onEmojis: () -> Unit, onBlocked: () -> Unit, onCredits: () -> Unit) {
    val account by tether.me.collectAsStateWithLifecycle()
    val me = account ?: return
    val context = LocalContext.current
    val uris = LocalUriHandler.current
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() }
    YourPicture(tether, client, me)
    Bunch {
        RowButton("Change Username", Sign.Pencil) { renaming = true }
        RowButton("Your Emojis", Sign.Sticker, goes = true, onClick = onEmojis)
        RowButton("Invite a Friend", Sign.UserRoundPlus) { Files.invite(context, tether, client) }
        RowButton("Blocked People", Sign.Ban, goes = true, onClick = onBlocked)
    }
    RecoveryKey(tether, client)
    Bunch("About") {
        RowButton("Privacy Policy", leaves = true) { runCatching { uris.openUri(PRIVACY) } }
        RowButton("Terms of Use", leaves = true) { runCatching { uris.openUri(TERMS) } }
        RowButton("Credits", goes = true, onClick = onCredits)
        Fact("Server", serverName(me.serverUrl))
        version?.let { Fact("Version", it + VERSION_FROM) }
    }
    Bunch { RowButton("Delete Account", Sign.Trash2, colour = Shade.bad) { deleting = true } }
    if (renaming) RenameYou(tether, me.username) { renaming = false }
    if (deleting) DeleteAccount(tether, me.username) { deleting = false }
}

private const val PRIVACY = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/PRIVACY.md"

@Composable
private fun Fact(title: String, value: String) {
    Row(Modifier.semantics(mergeDescendants = true) {}.row(), verticalAlignment = Alignment.CenterVertically) { RowWords(title, value = value) }
}

/** Your picture, to change with a tap, and what the others know you by. */
@Composable
private fun YourPicture(tether: Tether, client: TetherClient, me: Account) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val mine = LocalMine.current
    val picture = rememberPicture(tether, me.userId)
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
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
    Eases(Modifier.fillMaxWidth(), apart = 12.dp, middle = true) {
        Box(contentAlignment = Alignment.BottomEnd) {
            // The button beside it says what a tap does.
            Box(Modifier.clearAndSetSemantics {}.clip(CircleShape).clickable(enabled = !busy) { choose() }) {
                Ringed(me.username, 118.dp, picture, thick = 4.dp, gap = 3.dp)
            }
            Box(
                Modifier.offset(x = 6.dp, y = 4.dp).clip(CircleShape).background(LocalGround.current.under)
                    .clickable(enabled = !busy, role = Role.Button) { choose() }.padding(3.dp).size(38.dp).melts(busy)
                    .background(mine.line, CircleShape),
                Alignment.Center,
            ) {
                if (busy) CircularProgressIndicator(Modifier.size(19.dp), mine.on, strokeWidth = 2.dp)
                else Icon(Sign.Camera, if (picture == null) "Choose Picture" else "Change Picture", tint = mine.on, across = 19.dp)
            }
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                "@${me.username}", Modifier.semantics { heading() }, style = title(22.0), maxLines = 1, softWrap = false,
                autoSize = fits(13.0, 22.0),
            )
            // Most people are on Tether's own.
            client.otherServer(tether.serverUrl)?.let {
                Text("on $it", Modifier.padding(top = 2.dp), Shade.dim, textAlign = TextAlign.Center, style = look(15.0))
            }
        }
        Text(
            "Only the people you talk to can see your picture: it's end-to-end encrypted.",
            Modifier.widthIn(max = 420.dp), Shade.dim, textAlign = TextAlign.Center, style = look(13.5),
        )
        if (picture != null) QuietButton("Remove Picture", words = Shade.bad, small = true, enabled = !busy) { apply(null) }
        error?.let { Text(it, Modifier.eased().melts(it), Shade.bad, textAlign = TextAlign.Center, style = look(14.0)) }
    }
}

/** Another username: once a week, and the old one stays yours for 30 days. */
@Composable
private fun RenameYou(tether: Tether, current: String, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var wanted by rememberSaveable { mutableStateOf(current) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val may = searchedUsername(wanted) == wanted
    fun change() {
        if (busy || !may || wanted == current) return
        busy = true
        error = null
        scope.launch {
            runCatching { tether.rename(wanted) }.onSuccess { onDone() }.onFailure { error = it.message ?: "Couldn't change your username." }
            busy = false
        }
    }
    Ask("Change Username", "Change", may && wanted != current, { if (!busy) onDone() }, ::change, busy = busy, types = true) {
        Field(
            wanted, { if (!busy) { wanted = it.trim().lowercase(); error = null } }, "New username", Modifier.focusedAtOnce(),
            problem = error, note = USERNAMES.takeIf { !may && wanted.length >= 3 },
            options = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done),
            actions = KeyboardActions(onDone = { change() }),
        )
        Text("Everyone you talk to will see the new one. Your old username stays reserved for you for 30 days, and you can change it once a week.")
    }
}

/** For good, so it takes typing your username. */
@Composable
private fun DeleteAccount(tether: Tether, username: String, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var typed by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    fun delete() {
        busy = true
        error = null
        scope.launch {
            runCatching { tether.deleteAccount(username) }.onFailure { error = it.message ?: "Couldn't delete it." }
            busy = false
        }
    }
    val may = typed.trim().lowercase() == username
    Ask("Delete your account?", "Delete", may, { if (!busy) onDone() }, ::delete, danger = true, busy = busy, types = true) {
        Text(
            "This can't be undone. Your account, its backup and the files you sent are deleted from the server, all your devices are " +
                "signed out, and everything in Tether on this phone is erased. People keep the messages you already sent them.",
        )
        Text("Type $username to go on.", color = Shade.ink)
        Field(
            typed, { if (!busy) { typed = it; error = null } }, "Your username", problem = error,
            options = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done),
        )
    }
}

/** The recovery key: set one up, replace it, or turn it off. */
@Composable
private fun RecoveryKey(tether: Tether, client: TetherClient) {
    val scope = rememberCoroutineScope()
    // Null while checking for the first time.
    var on by remember { mutableStateOf(tether.recoveryOn) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var key by remember { mutableStateOf<String?>(null) }
    var replacing by remember { mutableStateOf(false) }
    var turningOff by remember { mutableStateOf(false) }
    LaunchedEffect(client) {
        runCatching { client.recoveryEnabled() }.onSuccess { on = it }.onFailure { error = "Couldn't check whether it's on: ${it.message}" }
        snapshotFlow { on }.collect { tether.recoveryOn = it }
    }
    fun run(failure: String, work: suspend () -> Unit) {
        busy = true
        error = null
        scope.launch {
            runCatching { work() }.onFailure { error = "$failure: ${it.message}" }
            busy = false
        }
    }
    fun make() = run("Couldn't set up a recovery key") {
        key = client.setUpRecovery()
        // Nothing moves while the window for it is made.
        drawn()
        on = true
    }
    Bunch(
        "Recovery Key",
        when (on) {
            null -> "Checking…".takeIf { error == null }
            true -> "On. With your username and recovery key you can restore your account and conversations on a new device if you lose all of yours."
            false -> "Off. If you lose every device with Tether on it, your account and conversations are gone. A recovery key lets you restore them on a new device."
        },
        problem = error,
    ) {
        if (on == true) {
            RowButton("Make a New Recovery Key", Sign.KeyRound, enabled = !busy) { replacing = true }
            RowButton("Turn Off", Sign.X, colour = Shade.bad, enabled = !busy) { turningOff = true }
        } else {
            MainRow("Set Up Recovery Key", Sign.KeyRound, enabled = on != null && !busy) { make() }
        }
    }
    if (replacing) Ask("Make a new recovery key?", "New Key", true, { replacing = false }, { replacing = false; make() }) {
        Text("Your current recovery key stops working.")
    }
    if (turningOff) Ask("Turn off the recovery key?", "Turn Off", true, { turningOff = false }, {
        turningOff = false
        run("Couldn't turn it off") {
            client.turnOffRecovery()
            on = false
        }
    }, danger = true) {
        Text("If you then lose every device with Tether on it, your account and conversations can't be restored.")
    }
    key?.let { NewKey(it) { key = null } }
}

/** A new recovery key, shown once, until it's been saved. */
@Composable
private fun NewKey(key: String, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboard.current
    var copied by remember { mutableStateOf(false) }
    fun copy() = scope.launch {
        val clip = ClipData.newPlainText("Tether recovery key", key)
        // Keeps it out of the clipboard preview on Android 13 and later.
        clip.description.extras = PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
        clipboard.setClipEntry(ClipEntry(clip))
        copied = true
    }
    Panel("Your Recovery Key", onDone = {}, buttons = {
        QuietButton(if (copied) "Copied" else "Copy", Modifier.weight(1f), if (copied) Sign.Check else Sign.Copy) { copy() }
        MainButton("I've Saved It", Modifier.weight(1f), onClick = onDone)
    }) {
        Text(
            "Write it down, or keep it in a password manager: it's shown only this once. With it and your username, anyone can take over " +
                "your account, so keep it private.",
            color = Shade.dim,
        )
        SelectionContainer {
            Text(
                // Two lines of four groups, rather than wherever it happens to wrap.
                key.split("-").chunked(4).joinToString("\n") { it.joinToString("-") },
                Modifier.fillMaxWidth().background(Shade.ground, RoundedCornerShape(14.dp)).padding(horizontal = 12.dp, vertical = 18.dp),
                style = look(18.0, FontWeight.Bold).copy(fontFamily = FontFamily.Monospace, textAlign = TextAlign.Center),
                softWrap = false, autoSize = fits(10.0, 18.0),
            )
        }
    }
}

// Your devices.

/** One of your devices; any but this phone can be signed out. */
@Composable
private fun DeviceRow(client: TetherClient, device: Device, onRemoved: () -> Unit) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var removing by remember(device.id) { mutableStateOf(false) }
    var busy by remember(device.id) { mutableStateOf(false) }
    var error by remember(device.id) { mutableStateOf<String?>(null) }
    fun remove() {
        busy = true
        error = null
        scope.launch {
            runCatching { client.removeDevice(device.id) }
                .onSuccess { removing = false; onRemoved() }
                .onFailure { error = it.message ?: "Couldn't remove it." }
            busy = false
        }
    }
    val sign = when {
        device.platform == "ios" && device.name.startsWith("iPad") -> Sign.Tablet
        device.platform == "ios" || device.platform == "android" -> Sign.Smartphone
        else -> Sign.Laptop
    }
    Row(Modifier.semantics(mergeDescendants = true) {}.row(), verticalAlignment = Alignment.CenterVertically) {
        RowWords(device.name, sign, detail = if (device.current) "This phone" else lastUsed(context, device.lastUsed))
        if (!device.current) {
            QuietButton(
                "Remove", Modifier.padding(start = 10.dp).semantics { contentDescription = "Remove ${device.name}" },
                words = Shade.bad, small = true,
            ) { removing = true }
        }
    }
    if (removing) Ask("Remove ${device.name}?", "Remove", true, { if (!busy) removing = false }, ::remove, danger = true, busy = busy) {
        Text("It's signed out at once, and no messages or calls reach it any more. If you still have it, you can link it again.")
        error?.let { Text(it, color = Shade.bad) }
    }
}

/** Only this phone leaves the account, unless there would be no way back into it. */
@Composable
private fun SignOut(tether: Tether, client: TetherClient, alone: Boolean, onKey: () -> Unit) {
    val scope = rememberCoroutineScope()
    var asking by remember { mutableStateOf(false) }
    var needsKey by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    fun run(work: suspend () -> Unit) {
        busy = true
        error = null
        scope.launch {
            runCatching { work() }.onFailure { error = it.message ?: "Couldn't sign out." }
            busy = false
        }
    }
    Bunch(problem = error.takeIf { !asking }) {
        RowButton("Sign Out", Sign.LogOut, colour = Shade.bad, enabled = !busy) {
            if (alone) run { if (client.recoveryEnabled()) asking = true else needsKey = true } else asking = true
        }
    }
    if (asking) Ask("Sign out of this phone?", "Sign Out", true, { if (!busy) asking = false }, { run { tether.signOut() } }, danger = true, busy = busy) {
        Text(
            if (alone) {
                "Everything in Tether on this phone is erased. It's your only device: only your username and recovery key bring your " +
                    "account and chats back, so make sure you have the key."
            } else {
                "Everything in Tether on this phone is erased. Your account and chats stay on your other devices."
            },
        )
        error?.let { Text(it, color = Shade.bad) }
    }
    if (needsKey) Ask("Set up a recovery key first", "Set It Up", true, { needsKey = false }, { needsKey = false; onKey() }) {
        Text("This is your only device. Without a recovery key, signing out would lose your account and chats for good.")
    }
}

/** Another device of yours: the code it shows, typed here. */
@Composable
fun LinkDevicePage(tether: Tether, client: TetherClient, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var code by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var linked by rememberSaveable { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val whole = code.length == 12
    fun link() {
        if (busy || !whole) return
        busy = true
        error = null
        scope.launch {
            runCatching { client.approveLink(code) }.onSuccess { linked = true }.onFailure { error = it.message ?: "That didn't work." }
            busy = false
        }
    }
    Page(
        "Link a Device",
        onBack,
        foot = {
            if (linked) MainButton("Done", Modifier.fillMaxWidth(), onClick = onBack)
            else MainButton("Link", Modifier.fillMaxWidth(), enabled = whole, busy = busy, onClick = ::link)
        },
    ) { padding ->
        if (linked) return@Page Middle(padding) { Nothing("Linked", Sign.Check, "Your chats appear on it in a moment.") }
        Rows(padding) {
            Text(remember { client.howToLink(tether.serverUrl) }, style = look(15.0))
            Field(
                code, { typed -> if (!busy) { code = typed.filter { it in '0'..'9' }.take(12); error = null } }, "1234-5678-9012",
                Modifier.focusedAtOnce(), says = "Link code", problem = error,
                style = look(20.0).copy(fontFamily = FontFamily.Monospace, textAlign = TextAlign.Center),
                options = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Go),
                actions = KeyboardActions(onGo = { link() }), seen = InFours,
            )
            Note("Only do this for your own devices: they can read your messages.")
        }
    }
}

/** Digits as the other device shows them: in groups of four. */
internal object InFours : VisualTransformation {
    override fun filter(text: AnnotatedString) = TransformedText(
        AnnotatedString(text.text.chunked(4).joinToString("-")),
        object : OffsetMapping {
            override fun originalToTransformed(offset: Int) = offset + (offset - 1).coerceAtLeast(0) / 4
            override fun transformedToOriginal(offset: Int) = offset - offset / 5
        },
    )
}

// How it looks, and what it tells you.

/** How Tether looks. The size of its words is the phone's. */
@Composable
private fun HowItLooks() = Bunch(
    note = listOfNotNull(
        "Animations are off in your phone's settings, so nothing moves.".takeIf { Looks.calm },
        "Words are as large as you've set them in your phone's settings.",
    ).joinToString(" "),
) {
    RowSwitch("The Line Through Chats", Looks.strung, detail = "It joins the pictures of whoever wrote") { Looks.strung = it }
    RowSwitch(
        "Movement", Looks.moving && !Looks.calm, detail = "The line swings when somebody talks or pulls at it", enabled = !Looks.calm,
    ) { Looks.moving = it }
}

/** What this phone notifies about, and how much its notifications give away. */
@Composable
private fun WhatItTells(tether: Tether, client: TetherClient) {
    val context = LocalContext.current
    var settings by remember(client) { mutableStateOf(client.notificationSettings()) }
    var error by remember { mutableStateOf<String?>(null) }
    var allowed by remember { mutableStateOf(true) }
    LifecycleResumeEffect(Unit) {
        allowed = NotificationManagerCompat.from(context).areNotificationsEnabled()
        onPauseOrDispose {}
    }
    fun change(new: NotificationSettings) {
        if (new == settings) return
        runCatching { client.setNotificationSettings(new) }.onSuccess {
            error = null
            // Those up now were made by the old ones.
            if (new.content != settings.content) tether.notifications.forget()
            settings = new
        }.onFailure { error = it.message ?: "That didn't work." }
    }
    fun phones() = runCatching {
        context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
    }
    if (!allowed) Bunch {
        Row(Modifier.row(), verticalAlignment = Alignment.CenterVertically) {
            RowWords(
                "Notifications are off", Sign.BellOff,
                detail = "Android doesn't let Tether notify you, so you won't hear about messages or calls.",
            )
        }
        MainRow("Turn On in Settings") { phones() }
    }
    Bunch("Show", "Calls always show who's calling.") {
        for ((content, name, detail) in SHOWN) Choice(name, settings.content == content, detail) { change(settings.copy(content = content)) }
    }
    Bunch("Also Tell Me About", problem = error) {
        RowSwitch("Reactions", settings.reactions, detail = "When someone reacts to a message of yours") { change(settings.copy(reactions = it)) }
        RowSwitch("Mentions in Muted Groups", settings.mentions, detail = "When someone replies to you or writes your @name") {
            change(settings.copy(mentions = it))
        }
    }
    if (allowed) Bunch {
        RowButton("Sound and Vibration", Sign.BellRing, "In Android's settings, also for single chats", leaves = true) { phones() }
    }
}

private val SHOWN = listOf(
    Triple(NotificationContent.EVERYTHING, "Name and Message", null),
    Triple(NotificationContent.SENDER, "Name Only", "Who it's from, but not what it says"),
    Triple(NotificationContent.NOTHING, "Neither", "Only that there's a new message"),
)

/** Whose work is in here, and on what terms. */
@Composable
fun CreditsPage(onBack: () -> Unit) = Page("Credits", onBack) { padding ->
    Rows(padding) {
        Terms("Bricolage Grotesque, the typeface", R.raw.ofl)
        Terms("Lucide, the small signs", R.raw.license_lucide)
        Terms("Emojibase, the names of the emojis", R.raw.license_emojibase)
    }
}

@Composable
private fun Terms(title: String, @RawRes words: Int) {
    val resources = LocalResources.current
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(9.dp)) {
        Heading(title)
        Text(
            remember(words) { unbroken(resources.openRawResource(words).bufferedReader().use { it.readText() }) },
            Modifier.padding(horizontal = 2.dp), Shade.dim, style = look(12.5),
        )
    }
}

/** Without the line breaks that only fit a wide page, and the lines drawn with dashes. */
internal fun unbroken(text: String): String {
    val whole = StringBuilder()
    for (line in text.lines()) {
        if (line.isNotEmpty() && line.all { it == '-' }) continue
        val before = whole.length - whole.lastIndexOf("\n") - 1
        // A short line ends there on purpose.
        whole.append(if (line.isEmpty() || before < 55) "\n" else " ").append(line)
    }
    return whole.trim().toString()
}
