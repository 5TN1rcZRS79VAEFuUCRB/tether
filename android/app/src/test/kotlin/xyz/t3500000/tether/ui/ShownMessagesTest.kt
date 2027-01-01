package xyz.t3500000.tether.ui

import androidx.compose.ui.graphics.Color
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import xyz.t3500000.tether.core.Account
import xyz.t3500000.tether.core.Album
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.MessageStatus
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.look.Reach
import xyz.t3500000.tether.look.Strand
import xyz.t3500000.tether.look.Turns
import xyz.t3500000.tether.look.hueAt
import xyz.t3500000.tether.look.straight

/** Which rows a chat has, and how the line goes through them. */
class ShownMessagesTest {
    private val today = LocalDate.of(2026, 3, 14)
    private val words = MessageBody.Text("hello", null, emptyList())
    private val notice = MessageBody.Notice("mia joined")
    private val call = MessageBody.Call("c", false, true, "Call · 12:30", false)

    private fun at(hour: Int, minute: Int, day: LocalDate = today): Long =
        LocalDateTime.of(day, java.time.LocalTime.of(hour, minute)).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()

    private fun said(id: String, from: String, time: Long = at(12, 0), body: MessageBody = words) = Message(
        id = id, conversationId = "chat", senderUserId = "$from's id", senderUsername = from, outgoing = from == "me",
        sentAt = time, receivedAt = time, body = body, preview = "hello", status = MessageStatus.RECEIVED, edited = false,
        reactions = emptyList(), seenBy = 0u, readers = emptyList(), reply = null, link = null, uploaded = null,
    )

    private fun file(album: String?, index: Int = 0, voice: Boolean = false) = MessageBody.Attachment(
        Attachment(
            blobId = "", key = ByteArray(0), sha256 = ByteArray(0), size = 1u, mime = "image/webp", name = "a.webp", caption = null,
            voice = voice, durationMs = null, loudness = ByteArray(0), width = null, height = null,
            album = album?.let { Album(id = it, index = index.toUInt(), count = 3u) }, emojis = emptyList(),
        ),
    )

    /** The rows with the oldest first, as they stand on the screen, from messages written down the same way. */
    private fun rows(vararg messages: Message, newFrom: String? = null, all: Boolean = true) =
        shownMessages(messages.asList().asReversed(), newFrom, all).asReversed()

    @Test
    fun whoWroteStandsOnceOverAFewInARow() {
        val rows = rows(
            said("1", "mia", at(12, 0)), said("2", "mia", at(12, 4)), said("3", "me", at(12, 5)), said("4", "mia", at(12, 5)),
            // Five minutes later it's said again.
            said("5", "mia", at(12, 10)),
        )
        assertEquals(listOf(true, false, true, true, true), rows.map { it.heading })
        assertEquals(listOf("1", "2", "3", "4", "5"), rows.map { it.id })
    }

    /** What happened isn't from anybody, so whoever wrote before it is said again after it. */
    @Test
    fun whatHappenedHasNoHeading() {
        val rows = rows(said("1", "mia"), said("2", "mia", body = notice), said("3", "mia"), said("4", "mia", body = call), said("5", "mia"))
        assertEquals(listOf(true, false, true, false, true), rows.map { it.heading })
        assertTrue("each has its place on the line", rows.all { it.first })
        assertEquals(listOf(Strand.FACE_AT, Strand.SIGN_AT, Strand.FACE_AT, Strand.SIGN_AT, Strand.FACE_AT), rows.map { it.beadAt })
        // A notice is only a small dot.
        assertTrue(rows[1].beadHalf < rows[3].beadHalf && rows[3].beadHalf < rows[0].beadHalf)
    }

    @Test
    fun aNewDayIsMarked() {
        val rows = rows(
            said("1", "mia", at(23, 58, today.minusDays(1))), said("2", "mia", at(0, 1)), said("3", "mia", at(0, 2)),
        )
        assertEquals(listOf(true, true, false), rows.map { it.day })
        assertEquals("who it's from is said again on a new day", listOf(true, true, false), rows.map { it.heading })
        // Over the oldest one only once there's nothing before it.
        assertEquals(listOf(false, true, false), rows(*rows.map { it.message }.toTypedArray(), all = false).map { it.day })
    }

