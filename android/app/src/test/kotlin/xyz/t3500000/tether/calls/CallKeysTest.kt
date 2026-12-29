package xyz.t3500000.tether.calls

import kotlin.concurrent.thread
import org.junit.Assert.assertTrue
import org.junit.Test

class CallKeysTest {
    /** LiveKit adds and removes the tracks of whoever comes and goes on threads of its own, just as this phone moves to a new key. */
    @Test
    fun othersComeAndGoMeanwhile() {
        val mine = List(3) { "mine $it" }
        val tracks = LinkedHashMap(mine.associateWith { 0 })
        val end = System.nanoTime() + 300_000_000
        val others = thread {
            while (System.nanoTime() < end) {
                repeat(20) { tracks["theirs $it"] = it }
                repeat(20) { tracks.remove("theirs $it") }
            }
        }
        while (System.nanoTime() < end) assertTrue(copyOf(tracks).keys.containsAll(mine))
        others.join()
    }
}
