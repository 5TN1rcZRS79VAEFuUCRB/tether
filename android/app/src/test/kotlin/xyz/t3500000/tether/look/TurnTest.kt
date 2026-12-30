package xyz.t3500000.tether.look

import androidx.compose.runtime.MonotonicFrameClock
import java.util.concurrent.CancellationException
import kotlin.math.abs
import kotlin.math.min
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** How a page comes in over another, and goes back. */
class TurnTest {
    private fun places(vararg pages: String) = listOf(Place(null, 0)) + pages.mapIndexed { at, page -> Place(page, at + 1) }

    private val list = places()
    private val chat = places("chat")
    private val details = places("chat", "details")

    /** A screen that shows a picture after so many milliseconds each, the last of them again and again. */
    private class Screen(private val turn: Turn, private vararg val takes: Int, private val most: Int = 1000) : MonotonicFrameClock {
        /** How much of the page there was in each, and when. */
        val seen = mutableListOf<Pair<Int, Float>>()
        private var now = 0

        override suspend fun <R> withFrameNanos(onFrame: (frameTimeNanos: Long) -> R): R {
            if (seen.size == most) throw CancellationException("Something else came.")
            now += takes[min(seen.size, takes.lastIndex)]
            return onFrame(now * 1_000_000L).also { seen += now to turn.part }
        }
    }

    private fun Turn.show(vararg takes: Int, most: Int = 1000) = Screen(this, *takes, most = most).also { screen ->
        runCatching { runBlocking { withContext(screen) { run() } } }
    }.seen

    /** The greatest way it goes from one picture to the next. */
    private fun List<Pair<Int, Float>>.leap() = zipWithNext { (_, one), (_, two) -> abs(two - one) }.max()

    @Test
    fun aPageComesInFastAndEndsGently() {
        val turn = Turn(list)
        turn.go(chat, still = false)
        assertEquals("both are there from the start on", listOf(chat.last(), list.last()), listOf(turn.upper, turn.lower))
        assertEquals(0f, turn.part)
        val seen = turn.show(8)
        val begins = seen.last { it.second == 0f }.first
        fun at(time: Int) = seen.first { it.first >= begins + time }.second
        assertTrue("${at(100)} of it is there after 100 ms", at(100) in 0.5f..0.7f)
        assertTrue("${at(200)} after 200", at(200) in 0.85f..0.95f)
        assertTrue("${at(330)} after 330", at(330) > 0.98f)
        assertTrue("never back, nor beyond", seen.zipWithNext().all { (one, two) -> two.second in one.second..1f })
        assertEquals("nothing's left of the way", listOf(null, null), listOf(turn.upper, turn.lower))
        assertEquals(1f, turn.part)
        assertFalse(turn.moving)
    }

    @Test
    fun itGoesBackALittleFasterThanItCame() {
        val turn = Turn(chat)
        val came = Turn(list).apply { go(chat, still = false) }.show(8)
        turn.go(list, still = false)
        assertEquals("the one that leaves is over the other", listOf(chat.last(), list.last()), listOf(turn.upper, turn.lower))
        val went = turn.show(8)
        assertTrue(went.size < came.size)
        assertEquals(list, turn.there)
    }

    /** What's new on the screen takes a moment to be drawn. If the clock ran meanwhile, half the way would be over by then. */
    @Test
    fun itStartsOnceWhatsNewIsDrawn() {
        val turn = Turn(list)
        turn.go(chat, still = false)
        val seen = turn.show(200, 150, 60, 8)
        assertEquals(listOf(0f, 0f, 0f), seen.take(3).map { it.second })
        assertTrue("${seen.leap()}", seen.leap() < 0.1f)
    }

    @Test
    fun aLatePictureMakesItWaitAndNotJump() {
        fun leap(vararg takes: Int): Float {
            val turn = Turn(list)
            turn.go(chat, still = false)
            return turn.show(*takes).leap()
        }
        val smooth = leap(8)
        val late = leap(8, 8, 8, 8, 8, 120, 8, 8, 300, 8)
        assertTrue("$late, where it's $smooth without", late < 0.2f && late > smooth)
    }