    @Test
    fun whatIsNewIsMarkedAndSaysWhoItsFrom() {
        val rows = rows(said("1", "mia"), said("2", "mia"), said("3", "mia"), newFrom = "2")
        assertEquals(listOf(false, true, false), rows.map { it.new })
        assertEquals(listOf(true, true, false), rows.map { it.heading })
        assertEquals(listOf(true, true, false), rows.map { it.marked })
    }

    @Test
    fun whatWasSentTogetherIsOneRow() {
        val messages = arrayOf(
            said("1", "mia", body = file("a", 2)), said("2", "mia", body = file("a", 0)), said("3", "me", body = file("a", 0)),
            said("4", "mia", body = file("a", 1)), said("5", "mia", body = file("b", 0)), said("6", "mia", body = file(null)),
            said("7", "mia", body = file("v", 0, voice = true)), said("8", "mia", body = file("v", 1, voice = true)),
        )
        val rows = rows(*messages)
        // Where its first one came, in the order they were picked; somebody else's is another one, and one alone is none.
        assertEquals(listOf("1", "3", "5", "6", "7", "8"), rows.map { it.id })
        assertEquals(listOf("2", "4", "1"), rows[0].album!!.map { it.id })
        assertTrue(rows.drop(1).all { it.album == null })
        // The mark for what's new stands over it, also when only a later one of them is.
        assertEquals(listOf("1"), rows(*messages, newFrom = "4").filter { it.new }.map { it.id })
    }

    @Test
    fun whoeverSawTheLastOfAnAlbumSawAll() {
        val rows = rows(
            said("1", "mia", at(12, 0), file("a", 2)), said("2", "mia", at(12, 2), file("a", 0)), said("3", "mia", at(12, 1), file("a", 1)),
        )
        assertEquals("2", rows.single().latest.id)
    }

    @Test
    fun severalDeletedAreSaidOnce() {
        val gone = MessageBody.Deleted
        val rows = rows(
            said("1", "mia", body = gone), said("2", "mia", body = gone), said("3", "me", body = gone), said("4", "mia", body = gone),
            said("5", "mia"), said("6", "mia", body = gone),
        )
        assertEquals(listOf("1" to 2, "3" to 1, "4" to 1, "5" to 1, "6" to 1), rows.map { it.id to it.deleted })
    }

    @Test
    fun deletedOnesOfTwoDaysOrWithTheMarkBetweenStaySeparate() {
        val gone = MessageBody.Deleted
        val messages = arrayOf(
            said("1", "mia", at(23, 58, today.minusDays(1)), gone), said("2", "mia", at(0, 1), gone), said("3", "mia", at(0, 2), gone),
        )
        assertEquals(listOf("1" to 1, "2" to 2), rows(*messages).map { it.id to it.deleted })
        assertEquals(listOf("1" to 1, "2" to 1, "3" to 1), rows(*messages, newFrom = "3").map { it.id to it.deleted })
    }

    /** From each picture to the next it swings out to one side, and then to the other. */
    @Test
    fun theLineBendsToOneSideAndThenTheOther() {
        val rows = rows(said("1", "mia"), said("2", "mia"), said("3", "me"), said("4", "mia", body = notice), said("5", "mia"))
        assertEquals(listOf(true, true, false, true, false), rows.map { it.tie.right })
        assertEquals(listOf(true, false, true, true, true), rows.map { it.tie.first })
        // The second is the last before the next picture.
        assertEquals(listOf(false, true, true, true), rows.dropLast(1).map { it.tie.last })
    }

    @Test
    fun theLineGoesToWhatIsNext() {
        val rows = rows(
            said("1", "mia", at(12, 0)), said("2", "mia", at(12, 1)), said("3", "me", at(12, 2)), said("4", "ben", at(12, 2), call),
            said("5", "ben", at(12, 0, today.plusDays(1))),
        )
        // To the next one's edge, its picture, its sign, or the mark over it.
        assertEquals(listOf(0f, Strand.FACE_AT, Strand.SIGN_AT, Strand.DAY_AT, Strand.END), rows.map { it.tie.below })
        assertEquals(listOf(0f, Strand.FACE / 2, Strand.SIGN / 2, Strand.DAY_HALF, 0f), rows.map { it.tie.half })
        assertEquals(listOf("mia", null, "ben", "ben", null), rows.map { it.tie.next })
        assertEquals("only the newest one ends where you write", listOf(false, false, false, false, true), rows.map { it.tie.ends })
    }

