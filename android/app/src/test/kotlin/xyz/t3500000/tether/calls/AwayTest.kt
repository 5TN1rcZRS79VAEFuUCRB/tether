package xyz.t3500000.tether.calls

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.Ringing as Rings

class AwayTest {
    private fun person(name: String, blocked: Boolean = false) =
        Person(userId = "id-$name", username = name, verified = false, keyChanged = false, contact = false, blocked = blocked)

    @Test
    fun whoeverIsntThereCanBeRung() {
        val group = listOf(person("jonas"), person("kit", blocked = true), person("mira"), person("theo"))
        fun away(vararg there: String) = whoIsAway(group, there.map { "id-$it" }.toSet()) { if (it == "id-theo") Rings.NOW else Rings.NO }
        // In the order they came in, but nobody that you've blocked.
        assertEquals(listOf("jonas", "mira", "theo"), away().map { it.name })
        assertEquals(listOf(false, false, true), away().map { it.rings })
        assertEquals(listOf("jonas", "theo"), away("mira").map { it.name })
        // Somebody who isn't in the group any more, or one of your own devices.
        assertEquals(listOf("mira"), away("jonas", "theo", "robin").map { it.name })
        assertTrue(away("jonas", "mira", "theo").isEmpty())
    }

    /** In one that's joined or answered, before it says itself who's there. */
    @Test
    fun whoeverRangIsInIt() {
        val group = listOf(person("jonas"), person("mira"), person("theo"))
        fun there(vararg known: String, rang: String? = null) = whoIsThere(group, known.map(::person), rang?.let { "id-$it" }).map { it.username }
        assertEquals(listOf("mira", "theo"), there("mira", "theo"))
        // Not everybody has got round to telling the server.
        assertEquals(listOf("mira"), there(rang = "mira"))
        assertEquals(listOf("mira", "theo"), there("theo", rang = "mira"))
        assertEquals(listOf("theo", "mira"), there("theo", "mira", rang = "mira"))
        // You, with another device; and somebody who isn't in the group any more.
        assertEquals(listOf("mira"), there("alice", "mira"))
        assertEquals(emptyList<String>(), there(rang = "robin"))
    }

    @Test
    fun itSaysWhatCameOfIt() {
        fun said(state: Rings) = Away("1", "mira", state).let { it.news to it.says }
        assertEquals(null to "Ring mira", said(Rings.NO))
        assertEquals("Ringing…" to "Ringing mira…", said(Rings.NOW))
        assertEquals("Declined" to "mira declined. Ring again", said(Rings.TURNED_DOWN))
        assertEquals("No answer" to "No answer from mira. Ring again", said(Rings.NO_ANSWER))
        // Nobody is rung twice at once.
        assertEquals(listOf(Rings.NOW), Rings.entries.filter { Away("1", "mira", it).rings })
    }
}
