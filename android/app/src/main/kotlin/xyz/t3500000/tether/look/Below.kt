package xyz.t3500000.tether.look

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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * What's under the words of a message: what people think of it. When some of
 * that comes or goes, the list moves the messages over it to their new places,
 * but this one would be at its own at once, in the middle of those. With this
 * it goes along with them.
 */
@Stable
internal class Below(
    /** All of the chat is about to go to another place, and it with that. */
    val stays: () -> Boolean = { false },
) {
    /** How high that is, */
    var high = 0

    /** and how high what's over the words: their name, the day. */
    var over = 0
    private var was: Int? = null
    private var wide = 0

    /** The message is so many pixels further down than its place, and goes there. */
    var push: ((Float) -> Unit)? = null

    /** What the line is like beside the message, and beside a mark over it. */
    var line: Told? = null
    var mark: Told? = null

    /** The same beside all of it, so many pixels over its lower end. None where it's still the piece above. */
    fun lineAt(up: Float): LineAt? = line?.let { line -> line.at(up) ?: mark?.at?.invoke(up - line.high) }

    /** How far the message is from where it was a moment ago, laid out anew this wide. */
    fun leap(wide: Int): Int {
        val leap = if (wide == this.wide) high - (was ?: high) else 0
        was = high
        this.wide = wide
        return leap
    }
}

/** This belongs to what's under the words, */
internal fun Modifier.below(what: Below): Modifier = this then Beside(what, true)

/** and this to what's over them, with [more] around it. */
internal fun Modifier.over(what: Below, more: Dp = 0.dp): Modifier = this then Beside(what, false, more)

/** The whole message, which goes to its new place when that changes. */
internal fun Modifier.liftedBy(what: Below): Modifier = this then LiftedBy(what)

private data class Beside(val what: Below, val below: Boolean, val more: Dp = 0.dp) : ModifierNodeElement<Beside.Node>() {
    override fun create() = Node(what, below, more)
    override fun update(node: Node) = Unit

    class Node(private val what: Below, private val below: Boolean, private val more: Dp) : Modifier.Node(), LayoutModifierNode {
        private var high = 0

        private fun set(now: Int) {
            if (below) what.high += now - high else what.over += now - high
            high = now
        }

        override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
            val all = measurable.measure(constraints)
            set(all.height + more.roundToPx())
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
            if (leap != 0 && !what.stays()) go(left + leap, QUICK)
            return layout(all.width, all.height) {
                if (moves) all.placeWithLayer(0, 0) { translationY = left } else all.place(0, 0)
            }
        }

        private fun go(from: Float, quick: Float) {
            left = from
            going?.cancel()
            going = coroutineScope.launch {
                val glide = Glide(from, speed)
                glide.home(quick) {
                    left = it
                    speed = glide.speed
                }
            }
        }

        override fun onAttach() {
            what.push = { go(left + it, Climb.QUICK) }
        }

        override fun onDetach() {
            what.push = null
            left = 0f
            speed = 0f
        }
    }
}