    /** At whatever height the chat is cut off, where one writes the line can go on from what it was like just above. */
    @Test
    fun theLineIsWholeAllTheWayDown() {
        val (mine, mia) = hueAt(300) to hueAt(100)
        val tomorrow = today.plusDays(1)
        val rows = rows(
            said("1", "mia"), said("2", "mia"), said("3", "mia"), said("4", "me"), said("5", "me", body = call), said("6", "me", body = call),
            said("7", "mia", body = notice), said("8", "mia", body = call), said("9", "mia", at(12, 0, tomorrow)), said("10", "me", at(12, 0, tomorrow)),
            newFrom = "9",
        )
        assertEquals(listOf("1", "9"), rows.filter { it.marked }.map { it.id })
        // The pieces that begin there, with how far down that is.
        val pieces = mutableListOf<Triple<Float, Reach, Turns>>()
        var down = 0f
        for (row in rows) {
            val hue = if (row.message.outgoing) mine else mia
            val other = if (row.message.outgoing) mia else mine
            if (row.marked) {
                pieces += Triple(down, Strand.reach(row.marks, Strand.DAY_AT, Strand.DAY_HALF, 38f), Turns.between(other, hue, ways = ::straight))
                down += 38
            }
            val next = if (row.tie.next == null) mine else mia
            pieces += Triple(down, Strand.reach(row.tie, row.beadAt, row.beadHalf, 70f), row.turns(hue, next, other, ::straight))
            down += 70
        }
        var before: Color? = null
        val seen = mutableSetOf<Color>()
        for (step in (Strand.DAY_AT * 4).toInt()..(down * 4).toInt()) {
            val y = step / 4f
            val (top, reach, turns) = pieces.last { (top, reach) -> top + reach.from <= y }
            val now = turns.at(reach.along(y - top))
            before?.let { was -> assertTrue("$y: $was $now", abs(was.red - now.red) + abs(was.green - now.green) + abs(was.blue - now.blue) < 0.08f) }
            before = now
            seen += now
        }
        for (one in listOf(mine.line, mine.second, mia.line, mia.second)) {
            assertTrue(seen.any { abs(it.red - one.red) + abs(it.green - one.green) + abs(it.blue - one.blue) < 0.03f })
        }
        assertEquals("your second colour goes on to the first beside where you write", mine.second, pieces.last().third.at(1f))
    }

    /** From one colour to the other beside the first of a few in a row, back beside the next, and so on. */
    @Test
    fun theLineGoesThereAndBackBesideAFewInARow() {
        val rows = rows(said("1", "mia"), said("2", "mia"), said("3", "mia"), said("4", "me"), said("5", "mia", body = notice), said("6", "mia"), said("7", "mia"))
        assertEquals(listOf(false, true, false, false, false, false, true), rows.map { it.tie.back })
    }

    /** That stays as it is, too, when it turns out that they aren't the first ones in a row, or when more of them come. */
    @Test
    fun olderOnesDontTurnItsColoursRound() {
        val shown = arrayOf(said("3", "mia"), said("4", "mia"), said("5", "me"), said("6", "me"), said("7", "me"))
        var before = shownMessages(shown.reversed(), null, all = false)
        for (older in 1..3) {
            val more = (older downTo 1).map { said("0$it", "mia") } + shown + said("8", "me")
            val after = shownMessages(more.reversed(), null, all = true).bendingLike(before)
            fun List<ShownMessage>.known() = filter { it.id in shown.map { it.id } }.map { it.tie.back }
            assertEquals("$older", before.known(), after.known())
            // And it's still whole.
            assertFalse(after.reversed().zipWithNext().any { (one, other) -> !one.tie.last && one.tie.back == other.tie.back })
            assertEquals(after, shownMessages(more.reversed(), null, all = true).bendingLike(after))
            before = after
        }
    }

