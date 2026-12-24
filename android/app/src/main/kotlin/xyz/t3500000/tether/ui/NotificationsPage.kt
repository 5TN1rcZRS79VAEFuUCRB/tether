package xyz.t3500000.tether.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import xyz.t3500000.tether.Notifications
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.NotificationContent
import xyz.t3500000.tether.core.NotificationSettings
import xyz.t3500000.tether.core.TetherClient

private const val HOUR = 3_600_000L

/** How long to mute a chat for. [onChosen] gets when it ends, or null for never. */
@Composable
fun MuteFor(onDone: () -> Unit, onChosen: (until: Long?) -> Unit) {
    AlertDialog(
        onDismissRequest = onDone,
        title = { Text("Mute for") },
        text = {
            Column {
                listOf("1 hour" to HOUR, "8 hours" to 8 * HOUR, "1 week" to 7 * 24 * HOUR, "Until I turn it back on" to null).forEach { (name, time) ->
                    Text(
                        name,
                        Modifier.fillMaxWidth()
                            .clickable(role = Role.Button) { onDone(); onChosen(time?.let { System.currentTimeMillis() + it }) }
                            .padding(vertical = 14.dp),
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
            }
        },
        confirmButton = { TextButton(onDone) { Text("Cancel") } },
    )
}

/** Under a muted chat: for how long. */
fun mutedNote(context: Context, conversation: Conversation): String {
    val until = conversation.mutedUntil ?: return "Its messages don't notify you on this phone."
    val day = dayName(context, until)
    return "Muted until " + if (day == "Today") clockTime(until) else "$day, ${clockTime(until)}"
}

/** Android's own page for one chat: its sound, whether it pops up, and its priority. */
@SuppressLint("InlinedApi")
fun openChatSettings(context: Context, conversationId: String) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
                .putExtra(Settings.EXTRA_CHANNEL_ID, Notifications.MESSAGES)
                .putExtra(Settings.EXTRA_CONVERSATION_ID, conversationId),
        )
    }
}

/** What this phone notifies about, and how much its notifications give away. */
@Composable
fun NotificationsPage(tether: Tether, client: TetherClient, onBack: () -> Unit) {
    val context = LocalContext.current
    var settings by remember(client) { mutableStateOf(client.notificationSettings()) }
    var allowed by remember { mutableStateOf(true) }
    LifecycleResumeEffect(Unit) {
        allowed = NotificationManagerCompat.from(context).areNotificationsEnabled()
        onPauseOrDispose {}
    }
    fun change(new: NotificationSettings) {
        if (new == settings) return
        // Those up now were made by the old ones.
        if (new.content != settings.content) tether.notifications.forget()
        runCatching { client.setNotificationSettings(new) }
        settings = new
    }
    fun system() = runCatching {
        context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
    }
    Page("Notifications", onBack) { padding ->
        Column(Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            if (!allowed) {
                Surface(
                    Modifier.fillMaxWidth().padding(16.dp),
                    shape = MaterialTheme.shapes.large,
                    color = MaterialTheme.colorScheme.secondaryContainer,
                ) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Android doesn't let Tether notify you, so you won't hear about messages or calls.")
                        Button({ system() }) { Text("Turn On") }
                    }
                }
            }
            SheetHeading("What they show")
            listOf(
                Triple(NotificationContent.EVERYTHING, "Name and message", null),
                Triple(NotificationContent.SENDER, "Name only", "Who it's from, but not what it says"),
                Triple(NotificationContent.NOTHING, "Neither", "Only that there's a new message"),
            ).forEach { (content, name, detail) ->
                Row(
                    Modifier.fillMaxWidth()
                        .selectable(settings.content == content, role = Role.RadioButton) { change(settings.copy(content = content)) }
                        .padding(horizontal = 24.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    RadioButton(settings.content == content, null)
                    Named(name, detail)
                }
            }
            Text(
                "Calls always show who's calling.",
                Modifier.padding(horizontal = 24.dp, vertical = 4.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            SheetHeading("What they're about")
            Switched("Reactions", "When someone reacts to a message of yours", settings.reactions) { change(settings.copy(reactions = it)) }
            Switched("Mentions in muted groups", "When someone answers you or writes your @username", settings.mentions) {
                change(settings.copy(mentions = it))
            }
            SheetHeading("Sound")
            SheetRow("Sound and Vibration", Icons.Outlined.MusicNote, detail = "In Android's settings, also for single chats") { system() }
        }
    }
}

@Composable
private fun Switched(name: String, detail: String, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onChange).padding(horizontal = 24.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Named(name, detail, Modifier.weight(1f))
        Switch(on, null)
    }
}

@Composable
private fun Named(name: String, detail: String?, modifier: Modifier = Modifier) {
    Column(modifier) {
        Text(name, style = MaterialTheme.typography.bodyLarge)
        detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
    }
}
