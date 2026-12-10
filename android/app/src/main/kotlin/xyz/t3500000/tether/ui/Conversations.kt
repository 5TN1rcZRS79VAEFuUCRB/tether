package xyz.t3500000.tether.ui

import android.content.ClipData
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Release
import xyz.t3500000.tether.core.TetherClient

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Conversations(tether: Tether, client: TetherClient, onOpen: (String) -> Unit) {
    var conversations by remember { mutableStateOf<List<Conversation>>(emptyList()) }
    var dialog by remember { mutableStateOf<String?>(null) }
    var menu by remember { mutableStateOf(false) }
    var update by remember { mutableStateOf<Release?>(null) }
    val context = LocalContext.current
    LaunchedEffect(client) {
        // Asked of the Tether server, which watches the releases; the phone
        // never contacts GitHub just to check.
        val version = context.packageManager.getPackageInfo(context.packageName, 0).versionName ?: return@LaunchedEffect
        update = runCatching { client.newerRelease(version) }.getOrNull()
    }
    LaunchedEffect(client) {
        suspend fun reload() {
            conversations = withContext(Dispatchers.IO) { runCatching { client.conversations() }.getOrDefault(conversations) }
        }
        reload()
        tether.events.collect { reload() }
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Tether") },
                actions = {
                    IconButton({ menu = true }) { Icon(Icons.Default.MoreVert, "Menu") }
                    DropdownMenu(menu, { menu = false }) {
                        DropdownMenuItem({ Text("Link a Device") }, { menu = false; dialog = "link" })
                        DropdownMenuItem({ Text("Account") }, { menu = false; dialog = "account" })
                    }
                },
            )
        },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = { dialog = "new" },
                icon = { Icon(Icons.Default.Add, null) },
                text = { Text("New Chat") },
            )
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            update?.let { release -> UpdateBanner(release) { update = null } }
            if (conversations.isEmpty()) {
                Box(Modifier.fillMaxWidth().weight(1f).padding(32.dp), contentAlignment = Alignment.Center) {
                    Text("No conversations yet. Start one with New Chat.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            } else {
                LazyColumn(Modifier.fillMaxWidth().weight(1f)) {
                    items(conversations, key = { it.id }) { conversation ->
                        val picture = rememberPicture(tether, pictureId(conversation))
                        ConversationRow(conversation, picture) { onOpen(conversation.id) }
                    }
                }
            }
        }
    }
    when (dialog) {
        "new" -> NewChat(client, onDone = { id -> dialog = null; id?.let(onOpen) })
        "link" -> LinkDevice(client, onDone = { dialog = null })
        "account" -> AccountDialog(tether, client, onDone = { dialog = null })
    }
}