    /** Whatever comes above, loaded while scrolling up, nothing on the screen may jump to the other side. */
    @Test
    fun olderOnesDontTurnTheLineRound() {
        val shown = arrayOf(said("3", "mia"), said("4", "me"), said("5", "mia"))
        val before = shownMessages(shown.reversed(), null, all = false)
        for (older in listOf(listOf("me"), listOf("me", "ben"), listOf("ben", "ben", "me"))) {
            val more = older.mapIndexed { index, from -> said("0$index", from) } + shown
            val after = shownMessages(more.reversed(), null, all = true).bendingLike(before)
            assertEquals("$older", before.associate { it.id to it.tie.right }, after.associate { it.id to it.tie.right }.filterKeys { it in setOf("3", "4", "5") })
            // And it still swings to and fro.
            assertFalse(after.filter { it.first }.zipWithNext().any { (one, other) -> one.tie.right == other.tie.right })
        }
        // The oldest one can turn out to be part of an album that's shown with its first.
        val album = shownMessages(listOf(said("5", "mia"), said("4", "me"), said("3", "mia", body = file("a", 1))), null, all = false)
        val whole = shownMessages(
            listOf(said("5", "mia"), said("4", "me"), said("3", "mia", body = file("a", 1)), said("2", "mia", body = file("a", 0)), said("1", "me")),
            null, all = true,
        ).bendingLike(album)
        assertEquals(listOf("5", "4", "2", "1"), whole.map { it.id })
        assertEquals(album.take(2).map { it.tie.right }, whole.take(2).map { it.tie.right })
        // Nothing in common, as after everything was loaded anew: as it comes.
        val other = shownMessages(listOf(said("9", "me")), null, all = true)
        assertEquals(other, other.bendingLike(before))
    }

    @Test
    fun aHiddenOneIsFoundWithWhatStandsForIt() {
        val gone = MessageBody.Deleted
        val messages = listOf(
            said("1", "mia", body = gone), said("2", "mia", body = gone), said("3", "me"), said("4", "mia", body = file("a", 0)),
            said("5", "mia", body = file("a", 1)), said("6", "me"),
        ).asReversed()
        val rows = shownMessages(messages, null, all = true)
        fun shows(id: String) = rows.getOrNull(rows.showing(id, messages))?.id
        assertEquals(listOf("1", "1", "3", "4", "4", "6"), ('1'..'6').map { shows("$it") })
        assertNull(shows("unknown"))
    }

    @Test
    fun nothingShowsNothing() {
        assertTrue(shownMessages(emptyList(), null, all = true).isEmpty())
        assertEquals(-1, emptyList<ShownMessage>().showing("1", emptyList()))
    }

    private fun chat(vararg people: String, state: ConversationState = ConversationState.ACTIVE, blocked: Set<String> = emptySet()) = Conversation(
        id = people.joinToString(), kind = ConversationKind.GROUP, title = "", state = state,
        members = people.map { Person(userId = it, username = it, verified = false, keyChanged = false, contact = true, blocked = it in blocked) },
        unread = 0u, markedUnread = false, lastActivity = 0, lastMessage = null, lastSender = null, lastUnsent = false, warning = null,
        pinned = false, muted = false, mutedUntil = null, mentioned = false, ongoingCall = null,
    )

    @Test
    fun peopleKeepTheirPlacesOnTheLine() {
        assertEquals(listOf("mia", "ben", "kai"), onTheLine(emptyList(), listOf(chat("mia"), chat("ben", "mia", "kai"))))
        // Ben wrote, and Lou is new: nobody else moves.
        assertEquals(
            listOf("mia", "ben", "kai", "lou"),
            onTheLine(listOf("mia", "ben", "kai"), listOf(chat("ben", "mia", "kai"), chat("lou"), chat("mia"))),
        )
        // Whoever has gone or is blocked, or only asks, isn't on it.
        assertEquals(
            listOf("ben"),
            onTheLine(listOf("mia", "ben"), listOf(chat("ben", "mia", blocked = setOf("mia")), chat("kai", state = ConversationState.REQUEST))),
        )
    }

