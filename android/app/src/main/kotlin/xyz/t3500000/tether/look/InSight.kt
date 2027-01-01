package xyz.t3500000.tether.look

import android.view.ViewTreeObserver
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.platform.LocalView
import androidx.lifecycle.compose.LifecycleStartEffect
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Whether anybody sees what changes. What does while Tether is out of sight,
 * or on its way back, is just there then: its window comes in, or the screen
 * goes on, and that's enough of a movement.
 */
internal object InSight {
    /** Tether is to be seen, and was already before this moment. Nothing is drawn anew for it: it's only asked when something changes. */
    var now = true
        private set
    private val news = ArrayList<Job>()

    /** Tether's first picture when it comes back waits for this, if not for long. */
    fun waitFor(what: Job) {
        if (!now) news += what
    }

    private fun gone() {
        now = false
        news.clear()
    }

    private suspend fun ready() {
        while (news.isNotEmpty()) news.removeAt(0).join()
    }

    /** What's [asked] for from outside is done first too, like the chat of a message that was pressed on. */
    @Composable
    fun Follow(asked: suspend () -> Unit) {
        val scope = rememberCoroutineScope()
        val view = LocalView.current
        val first = remember { gone().let { booleanArrayOf(true) } }
        LifecycleStartEffect(view) {
            // What it starts with is drawn as soon as it can be. But when it comes back, that would be how it was.
            var waits = !first[0]
            val drawing = view.viewTreeObserver
            val picture = ViewTreeObserver.OnPreDrawListener { !waits }
            drawing.addOnPreDrawListener(picture)
            val comes = scope.launch {
                val done = withTimeoutOrNull(LONGEST) {
                    asked()
                    ready()
                }
                if (done != null) {
                    // Laid out with the next one, and what that sets in motion with the one after.
                    withFrameNanos {}
                    withFrameNanos { waits = false }
                    drawn()
                }
                // It takes too long: so it's seen how it was, and then how it changes.
                waits = false
                now = true
            }
            onStopOrDispose {
                comes.cancel()
                if (drawing.isAlive) drawing.removeOnPreDrawListener(picture)
                first[0] = false
                gone()
            }
        }
    }

    private const val LONGEST = 800L
}
