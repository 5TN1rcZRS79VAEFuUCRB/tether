package xyz.t3500000.tether.look

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.invalidateMeasurement
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntSize
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * A height that gets to where it should be little by little. What gets higher
 * or lower under a list of messages moves all of them, so none of that may
 * happen from one picture to the next.
 */
internal class Height {
    /** In pixels, now. */
    var high = 0f
    /** And where it's going. */
    var goal: Int? = null
        private set
    var speed = 0f

    val shown get() = high.roundToInt()

    /** Is it to set out for another height? The first one it has at once. While something [waits] for it, it doesn't get lower. */
    fun wants(height: Int, waits: Boolean, still: Boolean): Boolean {
        val before = goal
        if (before == height || before != null && waits && height < before) return false
        goal = height
        if (before != null && !still) return true
        high = height.toFloat()
        speed = 0f
        return false
    }
}

/**
 * This gets as high as what's in it little by little. What's in it hangs at the
 * upper edge, so another line comes out at the lower one. While [waits] says so
 * it doesn't get lower: what's over it is about to go the other way.
 */
internal fun Modifier.eased(waits: () -> Boolean = { false }): Modifier = this.clipToBounds().then(EasedHeight(waits))

private data class EasedHeight(val waits: () -> Boolean) : ModifierNodeElement<EasedHeight.Node>() {
    override fun create() = Node(waits)
    override fun update(node: Node) {
        node.waits = waits
    }

    class Node(var waits: () -> Boolean) : Modifier.Node(), LayoutModifierNode {
        private val height = Height()
        private var going: Job? = null

        override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
            val all = measurable.measure(constraints)
            if (height.wants(all.height, waits(), Looks.still)) go()
            return layout(all.width, height.shown) { all.place(0, 0) }
        }

        private fun go() {
            going?.cancel()
            going = coroutineScope.launch {
                val goal = height.goal ?: return@launch
                // As a list moves what's in it.
                animate(height.high, goal.toFloat(), height.speed, spring(stiffness = Spring.StiffnessMediumLow, visibilityThreshold = 1f)) { high, speed ->
                    height.high = high
                    height.speed = speed
                    invalidateMeasurement()
                }
                height.speed = 0f
            }
        }
    }
}

/**
 * [what] there is to show over something comes out from behind that, and goes
 * back there, and the messages move along. While it goes it's still what it was.
 */
@Composable
internal fun <T : Any> OutFromBehind(what: T?, waits: Boolean = false, content: @Composable (T) -> Unit) {
    var kept by remember { mutableStateOf(what) }
    if (what != null) kept = what
    val there = remember { booleanArrayOf(false) }
    there[0] = what != null || waits && there[0]
    val gently = spring(stiffness = Spring.StiffnessMediumLow, visibilityThreshold = IntSize.VisibilityThreshold)
    AnimatedVisibility(
        there[0],
        enter = expandVertically(gently, Alignment.Top) + fadeIn(),
        exit = shrinkVertically(gently, Alignment.Top) + fadeOut(),
    ) { kept?.let { content(it) } }
}
