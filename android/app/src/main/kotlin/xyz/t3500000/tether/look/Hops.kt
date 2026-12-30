package xyz.t3500000.tether.look

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.unit.toSize
import kotlin.math.max
import kotlin.math.min

/**
 * The words of your own message go from where you've written them to their
 * place in the chat, and what they answer goes along. What flies is a copy of
 * them, over the chat and over where you write: those in the chat itself only
 * show once it's there.
 */
@Stable
internal class Hops {
    /** Where something sets out from, in what they fly in. */
    class Start(
        /** Its upper left corner, or the middle of its left edge. */
        val at: Offset,
        val middle: Boolean = false,
        /** Where it shows, if there's no room there for all of it: that's the end of it then. */
        val room: Rect? = null,
        /** How it looks there, if that's known. */
        val before: Before? = null,
        /** That's how it'll look in the chat, too. */
        val same: Boolean = false,
        /** How wide it is there, if it's larger in the chat. */
        val wide: Float? = null,
    )

    /** Words as they were written. */
    class Before(val words: TextLayoutResult, val at: Offset, val room: Rect?)

    /** What's said, or what that answers, on its way. */
    class Piece(private val hop: Hop, val start: Start) {
        /** Its place in the chat, */
        var place: LayoutCoordinates? = null

        /** and how it looks there. */
        var picture: GraphicsLayer? = null

        /** How far from there it set out. */
        var off: Offset? = null
            private set

        val landed get() = hop.landed

        fun DrawScope.draw(air: LayoutCoordinates) {
            val place = place?.takeIf { it.isAttached } ?: return
            val large = place.size.toSize()
            val there = air.localPositionOf(place, Offset.Zero)
            val small = start.wide?.let { it / max(large.width, 1f) } ?: 1f
            val from = when {
                start.room != null -> Offset(start.at.x, start.room.bottom - large.height)
                start.middle -> start.at - Offset(0f, large.height * small / 2)
                else -> start.at
            }
            val off = off ?: (from - there).also { off = it }
            val now = there + off * hop.left
            val before = start.before
            val picture = picture
            // In its very first picture the chat may not have drawn it yet.
            val strong = if (picture == null) 0f else if (start.same) 1f else min(hop.flown / CHANGES, 1f)
            if (picture != null && strong > 0) {
                val scale = 1 + (small - 1) * hop.left
                val cut = start.room?.let { max(it.top - from.y, 0f) * hop.left } ?: 0f
                withTransform({
                    translate(now.x, now.y)
                    scale(scale, scale, Offset.Zero)
                    if (cut > 0) clipRect(-size.width, cut, size.width, large.height * 2)
                }) {
                    picture.alpha = strong
                    drawLayer(picture)
                }
            }
            if (before != null && strong < 1) draw(before, now - from, 1 - strong)
        }
    }

    /** One message on its way. */
    class Hop(words: Start, answered: Start?) {
        val words = Piece(this, words)
        val answered = answered?.let { Piece(this, it) }
        internal val pieces = listOfNotNull(this.words, this.answered)
        private val way = Glide(1f)

        /** How much of the way it still has to go, */
        var left by mutableFloatStateOf(1f)
            private set

        /** and for how many seconds it has gone. */
        var flown by mutableFloatStateOf(0f)
            private set
        var landed by mutableStateOf(false)
            private set
        private var waited = 0

        fun step(quick: Float, passed: Float) {
            // It sets out from where it has been drawn once. If its place isn't there after all, nothing flies.
            val far = pieces.maxOf { it.off?.getDistance() ?: Float.NaN }
            if (far.isNaN()) {
                landed = ++waited > PATIENCE
                return
            }
            way.step(quick, passed)
            left = way.away
            flown += passed
            landed = left * far < 0.5f || pieces.any { it.place?.isAttached != true }
        }
    }

    private class Fading(val before: Before) {
        var gone by mutableFloatStateOf(0f)
    }

    /** By the id of the message. */
    private val all = mutableStateMapOf<String, Hop>()
    private val fading = mutableStateListOf<Fading>()

    /** What they fly in. */
    var air: LayoutCoordinates? = null

    operator fun get(id: String): Hop? = all[id]

    /** The message with this id is about to go. Its words are hidden in the chat until they're there. */
    fun start(id: String, words: Start, answered: Start?) {
        all[id] = Hop(words, answered)
    }

