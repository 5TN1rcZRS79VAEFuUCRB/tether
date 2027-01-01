package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A shared screen on a call's page, and how it gets there from where it was shown before. */
class SoloTest {
    /** Over everybody on one line. */
    private val home = Rect(8f, 300f, 392f, 516f)

    /** Among the pictures. */
    private val large = Spot(Rect(0f, 48f, 400f, 273f), face = 0f, ring = 0f, round = 0f, corner = 6f)

    private fun Solo.at(home: Rect = this@SoloTest.home, wide: Float = 400f, seen: Boolean = true, still: Boolean = false) =
        belongs(home, 14f, wide, seen, still)

    private fun Solo.run(seconds: Double, each: () -> Unit = {}): Boolean {
        var busy = true
        repeat((seconds * 60).toInt()) {
            busy = step(1 / 60f)
            each()
        }
        return busy
    }

    @Test
    fun itGoesOnFromWhereItWas() {
        val solo = Solo()
        solo.comes(large)
        solo.at()
        assertEquals(large.place, solo.place)
        assertEquals(6f, solo.corner)
        assertEquals("what's under it goes along", 273f - 516f, solo.below)
        assertEquals("that's also where the next one goes on from", large, solo.spot)

        // It's nearly there after a third of a second, and doesn't go much too far.
        val ways = mutableListOf<Float>()
        solo.run(0.35) { ways += solo.place.top }
        assertTrue("$ways", ways.zipWithNext().all { (a, b) -> b > a } && ways.first() < 80 && ways.last() > 280)
        solo.run(0.5) { ways += solo.place.top }
        assertTrue("$ways", ways.max() < 306)
        assertFalse("it never stops", solo.run(3.0))
        assertEquals(home, solo.place)
        assertEquals(14f, solo.corner)
        assertEquals(0f, solo.below)
    }

    /** There's nothing to be seen that could jump. */
    @Test
    fun withoutAPictureItIsThereAtOnce() {
        val solo = Solo()
        solo.at(seen = false)
        assertEquals(home, solo.place)
        assertNull("nobody has seen it there", solo.spot)
        // Somebody mutes, and the line under it is higher.
        val higher = home.translate(0f, -40f)
        solo.at(higher, seen = false)
        assertEquals(higher, solo.place)
        // Its first picture fades in where it is.
        solo.at(higher)
        assertEquals(higher, solo.place)
        assertEquals(higher, solo.spot?.place)
        assertEquals(14f, solo.spot?.corner)
        // Also when it has been somewhere else before.
        solo.comes(large)
        solo.at(seen = false)
        assertEquals(home, solo.place)
    }

    /** Whose it is stands there already. */
    @Test
    fun whatIsUnderItDoesNotJumpBeforeItsFirstPicture() {
        val solo = Solo()
        solo.at(seen = false)
        assertEquals(0f, solo.below)
        // Now its shape is known: it needs more room.
        val higher = Rect(80f, 60f, 320f, 660f)
        solo.at(higher, seen = false)
        assertEquals(higher, solo.place)
        assertEquals(516f - 660f, solo.below)
        solo.run(0.1)
        val now = solo.below
        assertTrue("$now", now in -140f..-20f)
        assertEquals("it isn't to be seen on its way", higher, solo.place)
        // It fades in where it is, and meanwhile that goes on.
        solo.at(higher)
        assertEquals(now, solo.below)
        solo.run(0.1)
        assertTrue("${solo.below}", solo.below > now)
        // With another shape again they go together.
        val lower = home.translate(0f, -20f)
        val before = higher.bottom + solo.below
        solo.at(lower)
        assertEquals(before, lower.bottom + solo.below, 0.01f)
        assertFalse(solo.run(3.0))
        assertEquals(0f, solo.below)
        // Turned, all of it is there at once.
        solo.at(higher, seen = false)
        solo.at(Rect(200f, 40f, 680f, 310f), wide = 860f, seen = false)
        assertEquals(0f, solo.below)
    }

    @Test
    fun onTheSamePageItGlides() {
        val solo = Solo()
        solo.at()
        val lower = home.translate(0f, 60f)
        solo.at(lower)
        assertEquals(home, solo.place)
        solo.run(0.1)
        assertTrue("${solo.place}", solo.place.top in 305f..355f)
        // It's laid out again and again meanwhile, which changes nothing.
        val (there, picture) = solo.place to solo.picture
        solo.at(lower)
        assertEquals(there, solo.place)
        assertEquals("nothing is new", picture, solo.picture)
        // It turns round where it is, if that's another place again.
        solo.at()
        assertEquals(there, solo.place)
        solo.run(3.0)
        assertEquals(home, solo.place)
    }

