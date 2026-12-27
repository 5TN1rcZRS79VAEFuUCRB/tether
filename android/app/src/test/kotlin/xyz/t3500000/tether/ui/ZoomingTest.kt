package xyz.t3500000.tether.ui

import androidx.compose.ui.geometry.Offset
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
