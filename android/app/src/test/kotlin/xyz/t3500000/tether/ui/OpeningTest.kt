package xyz.t3500000.tether.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.ConversationState
import xyz.t3500000.tether.core.CustomEmoji
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.MessageStatus
import xyz.t3500000.tether.core.Reaction

/** What a chat opens with, and where. */
class OpeningTest {
    private val chat = Conversation(
        id = "chat", kind = ConversationKind.DM, title = "mia", state = ConversationState.ACTIVE, members = emptyList(), unread = 0u,
        markedUnread = false, lastActivity = 0, lastMessage = null, lastSender = null, lastUnsent = false, warning = null, pinned = false,
        muted = false, mutedUntil = null, mentioned = false, ongoingCall = null,
    )

    private fun said(number: Int, body: MessageBody = MessageBody.Text("hello", null, emptyList())) = Message(
        id = "$number", conversationId = "chat", senderUserId = "mia's id", senderUsername = "mia", outgoing = false, sentAt = number * 60_000L,
        receivedAt = number * 60_000L, body = body, preview = "hello", status = MessageStatus.RECEIVED, edited = false, reactions = emptyList(),
        seenBy = 0u, readers = emptyList(), reply = null, link = null, uploaded = null,
    )

    private fun picture(number: Int) = said(
        number,
        MessageBody.Attachment(
            Attachment(
                blobId = "$number", key = ByteArray(0), sha256 = ByteArray(0), size = 1u, mime = "image/webp", name = "a.webp", caption = null,
                voice = false, durationMs = null, loudness = ByteArray(0), width = null, height = null, album = null,
                emojis = emptyList(),
            ),
        ),
    )

    /** With messages 1 to [last], the newest one first. */
    private fun opening(last: Int, newFrom: Int? = null, wanted: Int? = null, asked: UInt = Opening.FEW, which: (Int) -> Message = ::said) =
        Opening(chat, (last downTo 1).map(which), asked, newFrom?.toString(), wanted?.toString())

    @Test
    fun aFewAreEnoughUnlessItOpensFartherBack() {
        assertEquals(40u, Opening.howMany(0u, 0u))
        assertEquals(40u, Opening.howMany(12u, 0u))
        // There has to be something over where you left off, or it would open there and then move.
        assertEquals(89u, Opening.howMany(39u, 0u))
        assertEquals(350u, Opening.howMany(300u, 0u))
        // All of a thousand would take too long.
        assertEquals(40u, Opening.howMany(5000u, 0u))
        // But one that's looked for is there, however long ago it was.
        assertEquals(5050u, Opening.howMany(3u, 5000u))
        assertEquals(350u, Opening.howMany(300u, 60u))
    }

    @Test
    fun itOpensWhereYouLeftOff() {
        val new = opening(30, newFrom = 26)
        assertEquals(4, new.at)
        assertEquals("26", new.rows[new.at].id)
        assertTrue(new.rows[new.at].new)
        assertEquals("25", new.lastSeen)
        assertFalse(new.found)
        // Whatever is new fits on the screen anyway.
        assertEquals(0, opening(30, newFrom = 30).at)
        val seen = opening(30)
        assertEquals(0, seen.at)
        assertEquals("30", seen.lastSeen)
        // All of them are new.
        assertNull(opening(3, newFrom = 1).lastSeen)
    }

    @Test
    fun itOpensAtTheOneThatsLookedFor() {
        val opening = opening(200, newFrom = 199, wanted = 90, asked = 250u)
        assertTrue(opening.found)
        assertEquals("90", opening.rows[opening.at].id)
        // It was deleted meanwhile.
        val gone = opening(30, wanted = 90)
        assertFalse(gone.found)
        assertEquals(0, gone.at)
    }

    /** Only those near where it opens: none of the others is to be seen on the way. */
    @Test
    fun thePicturesNearbyAreReadAhead() {
        val pictures = opening(60, newFrom = 30, asked = 80u) { if (it % 2 == 0) picture(it) else said(it) }.pictures.map { it.blobId.toInt() }
        assertTrue("$pictures", pictures.all { it in 21..38 } && 30 in pictures && pictures.size in 7..9)
        assertEquals(emptyList<Attachment>(), opening(30).pictures)
    }

    /** Also those in a caption and under a message, as large as they are there. */
    @Test
    fun theEmojisNearbyAreReadAhead() {
        val crab = CustomEmoji("crab", "party_crab")
        fun with(number: Int, caption: CustomEmoji?, reaction: CustomEmoji?) = picture(number).let { message ->
            val attachment = (message.body as MessageBody.Attachment).attachment
            message.copy(
                body = MessageBody.Attachment(attachment.copy(caption = "look", emojis = listOfNotNull(caption))),
                reactions = listOfNotNull(reaction).map { Reaction(":${it.name}:", it, 1u, listOf("mia"), false) },
            )
        }
        val near = opening(60, newFrom = 30, asked = 80u) {
            when (it) {
                31 -> with(it, caption = crab, reaction = null)
                29 -> with(it, caption = null, reaction = CustomEmoji("toast", "toast"))
                // Far from where it opens.
                50 -> with(it, caption = CustomEmoji("far", "far"), reaction = null)
                else -> said(it)
            }
        }
        assertEquals(mapOf("crab" to 1.45f * 16, "toast" to 1.45f * 16), near.emojis)
        assertEquals(emptyMap<String, Float>(), opening(30).emojis)
    }

    @Test
    fun aDayIsOnlyMarkedOverTheFirstOneOnceNothingsBefore() {
        assertTrue(opening(30).rows.last().day)
        assertFalse(opening(40).rows.last().day)
    }
}
