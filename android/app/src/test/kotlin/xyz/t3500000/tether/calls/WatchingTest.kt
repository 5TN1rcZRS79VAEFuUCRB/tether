package xyz.t3500000.tether.calls

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class WatchingTest {
    private val watching = Watching()
    private val films = mutableSetOf<String>()
    private val there = linkedMapOf<String, Boolean>()

    /** Whom the small window shows when these talk. */
    private fun shown(vararg talking: String, full: String? = null): String? {
        val tiles = there.keys.map { key ->
            Tile(
                key, key, local = key == "me", screen = key.endsWith(Tile.SCREEN), video = null, on = false, muted = false,
                undecryptable = false, speaking = key in talking,
            )
        }
        return watching.choose(tiles, full) { it.key in films }?.key
    }

    private fun come(vararg keys: String) = keys.forEach { there[it] = true }

    @Test
    fun whoTalksIsShownAndStays() {
        come("me", "ann", "ben", "cat")
        films += listOf("me", "ann", "ben")
        assertEquals("ann", shown())
        assertEquals("ben", shown("ben"))
        assertEquals("nobody jumps back when it's quiet", "ben", shown())
        assertEquals("nor to somebody without a camera", "ben", shown("cat"))
        assertEquals("both at once: still the same", "ben", shown("ann", "ben"))
        assertEquals("ann", shown("ann"))
    }

    @Test
    fun aSharedScreenComesFirst() {
        come("ann", "ben", "ben/screen")
        films += listOf("ann", "ben", "ben/screen")
        assertEquals("ben/screen", shown("ann"))
        assertEquals("unless somebody has the whole display", "ann", shown("ben", full = "ann"))
        assertEquals("ben/screen", shown(full = "gone"))
        there -= "ben/screen"
        assertEquals("ben", shown("ben"))
    }

    @Test
    fun withoutAPictureItsStillThem() {
        come("ann", "ben")
        films += "ben"
        assertEquals("ben", shown())
        films -= "ben"
        assertEquals("their camera went off", "ben", shown())
        there -= "ben"
        assertEquals("ann", shown())
        there -= "ann"
        assertEquals("dropped out", "ann", shown())
        come("ann")
        assertEquals("ann", shown())
    }

    @Test
    fun aScreenThatEndsLeavesAPerson() {
        come("ann/screen", "ann")
        films += "ann/screen"
        assertEquals("ann/screen", shown())
        there -= "ann/screen"
        assertEquals("ann", shown())
    }

    @Test
    fun nobodyThereYet() {
        come("me")
        films += "me"
        assertNull(shown())
    }
}
