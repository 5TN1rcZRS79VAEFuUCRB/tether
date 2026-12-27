package xyz.t3500000.tether.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.runtime.Composable
import xyz.t3500000.tether.Notifications
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.RowButton
import xyz.t3500000.tether.look.Sheet

private const val HOUR = 3_600_000L

/** How long to mute a chat for. [onChosen] gets when it ends, or null for never. */
@Composable
fun MuteFor(onDone: () -> Unit, onChosen: (until: Long?) -> Unit) = Sheet(onDone) { close ->
    Bunch("Mute for", "Muted chats don't notify you on this phone. Calls still ring.") {
        listOf("1 hour" to HOUR, "8 hours" to 8 * HOUR, "1 week" to 7 * 24 * HOUR, "Until I turn it back on" to null).forEach { (name, time) ->
            RowButton(name) { close { onChosen(time?.let { System.currentTimeMillis() + it }) } }
        }
    }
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
