package xyz.t3500000.tether.look

import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.unit.Constraints
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * What's under the words of a message: what people think of it. When some of
 * that comes or goes, the list moves the messages over it to their new places,
 * but this one would be at its own at once, in the middle of those. With this
 * it goes along with them.
 */
@Stable
internal class Below {
    /** How high that is. */
    var high = 0
    private var was: Int? = null
    private var wide = 0

    /** How far the message is from where it was a moment ago, laid out anew this wide. */
    fun leap(wide: Int): Int {
        val leap = if (wide == this.wide) high - (was ?: high) else 0
        was = high
        this.wide = wide
        return leap
    }
}

/** This belongs to what's under the words. */
internal fun Modifier.below(what: Below): Modifier = this then BelowWords(what)

/** The whole message, which goes to its new place when that changes. */
internal fun Modifier.liftedBy(what: Below): Modifier = this then LiftedBy(what)

private data class BelowWords(val what: Below) : ModifierNodeElement<BelowWords.Node>() {
    override fun create() = Node(what)
    override fun update(node: Node) = Unit

    class Node(private val what: Below) : Modifier.Node(), LayoutModifierNode {
        private var high = 0

        private fun set(now: Int) {
            what.high += now - high
            high = now
        }

        override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
            val all = measurable.measure(constraints)
            set(all.height)
            return layout(all.width, all.height) { all.place(0, 0) }
        }

        override fun onDetach() = set(0)
    }
}

private data class LiftedBy(val what: Below) : ModifierNodeElement<LiftedBy.Node>() {
    override fun create() = Node(what)
    override fun update(node: Node) = Unit

    class Node(private val what: Below) : Modifier.Node(), LayoutModifierNode {
        /** How far it still is from its place, */
        private var left by mutableFloatStateOf(0f)
        private val moves by derivedStateOf { left != 0f }
        private var speed = 0f
        private var going: Job? = null

        override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
            val all = measurable.measure(constraints)
            val leap = what.leap(constraints.maxWidth)
            if (leap != 0) go(left + leap)
            return layout(all.width, all.height) {
                if (moves) all.placeWithLayer(0, 0) { translationY = left } else all.place(0, 0)
            }
        }

        private fun go(from: Float) {
            left = from
            going?.cancel()
            going = coroutineScope.launch {
                // As a list moves what's in it.
                animate(from, 0f, speed, spring(stiffness = Spring.StiffnessMediumLow, visibilityThreshold = 1f)) { value, now ->
                    left = value
                    speed = now
                }
                speed = 0f
            }
        }

        override fun onDetach() {
            left = 0f
            speed = 0f
        }
    }
}
