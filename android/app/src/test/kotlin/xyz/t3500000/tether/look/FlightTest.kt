package xyz.t3500000.tether.look

import androidx.compose.runtime.MonotonicFrameClock
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.Velocity
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** How a picture grows out of its place to the whole screen, and goes back into it. */
class FlightTest {
    private val room = Rect(0f, 0f, 1000f, 2000f)
    private val place = Rect(100f, 1200f, 500f, 1500f)

    /** Twice as fine as it's measured, as wide as high times 4/3. */
    private fun flight(origin: Origin?, still: Boolean = false) = Flight(still, 2f).also {
        it.origin = origin
        it.wide = 4 / 3f
    }

    private val inPlace = Origin(place, place, 26f, fills = true)

    /** Where all of the picture is on the screen, and what's to be seen of it. */
    private fun Flight.picture(at: Offset = Offset.Zero): Rect = lie(room, at).let { lie ->
        val there = whole(wide, room)
        Rect(there.topLeft * lie.scale + lie.move, there.size * lie.scale).translate(at)
    }

    private fun Flight.seen(): Rect? = lie(room, Offset.Zero).let { lie ->
        lie.cut?.let { Rect(Offset(it.left, it.top) * lie.scale + lie.move, Size(it.width, it.height) * lie.scale) }
    }

    /** Shows a picture after each of so many milliseconds, the last of them again and again, and calls that with every one. */
    private fun show(vararg takes: Int, picture: () -> Unit = {}, moves: suspend () -> Unit) {
        var now = 0
        var shown = 0
        val screen = object : MonotonicFrameClock {
            override suspend fun <R> withFrameNanos(onFrame: (frameTimeNanos: Long) -> R): R {
                check(shown < 1000) { "It never ends." }
                now += takes[minOf(shown++, takes.lastIndex)]
                return onFrame(now * 1_000_000L).also { picture() }
            }
        }
        runBlocking { withContext(screen) { moves() } }
    }

    private fun assertSame(one: Rect, other: Rect?) {
        for ((a, b) in listOf(one.left to other!!.left, one.top to other.top, one.right to other.right, one.bottom to other.bottom)) {
            assertEquals("$one and $other", a, b, 0.1f)
        }
    }

    @Test
    fun itSetsOutExactlyFromItsPlace() {
        val flight = flight(inPlace)
        assertSame(place, flight.picture())
        assertSame(place, flight.seen())
        val lie = flight.lie(room, Offset.Zero)
        assertEquals(26f, lie.cut!!.topLeftCornerRadius.x * lie.scale, 0.01f)
        assertEquals(0f, flight.dark, 0f)
    }

    @Test
    fun itsWindowMayBeginSomewhereElse() {
        assertSame(place, flight(inPlace).picture(Offset(0f, 80f)))
    }

    @Test
    fun aSmallSquareShowsTheMiddleOfIt() {
        val square = Rect(200f, 300f, 400f, 500f)
        val flight = flight(Origin(square, square, 10f, fills = true))
        assertSame(Rect(300 - 133.33f, 300f, 300 + 133.33f, 500f), flight.picture())
        assertSame(square, flight.seen())
    }

    @Test
    fun inAnAlbumItsWholeInTheMiddleOfItsPage() {
        val page = Rect(100f, 1000f, 500f, 1600f)
        val flight = flight(Origin(page, page, 26f, fills = false))
        assertSame(Rect(100f, 1150f, 500f, 1450f), flight.picture())
        assertSame(page, flight.seen())
    }

    @Test
    fun whatsUnderAnEdgeDoesntShow() {
        val seen = Rect(100f, 1300f, 500f, 1500f)
        val flight = flight(Origin(place, seen, 26f, fills = true))
        assertSame(place, flight.picture())
        assertSame(seen, flight.seen())
        val cut = flight.lie(room, Offset.Zero).cut!!
        assertEquals("It's cut off straight there.", 0f, cut.topLeftCornerRadius.x + cut.topRightCornerRadius.x, 0f)
        assertTrue(cut.bottomLeftCornerRadius.x > 0 && cut.bottomRightCornerRadius.x > 0)
    }

    @Test
    fun itComesToTheWholeScreenAndHasItThen() {
        val flight = flight(inPlace)
        show(8) {
            assertFalse(flight.arrived)
            flight.arrive()
        }
        assertTrue(flight.arrived)
        assertSame(Rect(0f, 625f, 1000f, 1375f), flight.picture())
        assertNull(flight.lie(room, Offset.Zero).cut)
        assertEquals(1f, flight.dark, 0f)
    }

