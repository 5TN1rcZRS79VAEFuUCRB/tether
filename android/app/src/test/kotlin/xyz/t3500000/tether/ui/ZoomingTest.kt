package xyz.t3500000.tether.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Where a picture is while it's zoomed into. */
class ZoomingTest {
    private val screen = IntSize(1000, 2000)

    /** Where a point of the picture is, both from the middle. */
    private fun Zoom.placeOf(point: Offset) = point * scale + offset

    private fun assertAt(x: Float, y: Float, there: Offset) {
        assertEquals("$there", x, there.x, 0.01f)
        assertEquals("$there", y, there.y, 0.01f)
    }

    @Test
    fun whatsUnderTheFingersStaysThere() {
        val zoom = Zoom()
        val fingers = Offset(200f, -300f)
        zoom.to(2f, fingers, screen)
        assertAt(200f, -300f, zoom.placeOf(fingers))
        // Further in, elsewhere: what's there now is under them then too.
        val others = Offset(-100f, 400f)
        val under = (others - zoom.offset) / zoom.scale
        zoom.to(3f, others, screen)
        assertAt(-100f, 400f, zoom.placeOf(under))
    }

    @Test
    fun itGoesAlongWithTheFingersUntilItsEdge() {
        val zoom = Zoom()
        zoom.to(2f, Offset.Zero, screen)
        zoom.to(2f, Offset.Zero, screen, pan = Offset(120f, -40f))
        assertAt(120f, -40f, zoom.offset)
        zoom.to(2f, Offset.Zero, screen, pan = Offset(5000f, -5000f))
        assertAt(500f, -1000f, zoom.offset)
    }

    @Test
    fun nothingButThePictureComesIntoView() {
        // As wide as the screen and 500 high: three times that is still less than the screen's height.
        val wide = Zoom().apply { shape = 2f }
        wide.to(3f, Offset(0f, 100f), screen, pan = Offset(5000f, 5000f))
        assertAt(1000f, 0f, wide.offset)
        // Six times isn't: 3000 high, and 500 of that on each side of the screen.
        wide.to(6f, Offset.Zero, screen, pan = Offset(0f, 5000f))
        assertEquals(500f, wide.offset.y, 0.01f)
        // As high as the screen and 200 wide.
        val high = Zoom().apply { shape = 0.1f }
        high.to(4f, Offset.Zero, screen, pan = Offset(5000f, 5000f))
        assertAt(0f, 3000f, high.offset)
    }

    /** A picture that's larger than its place: what's cut off can be looked at too, but only once it's zoomed into. */
    @Test
    fun whatsCutOffComesIntoViewLittleByLittle() {
        // As high as the screen, 1200 wide: 100 are cut off on each side.
        val zoom = Zoom().apply { shape = 0.6f; covers = true }
        zoom.to(1f, Offset.Zero, screen, pan = Offset(5000f, 5000f))
        assertAt(0f, 0f, zoom.offset)
        zoom.to(1.5f, Offset.Zero, screen, pan = Offset(5000f, 0f))
        assertEquals(550 * 1.5f - 500, zoom.offset.x, 0.01f)
        zoom.to(2f, Offset.Zero, screen, pan = Offset(5000f, 5000f))
        assertAt(700f, 1000f, zoom.offset)
        // As wide as the screen, 2500 high: 200 are cut off at the top, and 300 at the bottom.
        val high = Zoom().apply { shape = 0.4f; covers = true }
        high.to(2f, Offset.Zero, screen, pan = Offset(0f, 5000f))
        assertAt(0f, 1200 * 2f - 1000, high.offset)
        high.to(2f, Offset.Zero, screen, pan = Offset(0f, -10000f))
        assertAt(0f, 1000 - 1300 * 2f, high.offset)
    }

    /** What lies in the middle of the display, on one with 2.5 pixels for each dp. */
    @Test
    fun itsPlaceIsWhereItIsToBeSeen() {
        val place = Rect(0f, 300f, 400f, 500f)
        val zoom = Zoom()
        assertEquals(place, zoom.of(place, 2.5f))
        zoom.to(2f, Offset.Zero, screen, pan = Offset(100f, -250f))
        assertEquals(Rect(-160f, 100f, 640f, 500f), zoom.of(place, 2.5f))
    }

    @Test
    fun facesStayInSight() {
        assertEquals(Rect(-100f, 0f, 1100f, 2000f), covering(0.6f, Size(1000f, 2000f)))
        assertEquals(Rect(0f, -200f, 1000f, 2300f), covering(0.4f, Size(1000f, 2000f)))
        assertEquals(Rect(0f, 0f, 1000f, 2000f), covering(0.5f, Size(1000f, 2000f)))
    }

    @Test
    fun itsNeverSmallerThanTheWholeNorEndlesslyLarge() {
        val zoom = Zoom()
        zoom.to(4f, Offset(400f, 400f), screen)
        assertTrue(zoom.zoomed)
        zoom.to(0.2f, Offset(400f, 400f), screen)
        assertFalse(zoom.zoomed)
        assertAt(0f, 0f, zoom.offset)
        zoom.to(100f, Offset.Zero, screen)
        assertEquals(8f, zoom.scale, 0f)
        zoom.reset()
        assertFalse(zoom.zoomed)
        assertAt(0f, 0f, zoom.offset)
    }
}
