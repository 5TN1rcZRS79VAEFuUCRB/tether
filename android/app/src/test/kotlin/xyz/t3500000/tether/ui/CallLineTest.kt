package xyz.t3500000.tether.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.JOINING
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.look.hueAt

/** Who's on the line in a call, besides you. */
class CallLineTest {
    private fun person(name: String) =
        Person(userId = "id-$name", username = name, verified = false, keyChanged = false, contact = false, blocked = false)

    private fun tile(name: String, device: Int = 1, local: Boolean = false, screen: Boolean = false) = Tile(
        "id-$name:$device" + if (screen) Tile.SCREEN else "", name, local, screen, video = null, on = screen, muted = false, undecryptable = false,
    )

    private val hue = hueAt(0)

    private fun others(call: Call, status: String?, vararg tiles: Tile) = othersOf(call, tiles.toList(), status, "id-chat") { hue }

    /** You're on the dots then, not they. */
    @Test
    fun whoeverIsInItIsThereWhileYouJoin() {
        val call = Call("chat", "Book club", dm = false, video = false)
        call.company = listOf(person("mira"), person("theo"))
        val before = others(call, JOINING)
        assertEquals(listOf("id-mira", "id-theo"), before.map { it.id })
        assertFalse(before.any { it.away || it.pale || it.heard })
        // With your own picture already, and nobody else's.
        assertEquals(before, others(call, JOINING, tile("you", local = true)))
        // Once you're in, it's as the call says. They stay who they are.
        val now = others(call, null, tile("you", local = true), tile("mira"))
        assertEquals(listOf("id-mira"), now.map { it.id })
        assertTrue(now.single().heard)
    }

    @Test
    fun withNobodyThereItsWhomYouWaitFor() {
        val call = Call("chat", "mira", dm = true, video = false)
        val waited = others(call, "Calling\u2026", tile("you", local = true)).single()
        assertEquals(listOf("id-chat", "mira", "Calling\u2026"), listOf(waited.id, waited.name, waited.said))
        assertTrue(waited.away && waited.pale)
        // That you're still on your way is said beside you. They may not be there: it isn't known yet.
        val unknown = others(call, JOINING).single()
        assertTrue(unknown.away && unknown.said == null)
        // Who was there when you joined, and isn't any more.
        call.company = listOf(person("mira"))
        assertTrue(others(call, null).single().away)
    }

    @Test
    fun somebodyWithTwoDevicesIsThereTwice() {
        val call = Call("chat", "Book club", dm = false, video = false)
        val both = others(call, null, tile("mira"), tile("mira", device = 2), tile("mira", device = 2, screen = true))
        assertEquals(listOf("id-mira", "id-mira:2"), both.map { it.id })
        assertEquals(listOf(false, true), both.map { it.sharing })
    }
}
