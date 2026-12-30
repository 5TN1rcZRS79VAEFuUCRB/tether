package xyz.t3500000.tether.look

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

/**
 * The box that a message is changed in comes and goes around its words: they
 * glide between their place in the chat and that in the box.
 */
@Stable
class AroundWords {
    /** 0 is in the chat, 1 in the box. */
    private val there = Animatable(0f)

    /** How much of the box there is to see. */
    val shown get() = there.value

    suspend fun go(editing: Boolean) {
        val to = if (editing) 1f else 0f
        if (Looks.still) there.snapTo(to) else there.animateTo(to, spring(stiffness = Spring.StiffnessMediumLow))
    }

    /** For the words in the box, */
    fun inTheBox(): Modifier = Modifier.offset { ((shown - 1) * INSET.dp.toPx()).roundToInt().let { IntOffset(it, it) } }

    /** and for those in the chat, with what's left of the box behind them. */
    fun inTheChat(ground: Color): Modifier = Modifier.fillMaxWidth().drawBehind {
        if (shown <= 0f) return@drawBehind
        val (over, round) = OVER.dp.toPx() to ROUND.dp.toPx()
        // As much under the words as over them.
        drawRoundRect(ground, Offset(0f, over), Size(size.width, size.height + 2 * (INSET.dp.toPx() - over)), CornerRadius(round), alpha = shown.coerceAtMost(1f))
    }.offset { (shown * INSET.dp.toPx()).roundToInt().let { IntOffset(it, it) } }

    companion object {
        /** How much further in and down the words are in the box, */
        const val INSET = 14

        /** and how much of that is over it. */
        const val OVER = 4

        /** The box's corners. */
        const val ROUND = 11
    }
}

/** For a message that is being changed, or was. */
@Composable
internal fun rememberAroundWords(editing: Boolean): AroundWords? {
    val kept = remember { arrayOfNulls<AroundWords>(1) }
    if (editing && kept[0] == null) kept[0] = AroundWords()
    return kept[0]?.also { LaunchedEffect(editing) { it.go(editing) } }
}