/** A newer Tether is out: download the APK (or open its page). */
@Composable
private fun UpdateBanner(release: Release, onDone: () -> Unit) {
    val uris = LocalUriHandler.current
    Row(
        Modifier.fillMaxWidth()
            .background(MaterialTheme.colorScheme.secondaryContainer)
            .padding(start = 16.dp, end = 8.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "Tether ${release.version} is out.",
            Modifier.weight(1f),
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
        TextButton({ uris.openUri(release.androidUrl ?: release.pageUrl); onDone() }) { Text("Download") }
    }
}

@Composable
private fun ConversationRow(conversation: Conversation, picture: ImageBitmap?, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(conversation.title, 48.dp, picture)
        Column(Modifier.weight(1f).padding(start = 16.dp)) {
            Text(
                conversation.title,
                style = MaterialTheme.typography.titleMedium,
                fontWeight = if (conversation.unread > 0u) FontWeight.Bold else FontWeight.Normal,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val subtitle = when (conversation.state) {
                ConversationState.REQUEST -> "Wants to message you"
                ConversationState.LEFT -> "You left"
                ConversationState.ACTIVE -> conversation.lastMessage ?: ""
            }
            if (subtitle.isNotEmpty()) {
                Text(
                    subtitle,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (conversation.unread > 0u) {
            Box(
                Modifier.padding(start = 8.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primary)
                    .padding(horizontal = 8.dp, vertical = 2.dp),
            ) {
                Text(
                    conversation.unread.toString(),
                    color = MaterialTheme.colorScheme.onPrimary,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
    }
}

/** Your name and picture (which you can change here). */
@Composable
private fun AccountDialog(tether: Tether, client: TetherClient, onDone: () -> Unit) {
    var me by remember(client) { mutableStateOf(client.account()) }
    var renaming by remember { mutableStateOf<String?>(null) }
    val picture = rememberPicture(tether, me.userId)
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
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
    AlertDialog(
        onDismissRequest = { if (!busy) onDone() },
        confirmButton = { TextButton(onDone, enabled = !busy) { Text("Close") } },
        text = {
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Avatar(me.username, 112.dp, picture)
                val wanted = renaming
                if (wanted == null) {
                    Text("@${me.username}", style = MaterialTheme.typography.titleLarge)
                    TextButton({ renaming = me.username; error = null }, enabled = !busy) { Text("Change Username") }
                } else {
                    OutlinedTextField(
                        value = wanted,
                        onValueChange = { renaming = it.trim().lowercase() },
                        label = { Text("New username") },
                        singleLine = true,
                        enabled = !busy,
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
                    )
                    Text(
                        "Everyone you talk to will see the new one. Your old username stays reserved for you for 30 days, and you can change it once a week.",
                        style = MaterialTheme.typography.bodySmall,
                        textAlign = TextAlign.Center,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton({ renaming = null; error = null }, enabled = !busy) { Text("Cancel") }
                        Button(
                            {
                                busy = true
                                error = null
                                scope.launch {
                                    runCatching { client.changeUsername(wanted) }
                                        .onSuccess { me = client.account(); renaming = null }
                                        .onFailure { error = it.message ?: "Couldn't change your username." }
                                    busy = false
                                }
                            },
                            enabled = !busy && wanted.length >= 3,
                        ) { Text("Change") }
                    }
                }
                Button(
                    { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
                    enabled = !busy,
                ) { Text("Choose Picture") }
                if (picture != null) {
                    OutlinedButton({ apply(null) }, enabled = !busy) { Text("Remove Picture") }
                }
                Text(
                    "Only the people you talk to can see your picture: it's end-to-end encrypted.",
                    style = MaterialTheme.typography.bodySmall,
                    textAlign = TextAlign.Center,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                RecoverySection(client, enabled = !busy)
                Text(
                    "Signed in on ${tether.serverUrl.removePrefix("https://")}.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center) }
            }
        },
    )
}

/** The recovery key: set one up, replace it, or turn it off. */
@Composable
private fun RecoverySection(client: TetherClient, enabled: Boolean) {
    val scope = rememberCoroutineScope()
    // null while checking.
    var on by remember { mutableStateOf<Boolean?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var key by remember { mutableStateOf<String?>(null) }
    var asking by remember { mutableStateOf<String?>(null) }
    var unchecked by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(client) {
        runCatching { client.recoveryEnabled() }
            .onSuccess { on = it }
            .onFailure { unchecked = "Couldn't check whether it's on: ${it.message}" }
    }
    fun makeKey() {
        busy = true
        error = null
        scope.launch {
            runCatching { client.setUpRecovery() }
                .onSuccess { key = it; on = true }
                .onFailure { error = "Couldn't set up a recovery key: ${it.message}" }
            busy = false
        }
    }
    fun turnOff() {
        busy = true
        error = null
        scope.launch {
            runCatching { client.turnOffRecovery() }
                .onSuccess { on = false }
                .onFailure { error = "Couldn't turn it off: ${it.message}" }
            busy = false
        }
    }
    Text("Recovery Key", Modifier.padding(top = 8.dp), style = MaterialTheme.typography.titleSmall)
    Text(
        when (on) {
            null -> unchecked ?: "Checking…"
            true -> "On. With your username and recovery key you can restore your account and conversations on a new device if you lose all of yours."
            false -> "Off. If you lose every device with Tether on it, your account and conversations are gone. A recovery key lets you restore them on a new device."
        },
        style = MaterialTheme.typography.bodySmall,
        textAlign = TextAlign.Center,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    val ready = on != null && enabled && !busy
    if (on == true) {
        OutlinedButton({ asking = "replace" }, enabled = ready) { Text("Make a New Recovery Key") }
        TextButton({ asking = "off" }, enabled = ready) { Text("Turn Off") }
    } else {
        Button(::makeKey, enabled = ready) { Text("Set Up Recovery Key") }
    }
    error?.let { Text(it, color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center) }
    when (asking) {
        "replace" -> AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text("Make a New Recovery Key?") },
            text = { Text("Your current recovery key stops working.") },
            confirmButton = { TextButton({ asking = null; makeKey() }) { Text("Make New Key") } },
            dismissButton = { TextButton({ asking = null }) { Text("Cancel") } },
        )
        "off" -> AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text("Turn Off the Recovery Key?") },
            text = { Text("If you then lose every device with Tether on it, your account and conversations can't be restored.") },
            confirmButton = { TextButton({ asking = null; turnOff() }) { Text("Turn Off") } },
            dismissButton = { TextButton({ asking = null }) { Text("Cancel") } },
        )
    }
    key?.let { shown -> RecoveryKeyDialog(shown) { key = null } }
}

/** A new recovery key, shown once, until it's been saved. */
@Composable
private fun RecoveryKeyDialog(key: String, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboard.current
    var copied by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = {},
        title = { Text("Your Recovery Key") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    "Write it down, or keep it in a password manager: it's shown only this once. With it and your username, anyone can take over your account, so keep it private.",
                )
                Surface(
                    Modifier.fillMaxWidth().semantics { contentDescription = "Recovery key" },
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    shape = MaterialTheme.shapes.medium,
                ) {
                    SelectionContainer {
                        Text(
                            // Two lines of four groups, rather than wherever it happens to wrap.
                            key.split("-").chunked(4).joinToString("\n") { it.joinToString("-") },
                            Modifier.fillMaxWidth().padding(16.dp),
                            fontFamily = FontFamily.Monospace,
                            style = MaterialTheme.typography.titleMedium,
                            textAlign = TextAlign.Center,
                        )
                    }
                }
                TextButton({
                    scope.launch {
                        val clip = ClipData.newPlainText("Tether recovery key", key)
                        // Keeps it out of the clipboard preview on Android 13 and later.
                        clip.description.extras = PersistableBundle().apply {
                            putBoolean("android.content.extra.IS_SENSITIVE", true)
                        }
                        clipboard.setClipEntry(ClipEntry(clip))
                        copied = true
                    }
                }) { Text(if (copied) "Copied" else "Copy") }
            }
        },
        confirmButton = { TextButton(onDone) { Text("I've Saved It") } },
    )
}

/** Whose picture a conversation shows: the group's own, or the other person's in a DM. */
fun pictureId(conversation: Conversation): String? =
    if (conversation.kind == ConversationKind.GROUP) conversation.id else conversation.members.firstOrNull()?.userId

/** The middle square of a picture, upright and at most 256 pixels across: JPEG, or PNG if it's see-through. */
fun squarePicture(context: Context, uri: Uri): Pair<ByteArray, String> {
    val decoded = if (Build.VERSION.SDK_INT >= 28) {
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val side = minOf(info.size.width, info.size.height)
            if (side > 1024) decoder.setTargetSampleSize(side / 1024)
        }
    } else {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        context.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it, null, bounds) }
        val options = BitmapFactory.Options().apply {
            inSampleSize = (minOf(bounds.outWidth, bounds.outHeight) / 1024).coerceAtLeast(1)
        }
        context.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it, null, options) }
            ?: error("not a picture")
    }
    val side = minOf(decoded.width, decoded.height)
    val square = Bitmap.createBitmap(decoded, (decoded.width - side) / 2, (decoded.height - side) / 2, side, side)
    val target = minOf(side, 256)
    val scaled = Bitmap.createScaledBitmap(square, target, target, true)
    val png = scaled.hasAlpha()
    val bytes = ByteArrayOutputStream().use { out ->
        scaled.compress(if (png) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG, 90, out)
        out.toByteArray()
    }
    return bytes to (if (png) "image/png" else "image/jpeg")
}

