package xyz.t3500000.tether

import org.junit.Assert.assertEquals
import org.junit.Test

class PickedTest {
    @Test
    fun whatHasANameKeepsIt() {
        assertEquals("IMG_2041.jpg", Picked.nameFor("IMG_2041.jpg", "image/jpeg", "jpg"))
        assertEquals("packing list.pdf", Picked.nameFor("packing list.pdf", "application/pdf", "pdf"))
        // A document called by a number was called so by somebody.
        assertEquals("2026.pdf", Picked.nameFor("2026.pdf", "application/pdf", "pdf"))
        assertEquals("no ending", Picked.nameFor("no ending", "image/png", "png"))
    }

    @Test
    fun aNumberIsNoName() {
        assertEquals("Picture.jpg", Picked.nameFor("1000000024.jpg", "image/jpeg", "jpg"))
        assertEquals("Video.mp4", Picked.nameFor("26.mp4", "video/mp4", "mp4"))
        assertEquals("Picture.png", Picked.nameFor("7", "image/png", "png"))
    }

    @Test
    fun whatHasNoneGetsOne() {
        assertEquals("Picture.gif", Picked.nameFor(null, "image/gif", "gif"))
        assertEquals("Video.webm", Picked.nameFor(null, "video/webm", "webm"))
        assertEquals("File.pdf", Picked.nameFor(null, "application/pdf", "pdf"))
        assertEquals("File", Picked.nameFor(null, "application/octet-stream", null))
    }
}
