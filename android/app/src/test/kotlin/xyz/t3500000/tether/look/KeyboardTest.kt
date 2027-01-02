package xyz.t3500000.tether.look

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.runtime.MonotonicFrameClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Test

/** How much room a page leaves for the keyboard. */
class KeyboardTest {
    private class Ime : WindowInsets {
        var high by mutableIntStateOf(0)
        override fun getBottom(density: Density) = high
        override fun getTop(density: Density) = 0
        override fun getLeft(density: Density, layoutDirection: LayoutDirection) = 0
        override fun getRight(density: Density, layoutDirection: LayoutDirection) = 0
    }

    /** The next picture is always there at once. */
    private val screen = object : MonotonicFrameClock {
        private var now = 0L

        override suspend fun <R> withFrameNanos(onFrame: (frameTimeNanos: Long) -> R): R {
            now += 16_000_000L
            return onFrame(now)
        }
    }
    private val density = Density(1f)
    private val ime = Ime()
    private var front by mutableStateOf<Boolean?>(true)
    private lateinit var keyboard: Keyboard

    private fun page(acts: suspend () -> Unit) = runBlocking(screen) {
        keyboard = Keyboard(ime, this, ours = true)
        val follows = launch { keyboard.follows(density) { front } }
        then {}
        acts()
        follows.cancelAndJoin()
    }

    private suspend fun then(what: () -> Unit) {
        what()
        repeat(5) {
            Snapshot.sendApplyNotifications()
            yield()
            keyboard.getBottom(density)
        }
    }

    private fun leaves(high: Int) = assertEquals(high, keyboard.getBottom(density))

    @Test
    fun itsOwnKeyboardTakesRoom() = page {
        then { ime.high = 800 }
        leaves(800)
        then { ime.high = 0 }
        leaves(0)
    }

    @Test
    fun whatIsOverItHasItsOwn() = page {
        then { front = false }
        then { ime.high = 800 }
        leaves(0)
        // It's in front again a little before the other one's keyboard is gone.
        then { front = true }
        leaves(0)
        then { ime.high = 0 }
        then { ime.high = 800 }
        leaves(800)
    }

    @Test
    fun takenOverItStaysWhereItIs() = page {
        then { ime.high = 800 }
        then { front = false }
        leaves(800)
        then { front = true }
        leaves(800)
    }

    @Test
    fun nothingMovesWhileAnotherAppIsThere() = page {
        then { ime.high = 800 }
        then {
            keyboard.leaves(density)
            front = null
        }
        then { ime.high = 0 }
        leaves(800)
        then { front = false }
        then { front = true }
        leaves(800)
        then { ime.high = 800 }
        then { ime.high = 0 }
        leaves(0)
    }
}
