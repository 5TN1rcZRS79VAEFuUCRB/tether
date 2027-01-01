package xyz.t3500000.tether.ui

import java.time.Instant
import java.time.ZoneId
import java.util.UUID
import xyz.t3500000.tether.core.Account
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.CustomEmoji
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.MessageStatus
import xyz.t3500000.tether.core.Quote
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Strand
import xyz.t3500000.tether.look.Tie
import xyz.t3500000.tether.look.Turns
import xyz.t3500000.tether.look.Ways
import xyz.t3500000.tether.look.way

/** What one row of a chat shows. */
internal data class ShownMessage(
    val message: Message,
    /** Everything sent together with it, in its order, when this row shows them all. */
    val album: List<Message>? = null,
    /** How many deleted in a row it stands for, when it was. */
    val deleted: Int = 1,
    /** The first of its day, */
    val day: Boolean = false,
    /** and the first you hadn't read: either stands over it. */
    val new: Boolean = false,
    /** Who it's from stands over it: not again for the next ones. */
    val heading: Boolean = true,
    /** How the line beside it goes on to the next one. */
    val tie: Tie = Tie(),
) {
    val id get() = message.id
    val all get() = album ?: listOf(message)

    /** Whoever has seen this one has seen all that's shown with it. */
    val latest get() = all.maxBy { it.receivedAt }

    /** There's a mark on the line over it. */
    val marked get() = day || new

    /** It has something of its own on the line: a picture, or a sign. */
    val first get() = heading || message.happened

    /**
     * How far the middle of that is under the row's upper edge, not counting
     * the mark over it. With nothing, in the middle of a few from the same
     * person: 0.
     */
    val beadAt get() = if (heading) Strand.FACE_AT else if (message.happened) Strand.SIGN_AT else 0f

    /** Half of how high it is. */
    val beadHalf
        get() = when {
            heading -> Strand.FACE / 2
            message.body is MessageBody.Notice -> 4.5f
            message.happened -> Strand.SIGN / 2
            else -> 0f
        }

    /** How the line goes on from the mark over it. */
    val marks get() = Tie(below = beadAt, half = beadHalf)

    /** What colours it goes through from here: this one's, those of whoever is next, and between two signs of the same person's another one's, too. */
    fun turns(hue: Hue, next: Hue, other: Hue, ways: Ways = ::way): Turns =
        if (message.happened && next === hue && !tie.ends) Turns.between(other, hue, back = !tie.right, ways) else Turns.beside(tie, hue, next, ways)
}

/** Nobody said it. */
internal val Message.happened get() = body is MessageBody.Notice || body is MessageBody.Call

/** What a message is known by, before it's stored. */
internal fun newId() = UUID.randomUUID().toString().replace("-", "")

/** Your own, as it'll be there once it's stored, with those of your [emojis] that are in it. */
internal fun saying(
    text: String, chat: String, you: Account, last: Message?, answered: Message?, emojis: List<CustomEmoji> = emptyList(),
    now: Long = System.currentTimeMillis(),
) = Message(
    id = newId(), conversationId = chat, senderUserId = you.userId, senderUsername = you.username,
    outgoing = true, sentAt = now, receivedAt = maxOf(now, (last?.receivedAt ?: 0) + 1), body = MessageBody.Text(text, answered?.id, emojis),
    preview = text, status = MessageStatus.SENDING, edited = false, reactions = emptyList(), seenBy = 0u, readers = emptyList(),
    reply = answered?.let {
        val picture = (it.body as? MessageBody.Attachment)?.attachment?.takeIf { file -> file.mime.startsWith("image/") }
        Quote(it.id, if (it.outgoing) "You" else it.senderUsername, it.preview, picture)
    },
    link = null, uploaded = null,
)

/** What you've said, but isn't stored yet, is there all the same. All with the newest first. */
internal fun List<Message>.under(coming: List<Message>): List<Message> {
    val missing = coming.filter { one -> none { it.id == one.id } }
    return if (missing.isEmpty()) this else missing + this
}

/** More than so many lines are laid out anew, but don't move. */
internal fun isHigh(text: String): Boolean = text.lineSequence().sumOf { 1 + it.length / 45 } > 30

/** The rows for these messages, both with the newest first. `all`: there's nothing before them. */
internal fun shownMessages(messages: List<Message>, newFrom: String?, all: Boolean): List<ShownMessage> {
    val albums = albumsOf(messages)
    val gone = deletedRuns(messages, newFrom)
    val rows = ArrayList<ShownMessage>(messages.size)
    var previous: Message? = null
    for (message in messages.asReversed()) {
        val before = previous
        previous = message
        val album = albums[message.id]
        // The rest of an album shows with its first. And of several deleted in a row, one says so for all.
        if (album?.isEmpty() == true || gone[message.id] == 0) continue
        val new = newFrom != null && (message.id == newFrom || album?.any { it.id == newFrom } == true)
        rows += ShownMessage(
            message, album, gone[message.id] ?: 1,
            // Over the oldest one only once there's nothing before it to load.
            day = if (before == null) all else dayOf(before) != dayOf(message),
            new = new,
            heading = !message.happened && (new || before == null || !message.continues(before)),
        )
    }
    // From each to the next, on one side and then on the other, and in a few in a row there and back.
    var right = false
    var back = false
    for (at in rows.indices) {
        val row = rows[at]
        if (row.first) right = !right
        back = !row.first && !back
        val next = rows.getOrNull(at + 1)
        rows[at] = row.copy(
            tie = if (next == null) Tie(row.first, right = right, below = Strand.END, ends = true, back = back)
            else Tie(
                row.first, next.first, right, if (next.marked) Strand.DAY_AT else next.beadAt,
                if (next.marked) Strand.DAY_HALF else next.beadHalf, next.message.senderUsername.takeIf { !next.message.outgoing }, back = back,
            ),
        )
    }
    return rows.asReversed()
}