    @Test
    fun goingBackOnTheWayTurnsItAround() {
        val turn = Turn(list)
        turn.go(chat, still = false)
        turn.show(8, most = 12)
        val part = turn.part
        assertTrue("$part", part in 0.1f..0.9f)
        turn.go(list, still = false)
        assertEquals("it stays where it is", part, turn.part)
        assertEquals(chat.last(), turn.upper)
        val seen = turn.show(8)
        // It still went the other way.
        assertTrue(seen[1].second > part)
        assertTrue("${seen.leap()}", seen.leap() < 0.12f)
        assertEquals(list, turn.there)
    }

    @Test
    fun aFingerTakesItAlong() {
        val turn = Turn(chat)
        turn.pull(0.1f)
        assertEquals("the one under it is there, as it was left", setOf(chat.last(), list.last()), turn.there.toSet())
        assertEquals(chat.last(), turn.top)
        turn.pull(0.3f)
        assertEquals(0.7f, turn.part, 1e-6f)
        // Given up: it goes back to where it was.
        val back = turn.show(8)
        assertTrue(back.first().second < 0.75f)
        assertEquals(1f, turn.part)
        assertNull(turn.upper)
        assertEquals(chat, listOf(Place(null, 0)) + turn.there.filter { it.page != null })
        // Let go: it leaves from there, as fast as the finger was.
        turn.pull(0.2f)
        turn.pull(0.4f)
        turn.go(list, still = false)
        assertEquals(0.6f, turn.part, 1e-6f)
        val away = turn.show(8)
        assertTrue(away[1].second < 0.58f)
        assertEquals(list, turn.there)
        assertEquals(list.last(), turn.top)
    }

    @Test
    fun withoutAnimationsItsJustThere() {
        val turn = Turn(list)
        turn.go(chat, still = true)
        assertNull(turn.upper)
        assertEquals(1f, turn.part)
        assertEquals(chat.last(), turn.top)
        assertTrue(turn.show(8).isEmpty())
        turn.go(list, still = true)
        assertEquals(list, turn.there)
    }

    @Test
    fun whatsUnderneathStaysUntilItsGone() {
        val turn = Turn(list)
        for (pages in listOf(chat, details)) {
            turn.go(pages, still = false)
            turn.show(8)
        }
        assertEquals("the list and the chat are only covered", details.toSet(), turn.there.toSet())
        // Straight to another chat, from there.
        val other = places("another chat")
        turn.go(other, still = false)
        assertEquals(setOf(other.last(), details.last(), list.last()), turn.there.toSet())
        turn.show(8)
        assertEquals(other.toSet(), turn.there.toSet())
    }

    @Test
    fun aPageKnowsWhenItMayDoMore() {
        val turn = Turn(list)
        val under = PageNow(turn, list.last(), null)
        val over = PageNow(turn, chat.last(), null)
        assertTrue(under.rests)
        turn.go(chat, still = false)
        assertTrue("what's new is drawn before it moves", over.open && !over.rests)
        assertFalse(under.onTop || under.open)
        turn.show(8, most = 10)
        assertFalse("on its way", over.rests)
        turn.show(8)
        assertTrue(over.open && over.rests)
        assertFalse(under.open || under.rests)
        // One that's inside another has to wait for that, too.
        val inside = Turn(places())
        val page = PageNow(inside, places().last(), over)
        assertTrue(page.rests)
        turn.pull(0.2f)
        assertTrue(page.onTop)
        assertFalse(page.rests)
        turn.go(list, still = false)
        assertFalse(page.onTop)
    }

    @Test
    fun somethingPushedGoesOnFirst() {
        val still = Glide(0.5f).apply { step(20f, 0.016f) }
        val pushed = Glide(0.5f, speed = 4f).apply { step(20f, 0.016f) }
        assertTrue(still.away < 0.5f && pushed.away > 0.5f)
        repeat(60) { pushed.step(20f, 0.016f) }
        assertEquals(0f, pushed.away, 1e-3f)
    }
}