    /** Then all of the display turns. */
    @Test
    fun withAPhoneThatHasBeenTurnedItIsThereAtOnce() {
        val solo = Solo()
        solo.at()
        val wide = Rect(200f, 40f, 680f, 310f)
        solo.at(wide, wide = 860f)
        assertEquals(wide, solo.place)
        assertEquals(0f, solo.below)
        // Going on from elsewhere isn't that, however wide that page was.
        solo.comes(large)
        solo.at(wide = 400f)
        assertEquals(large.place, solo.place)
    }

    @Test
    fun withMovementSwitchedOffItIsThereAtOnce() {
        val solo = Solo()
        solo.comes(large)
        solo.at(still = true)
        assertEquals(home, solo.place)
        assertEquals(14f, solo.corner)
        assertFalse(solo.run(0.1))
    }

    /** It stays under the finger, and is a little smaller further down. Nothing else moves it meanwhile. */
    @Test
    fun aFingerTakesItAlong() {
        val solo = Solo()
        val whole = Rect(0f, 300f, 400f, 525f)
        solo.belongs(whole, 0f, 400f, seen = true, still = false)
        assertTrue(solo.there)
        solo.pull(Offset(10f, 60f))
        solo.pull(Offset(10f, 40f))
        assertEquals(Offset(20f, 100f), solo.pulled)
        assertFalse(solo.there)
        assertAt(whole.center + Offset(20f, 100f), 360f, solo.place)
        assertFalse("it's held", solo.run(0.2))
        assertAt(whole.center + Offset(20f, 100f), 360f, solo.place)
        // Never much smaller, and not at all further up.
        solo.pull(Offset(0f, 700f))
        assertEquals(280f, solo.place.width, 0.01f)
        solo.pull(Offset(0f, -900f))
        assertAt(whole.center + Offset(20f, -100f), 400f, solo.place)
    }

    /** With the finger's speed: first it still goes on, then it turns round. */
    @Test
    fun letGoItGoesBack() {
        val solo = Solo()
        val whole = Rect(0f, 300f, 400f, 525f)
        solo.belongs(whole, 0f, 400f, seen = true, still = false)
        solo.pull(Offset(0f, 50f))
        solo.letGo(Offset(0f, 900f))
        assertEquals(Offset.Zero, solo.pulled)
        val ways = mutableListOf(solo.place.top)
        solo.run(0.5) { ways += solo.place.top }
        assertTrue("$ways", ways[2] > ways[0] + 5 && ways.last() < ways[0])
        solo.run(3.0)
        assertEquals(whole, solo.place)
        assertTrue(solo.there)
        // Somebody takes it again: that counts from there.
        solo.pull(Offset(0f, 30f))
        assertEquals(Offset(0f, 30f), solo.pulled)
    }

    /** Pulled far enough, it goes from there to where it's shown next. */
    @Test
    fun pulledAwayItGoesOnFromThere() {
        val solo = Solo()
        solo.belongs(Rect(0f, 300f, 400f, 525f), 0f, 400f, seen = true, still = false)
        solo.pull(Offset(30f, 200f))
        val pulled = solo.place
        solo.letGo(Offset.Zero)
        solo.at()
        assertEquals(pulled, solo.place)
        assertEquals(pulled, solo.spot?.place)
        solo.run(3.0)
        assertEquals(home, solo.place)
    }

    private fun assertAt(middle: Offset, wide: Float, place: Rect) {
        assertEquals("$place", middle.x, place.center.x, 0.01f)
        assertEquals("$place", middle.y, place.center.y, 0.01f)
        assertEquals("$place", wide, place.width, 0.01f)
        assertEquals("$place", wide * 225 / 400, place.height, 0.01f)
    }

    /** The page is closed: the next time it's just there. */
    @Test
    fun whereNothingWasItIsThereAtOnce() {
        val solo = Solo()
        solo.comes(large)
        solo.at()
        solo.run(0.1)
        solo.comes(null)
        assertNull(solo.spot)
        solo.at()
        assertEquals(home, solo.place)
    }
}
