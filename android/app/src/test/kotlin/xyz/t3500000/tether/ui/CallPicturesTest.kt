package xyz.t3500000.tether.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Whose picture there is in a video call, and which page that makes. */
class CallPicturesTest {
    private val eyes = Eyes()

    private fun off(id: String) = Eyes.Eye(id, null, on = false)

    /** Its first picture hasn't come yet. */
    private fun dark(id: String) = Eyes.Eye(id, null, on = true)

    private val you = Eyes.Eye("you", 1.5f)

    private fun look(now: Long, vararg others: Eyes.Eye, you: Eyes.Eye = this.you, lost: Boolean = false) =
        eyes.look(others.toList(), you, lost, now)

    @Test
    fun youSeeYourselfWhileItRings() {
        look(0).let {
            assertTrue(it.pictures)
            assertEquals(mapOf("you" to 1.5f), it.shapes)
            assertNull(it.until)
        }
        assertTrue(look(60_000).pictures)
        assertFalse("without a camera", look(61_000, you = off("you")).pictures)
    }

    /** A camera takes a moment longer than whoever holds it. */
    @Test
    fun thePageStaysForAMomentWhenSomebodyComes() {
        look(0)
        look(1000, off("bob")).let {
            assertTrue(it.pictures)
            assertEquals(3000L, it.until)
        }
        assertTrue(look(2999, off("bob")).pictures)
        look(3000, off("bob")).let {
            assertFalse("only your own camera is on", it.pictures)
            assertEquals("your picture is there all the same", setOf("you"), it.shapes.keys)
            assertNull(it.until)
        }
        // It's not made longer by whoever comes later.
        assertFalse(look(3500, off("bob"), off("kim")).pictures)
    }

    /** Also without a camera of theirs: it's the same face on the page, which has to look again all the same. */
    @Test
    fun whoeverIsRungOnlyCountsOnceTheyCome() {
        val rung = off("bob").copy(there = false)
        look(0, rung).let {
            assertTrue(it.pictures)
            assertNull(it.until)
        }
        assertTrue(look(60_000, rung).pictures)
        assertNotEquals("the page only looks again at what's different", rung, off("bob"))
        assertEquals(63_000L, look(61_000, off("bob")).until)
        assertFalse(look(63_000, off("bob")).pictures)
    }

    @Test
    fun aCameraCountsOnceItsPictureIsThere() {
        look(0)
        look(1000, dark("bob")).let {
            assertEquals(setOf("you"), it.shapes.keys)
            assertEquals(3000L, it.until)
        }
        look(1500, Eyes.Eye("bob", 1.7f)).let {
            assertTrue(it.pictures)
            assertEquals(1.7f, it.shapes["bob"])
            assertNull(it.until)
        }
        // They turn the phone, and then the camera off.
        assertEquals(0.6f, look(5000, Eyes.Eye("bob", 0.6f)).shapes["bob"])
        look(9000, off("bob")).let {
            assertFalse(it.pictures)
            assertFalse("bob" in it.shapes)
        }
    }

    /** Whoever sees nothing of a camera that's on for long sees whose it is, on the same page all the while. */
    @Test
    fun aCameraWithoutAPictureCountsLater() {
        look(0)
        look(1000, dark("bob"))
        look(3500, dark("bob")).let {
            assertTrue("it's about to come", it.pictures)
            assertFalse("bob" in it.shapes)
            assertEquals(4000L, it.until)
        }
        look(4000, dark("bob")).let {
            assertTrue(it.pictures)
            assertEquals(Eyes.UPRIGHT, it.shapes["bob"])
            assertNull(it.until)
        }
        // Another one has its own time.
        look(5000, dark("bob"), dark("kim")).let {
            assertEquals(setOf("bob", "you"), it.shapes.keys)
            assertEquals(8000L, it.until)
        }
        assertEquals(setOf("bob", "kim", "you"), look(8000, dark("bob"), dark("kim")).shapes.keys)
        // Whichever is first.
        look(8100, dark("bob"), dark("kim"), dark("sam"))
        assertEquals(11_100L, look(8500, dark("bob"), dark("kim"), dark("sam"), dark("leo")).until)
        // Off and on again, it begins anew.
        look(9000, off("bob"), off("kim"))
        assertEquals(setOf("you"), look(9500, dark("bob"), off("kim")).shapes.keys)
    }

