package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import kotlin.math.min
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** What's sent goes to its place in the chat from where it was written or picked. */
class HopsTest {
    private val hops = Hops()
    private val words = Hops.Start(Offset(120f, 1400f))
    private val tile = Hops.Tile()
    private val spot = Hops.Spot(tile, Rect(0f, 0f, 72f, 72f), Rect(0f, 0f, 72f, 72f))

    @After
    fun movesAgain() {
        Looks.moving = true
    }

    /** For how many seconds something is on its way. */
    private fun seconds(): Float {
        var seconds = 0f
        while (hops.step(Climb.QUICK, 0.01f)) {
            seconds += 0.01f
            assertTrue("it never ends", seconds < 5)
        }
        return seconds
    }

    /** A message without a place there, because one has scrolled away, just shows. */
    @Test
    fun whatHasNoPlaceDoesntWaitForIt() {
        val hop = Hops.Hop(words)
        hops.start("a", hop)
        assertSame(hop, hops["a"])
        assertTrue(seconds() < 0.1f)
        assertTrue(hop.landed)
        assertEquals("and it hasn't gone anywhere", 1f, hop.left)
        assertNull(hops["a"])
    }

    /** With nothing to fly there's nothing to wait for either. */
    @Test
    fun picturesOutOfSightDontFly() {
        val hop = Hops.Hop(null, null, listOf(null, null))
        assertNull(hop.pictures)
        hop.step(Climb.QUICK, 0.01f)
        assertTrue(hop.landed)
        assertNotNull("but beside one that's in sight they do", Hops.Hop(null, null, listOf(null, spot)).pictures)
    }

    /** What one could write next shows once the words are out of the way. */
    @Test
    fun theHintWaitsUntilTheWordsAreGone() {
        assertEquals(1f, hops.clear)
        hops.waiting = Hops.Waiting(mapOf("a" to tile), null, null)
        assertEquals("pictures aren't over it", 1f, hops.clear)
        hops.start("a", Hops.Hop(null, null, listOf(spot)))
        assertEquals(1f, hops.clear)
        hops.waiting = Hops.Waiting(mapOf("b" to tile), words, null)
        assertEquals("their caption is", 0f, hops.clear)
        hops.waiting = null
        assertEquals(1f, hops.clear)
        hops.start("c", Hops.Hop(words))
        assertEquals(0f, hops.clear)
    }

    /** They didn't get into the chat in time, or one has scrolled up in it. */
    @Test
    fun whatHasWaitedForNothingFades() {
        hops.waiting = Hops.Waiting(mapOf("a" to tile), words, null)
        hops.giveUp()
        assertNull(hops.waiting)
        assertEquals("for now it's still there", 0f, hops.clear)
        assertEquals(0.12f, seconds(), 0.015f)
        assertEquals(1f, hops.clear)
        hops.giveUp()
        assertFalse("only once", hops.step(Climb.QUICK, 0.01f))
    }

    /** Whoever goes on writing does so right where their caption waits. */
    @Test
    fun theNextWordsTakeTheirPlace() {
        hops.waiting = Hops.Waiting(mapOf("a" to tile), words, words)
        hops.overwritten()
        assertEquals(1f, hops.clear)
        assertEquals("the picture goes on waiting", setOf("a"), hops.waiting?.tiles?.keys)
        assertEquals(words, hops.waiting?.answered)
        hops.giveUp()
        hops.overwritten()
        assertNull(hops.waiting)
    }

    @Test
    fun nothingFadesWhenNothingMayMove() {
        Looks.moving = false
        hops.waiting = Hops.Waiting(mapOf("a" to tile), words, null)
        hops.giveUp()
        assertEquals(1f, hops.clear)
        assertFalse(hops.step(Climb.QUICK, 0.01f))
    }

    /** A tile shows a square out of the middle of a picture, the chat all of it, in an album with stripes beside it: they lie over each other. */
    @Test
    fun aPictureFillsItsTile() {
        val (wide, high, page) = listOf(Size(1600f, 1000f), Size(1000f, 1600f), Size(276f, 320f))
        for ((picture, there) in listOf(wide to Size(276f, 172.5f), high to Size(200f, 320f), wide to page, high to page)) {
            val here = min(there.width / picture.width, there.height / picture.height)
            val shown = picture * (here * Hops.larger(72f, picture, there))
            assertEquals("$picture", 72f, shown.minDimension, 0.01f)
        }
    }
}
