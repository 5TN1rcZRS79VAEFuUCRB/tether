package xyz.t3500000.tether.ui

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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Conversation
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
                        ConversationRow(conversation) { onOpen(conversation.id) }
                    }
                }
            }
        }
    }
    when (dialog) {
        "new" -> NewChat(client, onDone = { id -> dialog = null; id?.let(onOpen) })
        "link" -> LinkDevice(client, onDone = { dialog = null })
        "account" -> AlertDialog(
            onDismissRequest = { dialog = null },
            confirmButton = { TextButton({ dialog = null }) { Text("Close") } },
            title = { Text(client.account().username) },
            text = { Text("Signed in on ${tether.serverUrl.removePrefix("https://")}.") },
        )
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
private fun ConversationRow(conversation: Conversation, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(conversation.title, 48.dp)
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

/** A coloured circle with an initial; the colour comes from the name. */
@Composable
fun Avatar(name: String, size: Dp) {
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
                Text("On the new device, choose “I already have one”, then paste its code here.")
                OutlinedTextField(
                    value = code,
                    onValueChange = { code = it.trim() },
                    label = { Text("Link code") },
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