    /** What doesn't fly doesn't just vanish from where it was written. */
    fun fade(before: Before) {
        fading += Fading(before)
    }

    /** How much there is to see of what's under the words where they set out: it doesn't come up through them. */
    val clear get() = min(all.values.minOfOrNull { clear(1 - it.left) } ?: 1f, fading.minOfOrNull { clear(it.gone) } ?: 1f)

    /** So many seconds later. Is any still on its way? */
    fun step(quick: Float, passed: Float): Boolean {
        for ((id, hop) in all.toList()) if (hop.landed) all -= id else hop.step(quick, passed)
        fading.forEach { it.gone += passed / FADES }
        fading.removeAll { it.gone >= 1 }
        return all.isNotEmpty() || fading.isNotEmpty()
    }

    fun DrawScope.draw() {
        val air = air?.takeIf { it.isAttached } ?: return
        for (hop in all.values) if (!hop.landed) for (piece in hop.pieces) with(piece) { draw(air) }
        for (one in fading) draw(one.before, Offset.Zero, 1 - one.gone)
    }

    companion object {
        /** How many seconds it takes until it looks as it does in the chat, */
        private const val CHANGES = 0.14f

        /** and until what doesn't fly is gone. */
        private const val FADES = 0.12f

        /** So many pictures its place may take. */
        private const val PATIENCE = 6

        private fun clear(gone: Float) = ((gone - 0.4f) / 0.4f).coerceIn(0f, 1f)

        private fun DrawScope.draw(before: Before, off: Offset, strong: Float) {
            fun words() = drawText(before.words, topLeft = before.at + off, alpha = strong.coerceIn(0f, 1f))
            val room = before.room ?: return words()
            clipRect(-size.width, room.top + off.y, size.width * 2, room.bottom + off.y) { words() }
        }
    }
}

/** What they fly in: it lies over the chat and over where one writes. */
@Composable
internal fun HopsAir(hops: Hops, modifier: Modifier) {
    Spacer(modifier.graphicsLayer(clip = true).onPlaced { hops.air = it }.drawBehind { with(hops) { draw() } })
}

/** It only shows here once what flies here has come: that's a copy of it. */
@Composable
internal fun Modifier.landing(piece: Hops.Piece?): Modifier {
    if (piece == null) return this
    val picture = rememberGraphicsLayer()
    return onPlaced { piece.place = it }.drawWithContent {
        picture.record { this@drawWithContent.drawContent() }
        piece.picture = picture
        if (piece.landed) drawLayer(picture.apply { alpha = 1f })
    }
}

/** What's being written, and where: from there it sets out for the chat. */
@Stable
internal class Written {
    val scroll = ScrollState(0)

    /** How the words are laid out, */
    var looks: () -> TextLayoutResult? = { null }

    /** where they are to be seen, and what they answer. */
    var place: LayoutCoordinates? = null
    var answered: LayoutCoordinates? = null

    private fun before(air: LayoutCoordinates): Hops.Before? {
        val place = place?.takeIf { it.isAttached && air.isAttached } ?: return null
        val looks = looks() ?: return null
        val at = air.localPositionOf(place, Offset.Zero)
        val room = Rect(at, place.size.toSize()).takeIf { looks.size.height > place.size.height }
        return Hops.Before(looks, at - Offset(0f, scroll.value.toFloat()), room)
    }

    /**
     * Where the words set out from, in what they fly in. [plain]: they look the
     * same in the chat, as long as it's one line. [large]: there they're much larger.
     */
    fun words(air: LayoutCoordinates?, plain: Boolean, large: Boolean): Hops.Start? {
        val before = before(air ?: return null) ?: return null
        val lines = 0 until before.words.lineCount
        val left = lines.minOf { before.words.getLineLeft(it) }
        val wide = lines.maxOf { before.words.getLineRight(it) } - left
        val high = before.words.size.height
        return Hops.Start(
            before.at + Offset(left, if (large) high / 2f else 0f), middle = large, room = before.room, before = before,
            same = lines.count() == 1 && (plain || large), wide = wide.takeIf { large && it > 0 },
        )
    }

    /** The same for what they answer. */
    fun answered(air: LayoutCoordinates?): Hops.Start? {
        val place = answered?.takeIf { it.isAttached && air?.isAttached == true } ?: return null
        return Hops.Start(air!!.localPositionOf(place, Offset(0f, place.size.height / 2f)), middle = true)
    }
}