/** Someone's profile picture (or a group's, by its id), once this phone has it; redrawn when it changes. */
@Composable
fun rememberPicture(tether: Tether, userId: String?): ImageBitmap? {
    val version by tether.pictures.version.collectAsStateWithLifecycle()
    return remember(userId, version) { userId?.let(tether.pictures::get) }
}

/** Their picture, or a coloured circle with an initial (the colour comes from the name). */
@Composable
fun Avatar(name: String, size: Dp, picture: ImageBitmap? = null) {
    if (picture != null) {
        Image(picture, null, Modifier.size(size).clip(CircleShape), contentScale = ContentScale.Crop)
        return
    }
    val palette = listOf(0xFF2B6CB0, 0xFF9B2C2C, 0xFF2F855A, 0xFFB7791F, 0xFF6B46C1, 0xFFB83280, 0xFF2C7A7B)
    val color = Color(palette[Math.floorMod(name.hashCode(), palette.size)])
    Box(Modifier.size(size).clip(CircleShape).background(color), contentAlignment = Alignment.Center) {
        Text(
            name.firstOrNull()?.uppercase() ?: "?",
            color = Color.White,
            style = if (size > 40.dp) MaterialTheme.typography.titleLarge else MaterialTheme.typography.labelLarge,
        )
    }
}

