package xyz.t3500000.tether.look

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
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
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.CompositionLocalConsumerModifierNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.currentValueOf
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.node.invalidateMeasurement
import androidx.compose.ui.node.requireLayoutCoordinates
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.relocation.BringIntoViewModifierNode
import androidx.compose.ui.relocation.bringIntoView
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntSize
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlin.math.abs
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
    val moves get() = goal.let { it != null && high != it.toFloat() }

    /**
     * Is it to set out for that one? It has the first one at once, and with
     * [follows] each one, unless it's on its way. Also one that's farther than
     * [most]: that much would only rush past. While something [waits] for it,
     * it doesn't get lower.
     */
    fun wants(height: Int, waits: Boolean = false, follows: Boolean = false, most: Int = Int.MAX_VALUE): Boolean {
        val before = goal
        if (before == height || before != null && waits && height < before) return false
        val sets = before != null && (!follows || moves) && abs(height - high) <= most
        goal = height
        if (!sets) at(height)
        return sets
    }

    /** There, without a way to go. */
    fun at(height: Int) {
        goal = height
        high = height.toFloat()
        speed = 0f
    }

    /** So many seconds later: is it still on its way? */
    fun nears(quick: Float, passed: Float): Boolean {
        val there = goal ?: return false
        val glide = Glide(high - there, speed)
        return glide.nears(quick, passed).also {
            high = there + glide.away
            speed = glide.speed
        }
    }
}

/** How quickly heights and the places in a list change. */
internal const val QUICK = 20f

/**
 * This gets as high as what's in it little by little. What's in it hangs at the
 * upper edge, so another line comes out at the lower one. While [waits] says so
 * it doesn't get lower: what's over it is about to go the other way. With [by]
 * it's only so when that's another than before: what's in it moves by itself.
 * It's as [quick] as what moves with it.
 */
internal fun Modifier.eased(by: Any? = null, waits: () -> Boolean = { false }, quick: () -> Float = { QUICK }): Modifier =
    this then EasedHeight(by, waits, quick)

private data class EasedHeight(val by: Any?, val waits: () -> Boolean, val quick: () -> Float) : ModifierNodeElement<EasedHeight.Node>() {
    override fun create() = Node(by, waits, quick)
    override fun update(node: Node) {
        node.by = by
        node.waits = waits
        node.quick = quick
    }

    class Node(var by: Any?, var waits: () -> Boolean, var quick: () -> Float) :
        Modifier.Node(), LayoutModifierNode, DrawModifierNode, CompositionLocalConsumerModifierNode {
        private val height = Height()
        private var was = by
        private var going: Job? = null

        override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
            val all = measurable.measure(constraints)
            val same = by != null && by == was
            was = by
            if (Looks.still) {
                going?.cancel()
                height.at(all.height)
            } else if (height.wants(all.height, waits(), follows = same, most = currentValueOf(LocalWindowInfo).containerSize.height / 2)) {
                go()
            } else if (!height.moves) {
                going?.cancel()
            }
            return layout(all.width, height.shown) { all.place(0, 0) }
        }

        /**
         * Beyond its edge there's nothing of it, but a letter that leans out of its line isn't cut while it rests.
         * What's drawn here is as large as what's in it, not as this is now.
         */
        override fun ContentDrawScope.draw() {
            if (height.moves) cutUnder(height.high) { this@draw.drawContent() } else drawContent()
        }

        private fun go() {
            going?.cancel()
            val pull = quick()
            going = coroutineScope.launch {
                eachPicture { passed ->
                    height.nears(pull, passed).also {
                        invalidateMeasurement()
                        invalidateDraw()
                    }
                }
            }
        }
    }
}

/** There's nothing to be seen of it under that. At the other sides letters and shadows can lean out as ever. */
internal inline fun DrawScope.cutUnder(bottom: Float, draw: DrawScope.() -> Unit) {
    val far = 100_000f
    clipRect(-far, -far, far, bottom, block = draw)
}

/** While [still] says so, what's in it doesn't scroll itself into view: somebody else takes care of that. */
internal fun Modifier.staysPut(still: () -> Boolean): Modifier = this then StaysPut(still)

private data class StaysPut(val still: () -> Boolean) : ModifierNodeElement<StaysPut.Node>() {
    override fun create() = Node(still)
    override fun update(node: Node) {
        node.still = still
    }

    class Node(var still: () -> Boolean) : Modifier.Node(), BringIntoViewModifierNode {
        override suspend fun bringIntoView(childCoordinates: LayoutCoordinates, boundsProvider: () -> Rect?) {
            if (still()) return
            bringIntoView {
                if (!isAttached || !childCoordinates.isAttached) null
                else boundsProvider()?.translate(requireLayoutCoordinates().localPositionOf(childCoordinates))
            }
        }
    }
}

/**
 * [what] there is to show over something comes out from behind that, and goes
 * back there, and the messages move along. While it goes it's still what it was.
 * What has been [sent] goes on in the chat: here it's gone in no time.
 */
@Composable
internal fun <T : Any> OutFromBehind(
    what: T?, waits: Boolean = false, sent: Boolean = false, modifier: Modifier = Modifier, content: @Composable (T) -> Unit,
) {
    var kept by remember { mutableStateOf(what) }
    if (what != null) kept = what
    val there = remember { booleanArrayOf(false) }
    there[0] = what != null || waits && there[0]
    fun gently(quick: Float) = spring(stiffness = quick * quick, visibilityThreshold = IntSize.VisibilityThreshold)
    AnimatedVisibility(
        there[0], modifier,
        enter = expandVertically(gently(QUICK), Alignment.Top) + fadeIn(),
        exit = shrinkVertically(gently(if (sent) Climb.QUICK else QUICK), Alignment.Top) + if (sent) fadeOut(tween(100)) else fadeOut(),
    ) { kept?.let { content(it) } }
}
