package xyz.t3500000.tether.ui

import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** What a call's small window shrinks from, and what's there until it has a picture of its own. */
class CallVideoTest {
    private val phone = IntSize(1080, 2400)

    @Test
    fun ofItsShapeItsAllOfIt() {
        assertEquals(IntRect(20, 700, 1060, 1285), cutOut(IntRect(20, 700, 1060, 1285), 1040 / 585f, phone))
    }

    @Test
    fun whatsTooMuchIsLeftOutOnBothSides() {
        // A wide camera in an upright tile, and an upright one in a wide tile.
        assertEquals(IntRect(40, 1019, 1040, 1582), cutOut(IntRect(40, 300, 1040, 2300), 16 / 9f, phone))
        assertEquals(IntRect(919, 40, 1482, 1040), cutOut(IntRect(200, 40, 2200, 1040), 9 / 16f, IntSize(2400, 1080)))
    }

    @Test
    fun aSmallOneComesWithWhatsAroundIt() {
        // One of three on their line.
        assertEquals(IntRect(74, 910, 1007, 1435), cutOut(IntRect(270, 910, 810, 1435), 16 / 9f, phone))
        // In a corner it stays inside.
        assertEquals(IntRect(0, 0, 648, 365), cutOut(IntRect(10, 10, 170, 130), 16 / 9f, phone))
        assertEquals(IntRect(432, 1752, 1080, 2400), cutOut(IntRect(910, 2270, 1070, 2390), 1f, phone))
    }

    @Test
    fun theLastPictureLiesWhereTheNextWillBe() {
        val wide = 16 / 9f
        // From a square tile, into the small window: the middle of what it'll show.
        assertSize(360f, 360f, partOf(1f, wide, Size(640f, 360f), fit = false))
        // From an upright tile, on the whole of a phone held upright.
        assertSize(1080 / wide * 0.75f, 1080 / wide, partOf(0.75f, wide, Size(1080f, 2400f), fit = true))
        // From there into a tile: what was seen of it is more than there's room for.
        assertSize(400 * wide, 400f, partOf(wide, wide, Size(400f, 400f), fit = false))
        // An upright video that lost its top and bottom in a square tile, in one like it.
        assertSize(400f, 400f, partOf(1f, 9 / 16f, Size(400f, 400f), fit = false))
        assertSize(225f, 225f, partOf(1f, 9 / 16f, Size(400f, 400f), fit = true))
        // Not known yet: as it was.
        assertSize(800 / 3f, 200f, partOf(4 / 3f, null, Size(400f, 200f), fit = true))
    }

    private fun assertSize(width: Float, height: Float, size: Size) {
        assertEquals(width, size.width, 0.1f)
        assertEquals(height, size.height, 0.1f)
    }

    @Test
    fun itHasTheWindowsShapeAndIsInsideAndLargeEnough() {
        // Android asks for all of that. It isn't told how large the small window
        // will be, only that it's about 0.55 of the display's shorter side at most.
        for (window in listOf(phone, IntSize(2400, 1080), IntSize(1600, 2560), IntSize(1080, 1200))) {
            for (shape in listOf(0.45f, 9 / 16f, 0.75f, 1f, 4 / 3f, 16 / 9f, 2.3f)) {
                for ((wide, high) in listOf(1005 to 748, 540 to 525, 480 to 360, 160 to 120, 300 to 900, 1080 to 1080)) {
                    for ((x, y) in listOf(0 to 0, 30 to 90, window.width - wide to window.height - high)) {
                        val cut = cutOut(IntRect(x, y, x + wide, y + high), shape, window)
                        val said = "$wide x $high at $x $y of $window as $shape: $cut"
                        assertEquals(said, shape, cut.width / cut.height.toFloat(), 0.006f)
                        assertTrue(said, cut.left >= 0 && cut.top >= 0 && cut.right <= window.width && cut.bottom <= window.height)
                        assertTrue(said, maxOf(cut.width, cut.height) >= 0.59f * minOf(window.width, window.height))
                    }
                }
            }
        }
    }
}
