package xyz.t3500000.tether.calls

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

/** A chat isn't asked to join the call you've just left, for as long as it doesn't know that it's over. */
class LingeringTest {
    private fun seen(moment: Long, happens: suspend (MutableStateFlow<String?>, () -> List<String?>) -> Unit) = runBlocking {
        val now = MutableStateFlow<String?>(null)
        val seen = mutableListOf<String?>()
        val watching = launch(start = CoroutineStart.UNDISPATCHED) { now.lingering(moment).collect { seen += it } }
        happens(now) { seen.toList() }
        watching.cancel()
    }

    @Test
    fun oneThatsLeftIsThereForAMomentLonger() = seen(moment = 300) { now, seen ->
        now.value = "a"
        delay(50)
        assertEquals("at once", listOf("a"), seen())
        now.value = null
        delay(50)
        assertEquals("still", listOf("a"), seen())
        delay(500)
        assertEquals("gone", listOf("a", null), seen())
    }

    @Test
    fun theNextOneIsThereAtOnce() = seen(moment = 300) { now, seen ->
        now.value = "a"
        delay(50)
        now.value = null
        delay(50)
        now.value = "b"
        delay(500)
        assertEquals(listOf("a", "b"), seen())
    }
}
