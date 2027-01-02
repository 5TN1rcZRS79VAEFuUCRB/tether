package xyz.t3500000.tether.ui

import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.fewEmoji

/**
 * What a chat opens with. It's read before the chat's page comes in, so that
 * everything is there from the first moment on: read only then, a chat came
 * in empty and filled up on the way.
 */
internal class Opening(
    val conversation: Conversation,
    /** The newest ones, back to where it opens. The newest comes first. */
    val messages: List<Message>,
    /** How many were asked for. With fewer than that, there's nothing before them. */
    val asked: UInt,
    /** The first one that hadn't been read: there's a line over it. */
    val newFrom: String?,
    /** The message it's opened for, if it's for one. */
    wanted: String? = null,
    val typing: List<String> = emptyList(),
    /** What's written there already is an answer to this. */
    val answered: Message? = null,
) {
    val rows = shownMessages(messages, newFrom, all = messages.size < asked.toInt())
    private val left = messages.indexOfFirst { it.id == newFrom }
    private val sought = if (wanted == null) -1 else rows.showing(wanted, messages)

    /** It opens at one that's looked for, and not where you left off. */
    val found = sought >= 0

    /** The row it opens at. Where you left off, with what's new under it; that's nothing with only one. */
    val at = if (found) sought else if (left > 0 && wanted == null) rows.showing(messages[left].id, messages).coerceAtLeast(0) else 0

    /** The newest one that had been seen. */
    val lastSeen = messages.getOrNull(left + 1)?.id

    /** What shows at once, or nearly. */
    private val near get() = rows.subList((at - 7).coerceAtLeast(0), (at + 9).coerceAtMost(rows.size)).flatMap { it.all }

    /** The pictures of that, */
    val pictures get() = near.mapNotNull { (it.body as? MessageBody.Attachment)?.attachment?.takeIf(Attachment::viewable) }

    /** and the emojis that somebody made: by their ids, how large they are there, in sp. */
    val emojis: Map<String, Float>
        get() {
            val sides = HashMap<String, Float>()
            for (message in near) {
                val large = (message.body as? MessageBody.Text)?.let { it.emojis.isNotEmpty() && fewEmoji(it.text, it.emojis) } == true
                listOf(message).made().forEach { sides.merge(it.id, AMONG_WORDS * if (large) LARGE else SAID, ::maxOf) }
            }
            return sides
        }

    companion object {
        /** A few screens of them. The rest comes once the page is there. */
        const val FEW = 40u

        /** So many have to be over the one it opens at, or it would move once they are. */
        private const val OVER = 20u

        /** At most this many are loaded to show where you left off. */
        private const val MOST_UNREAD = 2000u

        /** From where you left off, unless that's very far, and with the one that's wanted. */
        fun howMany(unread: UInt, wanted: UInt): UInt {
            var many = FEW
            if (unread + OVER > many && unread <= MOST_UNREAD) many = unread + 50u
            if (wanted + OVER > many) many = wanted + 50u
            return many
        }

        /** Never on the main thread: it may have to wait while messages are being taken in. */
        fun read(client: TetherClient, id: String, wanted: String?, answered: String?): Opening {
            val left = client.firstUnread(id)
            val asked = howMany(left?.let { client.depth(id, it) } ?: 0u, wanted?.let { client.depth(id, it) } ?: 0u)
            val conversation = client.conversation(id)
            val messages = client.messages(conversation.id, null, asked).asReversed()
            val answers = answered?.let { runCatching { client.message(id, it) }.getOrNull() }?.takeUnless { it.body is MessageBody.Deleted }
            return Opening(conversation, messages, asked, left, wanted, client.typing(conversation.id), answers)
        }
    }
}

/** Reads what a chat opens with, and keeps it until its page takes it. */
internal class Openings(private val tether: Tether, private val client: TetherClient, private val density: Density) {
    private var chat: String? = null
    private var reading: Deferred<Opening?>? = null
    private var ready: Opening? = null

    private fun begin(id: String, wanted: String?): Deferred<Opening?> {
        chat = id
        val answered = tether.drafts.value[id]?.replyTo
        return tether.finishing {
            withContext(Dispatchers.IO) { runCatching { Opening.read(client, id, wanted, answered) }.getOrNull() }?.also { opening ->
                tether.pictures.look(client, opening.messages.mapTo(HashSet()) { it.senderUserId })
                tether.emojis.look(with(density) { opening.emojis.mapValues { (_, side) -> side.sp.roundToPx() } })
            }
        }.also { reading = it }
    }

    /** It opens after a while at the latest, whatever isn't there yet. */
    suspend fun read(id: String, wanted: String?) {
        ready = null
        val reading = begin(id, wanted)
        withTimeoutOrNull(LONGEST) {
            ready = reading.await()
            ready?.let { makeReady(tether, client, it.pictures) }
        }
    }

    /** That one could open at once. */
    fun has(id: String) = ready?.conversation?.id == id

    /** What that chat opens with, if it was there in time. */
    fun take(id: String): Opening? = ready?.takeIf { it.conversation.id == id && chat == id }.also { ready = null }

    /** The same, however long it takes. */
    suspend fun wait(id: String, wanted: String?): Opening? {
        val opening = (reading?.takeIf { chat == id } ?: begin(id, wanted)).await()
        reading = null
        return opening
    }

    private companion object {
        const val LONGEST = 150L
    }
}