@Composable
private fun NewChat(client: TetherClient, onDone: (String?) -> Unit) {
    val scope = rememberCoroutineScope()
    var username by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = { if (!busy) onDone(null) },
        title = { Text("New Chat") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = username,
                    onValueChange = { username = it.trim().lowercase() },
                    label = { Text("Their username") },
                    singleLine = true,
                    isError = error != null,
                    supportingText = error?.let { { Text(it) } },
                    enabled = !busy,
                )
            }
        },
        confirmButton = {
            TextButton(
                onClick = {
                    busy = true
                    error = null
                    scope.launch {
                        try {
                            onDone(client.startDm(username))
                        } catch (failure: Exception) {
                            error = failure.message
                            busy = false
                        }
                    }
                },
                enabled = !busy && username.isNotBlank(),
            ) { Text("Start") }
        },
        dismissButton = { TextButton({ onDone(null) }, enabled = !busy) { Text("Cancel") } },
    )
}

@Composable
private fun LinkDevice(client: TetherClient, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = { if (!busy) onDone() },
        title = { Text("Link a Device") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("On the new device, choose “I already have one”, then type the 12-digit code it shows.")
                OutlinedTextField(
                    value = code,
                    onValueChange = { code = it.trim() },
                    label = { Text("Link code") },
                    placeholder = { Text("1234-5678-9012") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    isError = error != null,
                    supportingText = error?.let { { Text(it) } },
                    enabled = !busy,
                )
            }
        },
        confirmButton = {
            TextButton(
                onClick = {
                    busy = true
                    error = null
                    scope.launch {
                        try {
                            client.approveLink(code)
                            onDone()
                        } catch (failure: Exception) {
                            error = failure.message
                            busy = false
                        }
                    }
                },
                enabled = !busy && code.isNotBlank(),
            ) { Text("Link") }
        },
        dismissButton = { TextButton({ onDone() }, enabled = !busy) { Text("Cancel") } },
    )
}