    /** What's handed again isn't drawn again. Read twice, a message with a file in it isn't equal to itself. */
    @Test
    fun whatsTheSameStaysTheSame() {
        fun read(caption: String? = null, seen: UInt = 0u) = listOf(
            said("2", "me").copy(seenBy = seen),
            said("1", "mia", body = file("album").let { body -> body.copy(attachment = body.attachment.copy(sha256 = byteArrayOf(1, 2), caption = caption)) }),
        )
        val before = read()
        assertFalse(before[1] == read()[1])
        assertSame(before, read().keeping(before) { it.id })
        val edited = read(caption = "look").keeping(before) { it.id }
        assertSame(before[0], edited[0])
        assertEquals("look", (edited[1].body as MessageBody.Attachment).attachment.caption)
        val more = (listOf(said("3", "mia")) + read(seen = 1u)).keeping(before) { it.id }
        assertEquals(listOf("3", "2", "1"), more.map { it.id })
        assertEquals(1u, more[1].seenBy)
        assertSame(before[1], more[2])
        val another = said("1", "mia", body = file("album").let { body -> body.copy(attachment = body.attachment.copy(sha256 = byteArrayOf(1, 3))) })
        assertSame(another, listOf(another).keeping(before) { it.id }.single())
    }

    @Test
    fun aFileIsNamedByWhatsInIt() {
        val attachment = file(null).attachment.copy(sha256 = byteArrayOf(0, 15, 16, 127, -128, -1))
        assertEquals("000f107f80ff", attachment.fileId)
    }

    private val you = Account("me's id", "me", "phone", "https://example.org")

    /** It's in the chat before it's stored, and after that only once. */
    @Test
    fun whatYouSayIsThereAtOnce() {
        val last = said("1", "mia", at(12, 0))
        // The clock here is an hour behind hers.
        val made = saying("hi there", "chat", you, last, null, now = at(11, 0))
        assertTrue(made.outgoing)
        assertEquals("me", made.senderUsername)
        assertEquals(MessageStatus.SENDING, made.status)
        assertEquals(MessageBody.Text("hi there", null, emptyList()), made.body)
        assertTrue("it's the newest one all the same", made.receivedAt > last.receivedAt)
        assertTrue("the core takes only such ids", Regex("[0-9a-f]{32}").matches(made.id))
        assertTrue(newId() != newId())

        val shown = listOf(last)
        assertSame(shown, shown.under(emptyList()))
        assertEquals(listOf(made, last), shown.under(listOf(made)))
        val stored = listOf(made.copy(status = MessageStatus.SENT), last)
        assertSame(stored, stored.under(listOf(made)))
        // The next one, while the first has just been stored.
        val next = saying("and more", "chat", you, made, null, now = at(11, 0))
        assertEquals(listOf(next.id, made.id, last.id), stored.under(listOf(next, made)).map { it.id })
    }

    @Test
    fun anAnswerSaysAtOnceWhatItAnswers() {
        val hers = said("1", "mia")
        val quote = saying("yes", "chat", you, hers, hers).reply!!
        assertEquals(listOf("1", "mia", "hello"), listOf(quote.messageId, quote.senderUsername, quote.preview))
        assertNull(quote.picture)
        val yours = said("2", "me", body = file(null))
        val answer = saying("no", "chat", you, yours, yours)
        assertEquals("2", (answer.body as MessageBody.Text).replyTo)
        assertEquals("You", answer.reply?.senderUsername)
        assertEquals("with a small picture of it", (yours.body as MessageBody.Attachment).attachment, answer.reply?.picture)
        val log = said("3", "mia", body = MessageBody.Attachment((file(null).attachment).apply { mime = "text/plain" }))
        assertNull("which a log doesn't have", saying("I see", "chat", you, log, log).reply?.picture)
    }

    /** What's higher than a few screens doesn't fly through them. */
    @Test
    fun aVeryLongTextIsHigh() {
        assertFalse(isHigh("hello"))
        assertFalse(isHigh("a\n".repeat(29) + "a"))
        assertTrue(isHigh("a\n".repeat(30) + "a"))
        assertFalse(isHigh("word ".repeat(200)))
        assertTrue(isHigh("word ".repeat(300)))
    }
}