    /** Who's on the line with everybody doesn't see only themselves for a moment before it's both of them. */
    @Test
    fun fromTheLineItGoesToThePicturesOnceThereAreOnes() {
        look(0)
        look(1000, off("bob"))
        assertFalse(look(3000, off("bob")).pictures)
        look(5000, dark("bob")).let {
            assertFalse(it.pictures)
            assertEquals("it looks again once that takes too long", 8000L, it.until)
        }
        assertTrue(look(5600, Eyes.Eye("bob", 1.7f)).pictures)
        // Theirs goes off. Now somebody new comes, and turns theirs on.
        assertFalse(look(9000, off("bob")).pictures)
        assertFalse(look(9100, off("bob"), dark("kim")).pictures)
        assertTrue(look(9500, off("bob"), Eyes.Eye("kim", 1.7f)).pictures)
        // Without one, there's room for it at some time.
        assertFalse(look(10_000, off("bob"), off("kim")).pictures)
        assertFalse(look(10_100, dark("bob"), off("kim")).pictures)
        assertTrue(look(13_100, dark("bob"), off("kim")).pictures)
    }

    /** Turning your camera on a moment after somebody came. */
    @Test
    fun yourOwnCameraStaysOnTheLineToo() {
        assertFalse(look(0, you = off("you")).pictures)
        assertFalse(look(1000, off("bob"), you = off("you")).pictures)
        look(1500, off("bob")).let {
            assertFalse(it.pictures)
            assertNull(it.until)
        }
        assertFalse(look(1600, dark("bob")).pictures)
        // Alone again, you see yourself.
        assertTrue(look(2000).pictures)
    }

    /** Whoever answers may find them there already, with a camera that's only about to come. */
    @Test
    fun atFirstYouSeeYourself() {
        assertTrue(look(0, dark("bob")).pictures)
        assertTrue(look(2500, dark("bob")).pictures)
    }

    /** Without a camera of your own there's no page of pictures until there's one of somebody else. */
    @Test
    fun nothingIsShownOfACameraThatIsOnlyAboutToCome() {
        look(0, you = off("you"))
        assertFalse(look(1000, dark("bob"), you = off("you")).pictures)
        assertTrue(look(4000, dark("bob"), you = off("you")).pictures)
    }

    @Test
    fun everybodyStaysWhileTheConnectionIsGone() {
        look(0, Eyes.Eye("bob", 1.7f), off("kim"))
        look(1000, off("bob"), off("kim"), you = off("you"), lost = true).let {
            assertTrue(it.pictures)
            assertEquals(mapOf("bob" to 1.7f, "you" to 1.5f), it.shapes)
        }
        // Whoever isn't back is gone, and the others' first pictures take a moment.
        look(60_000, dark("bob")).let {
            assertTrue(it.pictures)
            assertEquals(1.7f, it.shapes["bob"])
        }
        assertFalse(look(61_000, off("bob"), off("kim")).pictures)
    }

    @Test
    fun aPixelMoreOrLessChangesNothing() {
        look(0, Eyes.Eye("bob", 1280 / 720f))
        assertEquals(1280 / 720f, look(1, Eyes.Eye("bob", 321 / 180f)).shapes["bob"])
        assertEquals(1280 / 720f, look(2, Eyes.Eye("bob", 319 / 180f)).shapes["bob"])
        assertEquals(1.5f, look(3, Eyes.Eye("bob", 1.5f)).shapes["bob"])
    }

    @Test
    fun theVolumeIsInAFreeCorner() {
        val upper = Rect(0f, 0f, 400f, 396f)
        val lower = Rect(0f, 404f, 400f, 800f)
        val low = Rect(300f, 660f, 386f, 789f)
        val high = Rect(300f, 118f, 386f, 247f)
        assertEquals("under the head", Offset(350f, 110f), volumeAt(upper, 110f, 0f, listOf(low)))
        assertEquals(Offset(350f, 410f), volumeAt(lower, 110f, 0f, listOf(low)))
        assertEquals("you're up there", Offset(4f, 110f), volumeAt(upper, 110f, 0f, listOf(high)))
        assertEquals("not under the camera", Offset(63f, 110f), volumeAt(upper, 110f, 59f, listOf(high)))
        val both = listOf(high, Rect(0f, 118f, 86f, 247f))
        assertEquals("there's no better place", Offset(350f, 110f), volumeAt(upper, 110f, 0f, both))
    }

    @Test
    fun aSecondTapSoonAfterIsOne() {
        val taps = Taps().apply { down = 1000 }
        fun tap(after: Long, on: String): Boolean {
            taps.down += after
            return taps.second(on)
        }
        assertFalse(tap(0, "bob"))
        assertTrue(tap(200, "bob"))
        assertFalse("the third begins anew", tap(200, "bob"))
        assertTrue(tap(319, "bob"))
        assertFalse(tap(1000, "bob"))
        assertFalse("too late", tap(320, "bob"))
        assertFalse("on somebody else", tap(100, "kim"))
        assertTrue(tap(100, "kim"))
    }
}