    @Test
    fun aLatePictureMakesItWaitAndNotJump() {
        val flight = flight(inPlace)
        val tops = mutableListOf(flight.picture().top)
        show(8, 8, 8, 8, 150, 8, picture = { tops += flight.picture().top }) { flight.arrive() }
        val steps = tops.zipWithNext { a, b -> a - b }
        assertTrue("$steps", steps.all { it >= 0f && it < 575 * 0.2f })
    }

    @Test
    fun aFingerHasItAndItReturnsWhenItsLetGo() {
        val flight = flight(inPlace)
        show(8) { flight.arrive() }
        flight.pull(Offset(-30f, -80f))
        assertSame(Rect(-30f, 545f, 970f, 1295f), flight.picture())
        flight.pull(Offset(30f, 280f))
        assertSame("It's a little smaller, around its middle.", 0.9f, flight.picture().width / 1000)
        assertEquals(Offset(500f, 1200f), flight.picture().center)
        assertTrue(flight.dark < 0.8f)
        show(8) { flight.letGo(Velocity(0f, 500f)) }
        assertSame(Rect(0f, 625f, 1000f, 1375f), flight.picture())
        assertTrue(flight.arrived)
    }

    private fun assertSame(why: String, one: Float, other: Float) = assertEquals(why, one, other, 0.001f)

    @Test
    fun aFingerCatchesItOnTheWayToTheMiddle() {
        val flight = flight(inPlace)
        show(8) { flight.arrive() }
        flight.pull(Offset(0f, 200f))
        var pictures = 0
        show(8, picture = { if (++pictures == 5) flight.pull(Offset(0f, 7f)) }) { flight.letGo(Velocity.Zero) }
        assertEquals("It's stopped there.", 5, pictures - 1)
        assertTrue(flight.pulled.y > 50f)
    }

    @Test
    fun thrownItGoesOnAndThenBackIntoItsPlace() {
        val flight = flight(inPlace)
        show(8) { flight.arrive() }
        flight.pull(Offset(0f, 100f))
        val tops = mutableListOf(flight.picture().top)
        show(8, picture = { tops += flight.picture().top }) { flight.leave(Velocity(0f, 3000f), 1f, Offset.Zero) }
        assertTrue("As fast as the finger: $tops", abs(tops[2] - tops[0] - 24) < 16)
        assertSame(place, flight.picture())
        assertSame(place, flight.seen())
        assertEquals(0f, flight.dark, 0f)
        assertTrue(flight.leaving)
    }

    @Test
    fun whatWasZoomedIntoSetsOutFromThere() {
        val flight = flight(inPlace)
        show(8) { flight.arrive() }
        // As it's drawn: again only once something says that it's changed.
        val drawn by derivedStateOf { flight.picture() }
        assertSame(Rect(0f, 625f, 1000f, 1375f), drawn)
        val pictures = mutableListOf<Rect>()
        show(8, picture = { pictures += drawn }) { flight.leave(Velocity.Zero, 2f, Offset(100f, -50f)) }
        assertSame(Rect(500 - 1000f + 100, 1000 - 750f - 50, 500 + 1000f + 100, 1000 + 750f - 50), pictures.first())
        assertSame(place, flight.picture())
    }

    @Test
    fun withoutAPlaceToBeSeenItFades() {
        val flight = flight(null)
        assertSame(Rect(0f, 625f, 1000f, 1375f), flight.picture())
        show(8) { flight.arrive() }
        flight.pull(Offset(0f, 200f))
        val tops = mutableListOf(flight.picture().top)
        show(8, picture = { tops += flight.picture().top }) { flight.leave(Velocity(0f, 2000f), 1f, Offset.Zero) }
        assertTrue("It goes on where it was going: $tops", tops.zipWithNext().all { (a, b) -> b >= a })
        assertEquals(0f, flight.out, 0f)
    }

    @Test
    fun withoutAnimationsItsThereAtOnce() {
        val flight = flight(inPlace, still = true)
        assertTrue(flight.arrived)
        assertEquals(1f, flight.dark, 0f)
        assertNull(flight.lie(room, Offset.Zero).cut)
    }

    @Test
    fun whatMakesItGo() {
        assertTrue("Far enough", goesAway(120f, 0f, 100f))
        assertTrue("and up as well", goesAway(-120f, 0f, 100f))
        assertFalse("Not far", goesAway(60f, 0f, 100f))
        assertTrue("but thrown", goesAway(60f, 900f, 100f))
        assertTrue(goesAway(-60f, -900f, 100f))
        assertFalse("Far, and on its way back to the middle", goesAway(120f, -500f, 100f))
    }
}