/**
 * What's the same as before is the very same thing, and the whole list if all
 * of it is: whatever is handed that isn't drawn again.
 */
internal fun <T : Any> List<T>.keeping(before: List<T>, id: (T) -> Any): List<T> {
    if (before.isEmpty()) return this
    val known = before.associateBy(id)
    val kept = map { now -> known[id(now)]?.takeIf { it same now } ?: now }
    return if (kept.size == before.size && kept.indices.all { kept[it] === before[it] }) before else kept
}

private infix fun Any.same(other: Any) = this === other || this == other || this is Message && other is Message && sameFiles(other)

/** One with a file in it is another each time it's read, as its bytes are. */
private fun Message.sameFiles(other: Message): Boolean {
    val (mine, theirs) = files to other.files
    return mine.isNotEmpty() && mine.size == theirs.size && mine.zip(theirs).all { (one, two) ->
        one.sha256.contentEquals(two.sha256) && one.key.contentEquals(two.key) && one.loudness.contentEquals(two.loudness)
    } && bare() == other.bare()
}

private val Message.files get() = listOfNotNull((body as? MessageBody.Attachment)?.attachment, reply?.picture, link?.media)

private fun Message.bare() = copy(
    body = (body as? MessageBody.Attachment)?.let { MessageBody.Attachment(it.attachment.bare()) } ?: body,
    reply = reply?.let { it.copy(picture = it.picture?.bare()) }, link = link?.let { it.copy(media = it.media?.bare()) },
)

private val nothing = ByteArray(0)
private fun Attachment.bare() = copy(sha256 = nothing, key = nothing, loudness = nothing)

/** The line beside them bends to the same sides as before, and turns the same way, whatever came above them. */
internal fun List<ShownMessage>.bendingLike(before: List<ShownMessage>): List<ShownMessage> {
    val ties = before.associate { it.id to it.tie }
    // The newest that was there: an older one can have become part of an album.
    val known = firstOrNull { it.id in ties } ?: return this
    val right = known.tie.right != ties.getValue(known.id).right
    // All of a few in a row turn round together, or the line wouldn't be whole: as the newest of them that was there did.
    var run = 0
    val runs = map { if (it.tie.last) ++run else run }
    val back = indices.filter { this[it].id in ties }.distinctBy { runs[it] }
        .filter { ties.getValue(this[it].id).back != this[it].tie.back }.map { runs[it] }.toSet()
    if (!right && back.isEmpty()) return this
    return mapIndexed { at, row -> row.copy(tie = row.tie.copy(right = row.tie.right != right, back = row.tie.back != (runs[at] in back))) }
}

/** Which row a message is in: one of an album, or of several deleted, is shown with the first of them. */
internal fun List<ShownMessage>.showing(id: String, messages: List<Message>): Int {
    val at = indexOfFirst { row -> row.all.any { it.id == id } }
    if (at >= 0) return at
    val hidden = messages.indexOfFirst { it.id == id }
    if (hidden < 0) return -1
    val rows = withIndex().associate { (index, row) -> row.id to index }
    return messages.asSequence().drop(hidden).firstNotNullOfOrNull { rows[it.id] } ?: -1
}

/** The same person goes on, a moment later. */
private fun Message.continues(before: Message) = before.senderUserId == senderUserId && !before.happened &&
    sentAt - before.sentAt < RUN_GAP_MS && dayOf(before) == dayOf(this)

/** A run of messages from one person continues while they're this close together. */
private const val RUN_GAP_MS = 5 * 60 * 1000L

private fun dayOf(message: Message) = Instant.ofEpochMilli(message.sentAt).atZone(ZoneId.systemDefault()).toLocalDate()

/**
 * Pictures, videos and files sent together, by message: the first of each
 * album in the list gets the whole album in order, the rest an empty list
 * (they're shown with the first). Alone ones aren't in it.
 */
internal fun albumsOf(messages: List<Message>): Map<String, List<Message>> {
    fun albumOf(message: Message) = (message.body as? MessageBody.Attachment)?.attachment
        ?.takeIf { !it.voice }?.album?.let { message.senderUserId to it.id }
    val found = mutableMapOf<String, List<Message>>()
    // The list is newest first; the album shows where its oldest one is.
    messages.filter { albumOf(it) != null }.groupBy(::albumOf).values.filter { it.size > 1 }.forEach { members ->
        val ordered = members.sortedBy { (it.body as MessageBody.Attachment).attachment.album!!.index }
        val first = members.last()
        members.forEach { found[it.id] = if (it.id == first.id) ordered else emptyList() }
    }
    return found
}

/**
 * Of messages deleted right after another by the same person: the first of
 * them, with how many there are, and the rest with 0.
 */
internal fun deletedRuns(messages: List<Message>, newFrom: String?): Map<String, Int> {
    val found = mutableMapOf<String, Int>()
    val run = mutableListOf<Message>()
    fun close() {
        run.forEach { found[it.id] = 0 }
        run.lastOrNull()?.let { found[it.id] = run.size }
        run.clear()
    }
    // Newest first.
    for (message in messages) {
        if (message.body !is MessageBody.Deleted) {
            close()
            continue
        }
        if (run.isNotEmpty() && (run.last().senderUserId != message.senderUserId || dayOf(run.last()) != dayOf(message))) close()
        run += message
        // The line over what's new stays where it is.
        if (message.id == newFrom) close()
    }
    close()
    return found
}
