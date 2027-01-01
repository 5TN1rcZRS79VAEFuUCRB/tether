package xyz.t3500000.tether.ui

import androidx.compose.runtime.AbstractApplier
import androidx.compose.runtime.Composition
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Recomposer
import androidx.compose.runtime.key
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import kotlin.coroutines.EmptyCoroutineContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import xyz.t3500000.tether.core.CallDisplay
import xyz.t3500000.tether.core.CallPane
import xyz.t3500000.tether.core.CallPanes
import xyz.t3500000.tether.core.PaneKind
import xyz.t3500000.tether.look.Line
import xyz.t3500000.tether.look.Spot
import xyz.t3500000.tether.look.hueAt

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

    /** Whoever answers finds them there already, as on the page that rang. Your own picture wouldn't be large for more than a moment. */
    @Test
    fun whoeverAnswersSeesThemOnTheLineFirst() {
        assertFalse(look(0, off("bob")).pictures)
        assertFalse(look(1000, dark("bob")).pictures)
        assertTrue(look(1200, Eyes.Eye("bob", 1.7f)).pictures)
    }

    /** Without a picture of theirs it's the same after a while. */
    @Test
    fun theirCameraIsntWaitedForForEver() {
        assertEquals(3000L, look(0, dark("bob")).until)
        assertTrue(look(3000, dark("bob")).pictures)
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

    private val hue = hueAt(0)
    private val display = Size(400f, 800f)

    private fun pane(kind: PaneKind, top: Double, high: Double) = CallPane(kind, 0.0, top, 400.0, high)

    /** Bob, you, and what Bob shares. */
    private fun CallPage.pictures(vararg ids: String = arrayOf("bob", "you", SCREEN)) = stage.set(
        display, ids.map { it to hue },
        CallPanes(
            listOf(pane(PaneKind.FILLING, 260.0, 260.0), pane(PaneKind.SMALL, 540.0, 260.0)), pane(PaneKind.FILLING, 40.0, 212.0),
            emptyList(), emptyList(), emptyList(), null,
        ),
        still = true,
    )

    private fun CallPage.line() = strip.line.set(
        Size(400f, 100f), listOf(Line.Tied("bob") to Line.Seat(Offset(100f, 50f), 50f), Line.Tied("you") to Line.Seat(Offset(300f, 50f), 50f)),
        calm = true,
    )

    /** Whoever is shown in another way goes on from where they were, and so does a shared screen. */
    @Test
    fun aSharedScreenGoesAlongWithEverybody() {
        val page = CallPage()
        assertTrue("the page wasn't there", page.over(Way.PICTURES).isEmpty())
        page.pictures()
        val below = Rect(8f, 300f, 392f, 516f)
        page.over(Way.STRIP).let {
            assertEquals(setOf("bob", "you", SCREEN), it.keys)
            assertEquals(Rect(0f, 40f, 400f, 252f), it.getValue(SCREEN).place)
        }
        page.line()
        page.screen.belongs(below, 14f, 400f, seen = true, still = false)
        assertEquals("it isn't there yet", 40f, page.screen.place.top)
        assertTrue("nothing is new", page.over(Way.STRIP).isEmpty())
        assertEquals("nor does it begin again", 40f, page.screen.place.top)

        // And back, from wherever it is by then.
        page.screen.belongs(below, 14f, 400f, seen = true, still = true)
        page.over(Way.PICTURES).let {
            assertEquals(setOf("bob", "you", SCREEN), it.keys)
            assertEquals(below, it.getValue(SCREEN).place)
        }
        assertTrue("everybody begins there", page.stage.panes.isEmpty())
    }

    /** Nobody has seen anything of it yet, so there's nothing that could go on. */
    @Test
    fun aSharedScreenWithoutAPictureIsJustThere() {
        val page = CallPage()
        page.over(Way.STRIP)
        page.line()
        page.screen.belongs(Rect(8f, 300f, 392f, 516f), 14f, 400f, seen = false, still = false)
        assertEquals(setOf("bob", "you"), page.over(Way.PICTURES).keys)
        // It's shared for the first time once everybody is on the line.
        val later = CallPage()
        later.over(Way.LINE)
        later.over(Way.STRIP)
        later.screen.belongs(Rect(8f, 300f, 392f, 516f), 14f, 400f, seen = true, still = false)
        assertEquals(300f, later.screen.place.top)
    }

    private val whole = Rect(0f, 294f, 400f, 506f)

    /** There it's alone: nobody else has a place they could go on from. */
    @Test
    fun aSharedScreenGoesOntoTheWholeDisplayAndBack() {
        val page = CallPage()
        page.over(Way.PICTURES)
        page.pictures()
        val among = Rect(0f, 40f, 400f, 252f)
        assertEquals(among, page.over(Way.FULL)[SCREEN]?.place)
        page.screen.belongs(whole, 0f, 400f, seen = true, still = false)
        assertEquals("it isn't there yet", among, page.screen.place)
        page.screen.belongs(whole, 0f, 400f, seen = true, still = true)
        page.over(Way.PICTURES).let {
            assertEquals(setOf(SCREEN), it.keys)
            assertEquals(whole, it.getValue(SCREEN).place)
        }
        assertTrue("everybody begins there", page.stage.panes.isEmpty())
    }

    /** By itself in both, it only goes somewhere else from now on, as fast as it just was. */
    @Test
    fun fromTheLineToTheWholeDisplayItJustGoesOn() {
        val page = CallPage()
        val below = Rect(8f, 300f, 392f, 516f)
        page.over(Way.STRIP)
        page.line()
        page.screen.belongs(below, 14f, 400f, seen = true, still = false)
        page.over(Way.FULL)
        page.screen.belongs(whole.translate(0f, -200f), 0f, 400f, seen = true, still = false)
        assertEquals(below, page.screen.place)
        repeat(6) { page.screen.step(1 / 60f) }
        val there = page.screen.place.top
        assertTrue("$there", there < 290)
        // Back again at once: it turns round, and doesn't stop first.
        assertEquals(there, page.over(Way.STRIP).getValue(SCREEN).place.top)
        page.screen.belongs(below, 14f, 400f, seen = true, still = false)
        assertEquals(there, page.screen.place.top)
        page.screen.step(1 / 60f)
        assertTrue("${page.screen.place.top}", page.screen.place.top < there - 1)
    }

    /** One way goes and another one comes, as on the page: there each of them tells [CallPage.over] what it shows once it's there. */
    private class Ways(private val page: CallPage, private val lies: ((Rect) -> Rect) -> Unit) {
        private object Nothing : AbstractApplier<Unit>(Unit) {
            override fun insertTopDown(index: Int, instance: Unit) {}
            override fun insertBottomUp(index: Int, instance: Unit) {}
            override fun remove(index: Int, count: Int) {}
            override fun move(from: Int, to: Int, count: Int) {}
            override fun onClear() {}
        }

        /** What's zoomed into, 2.5 pixels for each dp. */
        val zoom = Zoom()
        private val all = Composition(Nothing, Recomposer(EmptyCoroutineContext))

        /** Where everybody is who was shown in [before], or in none, now that it's [now]. */
        fun show(now: Way, before: Way? = null, zooms: Boolean = true): Map<String, Spot> {
            var spots = emptyMap<String, Spot>()
            all.setContent {
                CompositionLocalProvider(LocalDensity provides Density(2.5f)) {
                    for (way in listOfNotNull(now, before)) key(way) {
                        if (way == (before ?: now) && zooms) zoom.LetsGo(goes = way != now, lies)
                        DisposableEffect(way == now) {
                            if (way == now) spots = page.over(way)
                            onDispose {}
                        }
                    }
                }
            }
            return spots
        }
    }

    /** It goes on from where it was to be seen, in whichever way, also onto the whole display. */
    @Test
    fun zoomedIntoItGoesOnFromThere() {
        for ((before, next) in listOf(Way.FULL to Way.PICTURES, Way.FULL to Way.STRIP, Way.STRIP to Way.FULL, Way.STRIP to Way.PICTURES)) {
            val page = CallPage()
            val ways = Ways(page) { page.screen.lies(it(page.screen.place)) }
            page.over(Way.LINE)
            ways.show(before)
            page.screen.belongs(whole, 0f, 400f, seen = true, still = true)
            ways.zoom.to(1.5f, Offset.Zero, IntSize(1000, 2000), pan = Offset(-150f, 75f))
            ways.show(before)
            assertEquals("as long as nothing else comes, it's where it was", whole, page.screen.place)
            val seen = whole.inflate(100f, 53f).translate(-60f, 30f)
            assertEquals("$before $next", seen, ways.show(next, before)[SCREEN]?.place)
            // It's been there for long when the other way is finally gone.
            page.screen.belongs(whole, 14f, 400f, seen = true, still = true)
            ways.show(next, zooms = false)
            assertEquals("only once", whole, page.screen.place)
        }
    }

    /** Nobody is zoomed into any more once there's somebody else to see. */
    @Test
    fun whoeverIsZoomedIntoMakesRoomFromThere() {
        val page = CallPage()
        val ways = Ways(page) { page.stage.lies("bob", it) }
        ways.show(Way.PICTURES)
        page.pictures()
        val place = page.stage.pane("bob")!!.place
        ways.zoom.to(2f, Offset.Zero, IntSize(1000, 2000), pan = Offset(100f, 0f))
        ways.show(Way.PICTURES)
        assertEquals(place, page.stage.pane("bob")!!.place)
        ways.show(Way.PICTURES, zooms = false)
        val seen = ways.zoom.of(place, 2.5f)
        assertNotEquals(place, seen)
        assertEquals(seen, page.stage.pane("bob")!!.place)
        page.stage.step(1 / 60f)
        val next = page.stage.pane("bob")!!.place
        assertTrue("$next goes on from there", next.width < seen.width && next.width > seen.width * 0.9f)
    }

    private fun Rect.inflate(across: Float, down: Float) = Rect(left - across, top - down, right + across, bottom + down)

    /** As long as the buttons are there, a name or another button would lie under them. */
    @Test
    fun nothingIsUnderTheButtons() {
        val size = Size(400f, 860f)
        val display = CallDisplay(400.0, 860.0, 30.0, 0.0, 0.0, head = 108.0, foot = 130.0)
        fun pane(kind: PaneKind, top: Double) = CallPane(kind, 0.0, top, 400.0, 860 - top)
        assertFalse(pane(PaneKind.FILLING, 430.0).buried(size, display))
        assertFalse("there's just room for a name", pane(PaneKind.FILLING, 692.0).buried(size, display))
        assertTrue(pane(PaneKind.FILLING, 693.0).buried(size, display))
        assertFalse("those have a place of their own", pane(PaneKind.SMALL, 740.0).buried(size, display))
        assertFalse(pane(PaneKind.ROUND, 740.0).buried(size, display))
    }

    @Test
    fun aPageThatWasClosedBeginsAnew() {
        val page = CallPage()
        page.rang = true
        page.over(Way.PICTURES)
        page.pictures()
        page.over(Way.STRIP)
        page.gone()
        assertFalse(page.rang)
        assertTrue(page.over(Way.STRIP).isEmpty())
        page.screen.belongs(Rect(8f, 300f, 392f, 516f), 14f, 400f, seen = true, still = false)
        assertEquals(300f, page.screen.place.top)
    }

    /** The page that rings and the one of the call are the same one. */
    @Test
    fun whoeverRangStaysOnTheLine() {
        val page = CallPage()
        page.over(Way.LINE)
        page.line.line.set(
            display, listOf(Line.Tied("bob") to Line.Seat(Offset(200f, 250f), 120f), Line.Tied("you") to Line.Seat(Offset(200f, 550f), 120f)),
        )
        assertTrue("nobody comes from anywhere", page.over(Way.LINE).isEmpty())
        assertEquals(2, page.line.line.spots().size)
        // And their first picture comes out of their face.
        assertEquals(setOf("bob", "you"), page.over(Way.PICTURES).keys)
    }

    /** What goes only shows who isn't shown in the new way: else there'd be two of them. */
    @Test
    fun nobodyIsThereTwice() {
        val page = CallPage()
        val goes = Shows(page, Way.LINE, goes = true, setOf("bob", SCREEN))
        assertTrue(goes.taken("bob") && goes.taken(SCREEN))
        assertFalse("there's no other place for them", goes.taken("kim"))
        assertFalse("here they are", Shows(page, Way.PICTURES, goes = false, setOf("bob")).taken("bob"))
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

    /** A wide screen ends above everybody. A phone's goes down to where you are. */
    @Test
    fun theButtonsOfASharedScreenCoverNobody() {
        val size = Size(88f, 40f)
        val you = Rect(322f, 745f, 397f, 820f)
        fun at(place: Rect, vararg small: Rect) = buttonsAt(place, size, head = 108f, low = 790f, small.toList())
        assertEquals(Offset(304f, 230f), at(Rect(0f, 47f, 400f, 278f), you))
        val phones = Rect(30f, 47f, 370f, 783f)
        assertEquals("not as far down as the screen's corner", Offset(274f, 735f), at(phones))
        assertEquals("it may go on under the buttons", Offset(274f, 742f), at(phones.copy(bottom = 860f)))
        assertEquals("beside you", Offset(226f, 735f), at(phones, you))
        // With everybody else on the line there's only room above them.
        val kim = Rect(40f, 750f, 90f, 825f)
        val sam = Rect(180f, 740f, 230f, 815f)
        assertEquals(Offset(274f, 697f), at(phones, you, kim, sam))
        // You're up there, on a wide one.
        val high = Rect(300f, 118f, 386f, 247f)
        assertEquals(Offset(204f, 230f), at(Rect(0f, 47f, 400f, 278f), high))
        assertEquals("there's no better place", Offset(304f, 230f), at(Rect(0f, 47f, 400f, 278f), high, Rect(150f, 118f, 236f, 247f)))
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
