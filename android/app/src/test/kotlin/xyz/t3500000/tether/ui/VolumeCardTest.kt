package xyz.t3500000.tether.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Test

/** Where the card is that sets how loud somebody is. */
class VolumeCardTest {
    private val size = Size(280f, 160f)

    private fun place(x: Float, y: Float, room: Rect = Rect(10f, 10f, 390f, 790f)) = CardPlace(Rect(Offset(x, y), Size(32f, 32f)), room, 8f)

    @Test
    fun underWhatItsAboutOrOverIt() {
        assertEquals(Offset(60f, 140f), place(184f, 100f).at(size))
        assertEquals("at the right edge", Offset(110f, 140f), place(357f, 100f).at(size))
        assertEquals(Offset(10f, 140f), place(16f, 100f).at(size))
        assertEquals("there's no room under it", Offset(60f, 532f), place(184f, 700f).at(size))
        assertEquals("nor over it", Offset(69f, 30f), place(100f, 100f, Rect(69f, 10f, 249f, 190f)).at(size))
        assertEquals("nor anywhere", Offset(69f, 10f), place(100f, 100f, Rect(69f, 10f, 249f, 150f)).at(size))
    }

    @Test
    fun itLeavesTheButtonInSight() {
        val sideways = Rect(10f, 10f, 790f, 362f)
        assertEquals(310f, place(0f, 12f, sideways).most(200f))
        assertEquals("over it there's more", 302f, place(0f, 320f, sideways).most(200f))
        assertEquals("all there is, if there's little on either side", 352f, place(0f, 170f, sideways).most(200f))
    }
}
