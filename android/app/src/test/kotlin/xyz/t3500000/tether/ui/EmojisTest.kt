package xyz.t3500000.tether.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import xyz.t3500000.tether.core.CustomEmoji

/** What's written while one looks for an emoji. */
class EmojisTest {
    /** Written there with the cursor at the bar, after there was that. */
    private fun named(before: String, now: String) = namedJustNow(before, now.replace("|", ""), now.indexOf('|'))

    @Test
    fun aNameIsWrittenOutWithItsSecondColon() {
        assertTrue(named(":fire", ":fire:|"))
        assertTrue(named("so :fire", "so :fire:|"))
        // Also between other words, and when the keyboard has put the last letters right on the way.
        assertTrue(named("so :fire hot", "so :fire:| hot"))
        assertTrue(named("so :frie", "so :fire:|"))
        // Another one before it doesn't matter.
        assertTrue(named(":toast: :fire", ":toast: :fire:|"))
    }

    @Test
    fun whatWasThereStaysAsItIs() {
        // What came after it has been taken away,
        assertFalse(named(":fire:!", ":fire:|"))
        // the cursor has only been put there,
        assertFalse(named(":fire:", ":fire:|"))
        assertFalse(named("a :fire: b", "a :fire:| b"))
        // it has been pasted,
        assertFalse(named("", ":fire:|"))
        assertFalse(named("so ", "so :fire:|"))
        // or put back.
        assertFalse(named("so 🔥", "so :fire:|"))
    }

    @Test
    fun oneColonIsNoName() {
        assertFalse(named("", ":|"))
        assertFalse(named("so", "so:|"))
        assertFalse(named("", "|"))
        assertFalse(named(":fir", ":fire|"))
    }

    @Test
    fun onlyWhatIsNearTheCursorCounts() {
        assertEquals("hi :cr", near("hi :crab", 6))
        val long = "a".repeat(100)
        assertEquals("a".repeat(77) + " :c", near("$long :crab", 103))
        // Nobody can read half an emoji.
        assertEquals("a".repeat(79), near("🦀" + "a".repeat(79), 81))
        assertEquals("🦀" + "a".repeat(78), near("🦀" + "a".repeat(78), 80))
    }

    @Test
    fun thereIsOneBlankAfterIt() {
        assertEquals(1, swallowed("hi :cra there", 7, "🦀 "))
        assertEquals(0, swallowed("hi :cra there", 7, "🦀"))
        assertEquals(0, swallowed("hi :cra", 7, "🦀 "))
        assertEquals(0, swallowed("hi :cra, there", 7, "🦀 "))
    }

    @Test
    fun theSameEmojiIsTheSameReaction() {
        assertEquals(Emoji("❤️"), Emoji("❤"))
        assertEquals(Emoji("❤️").hashCode(), Emoji("❤").hashCode())
        assertTrue(Emoji("👍") != Emoji("👎"))
        // Whatever two people call it, it's the same picture; and the same name can stand for two.
        assertEquals(CustomEmoji("1", "toast").written, CustomEmoji("1", "bread").written)
        assertTrue(CustomEmoji("1", "toast").written != CustomEmoji("2", "toast").written)
        assertEquals("party crab", CustomEmoji("1", "party_crab").written.spoken)
        assertEquals("❤️", Emoji("❤️").spoken)
    }
}
