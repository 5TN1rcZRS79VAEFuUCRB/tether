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
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.util.lerp
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * Your own message goes from where you've written it to its place in the chat:
 * its words, what they answer, and what's picked to go with them. What flies
 * is a copy, over the chat and over where you write: in the chat itself they
 * only show once they're there.
 */
@Stable
internal class Hops {
    /** Where words set out from, in what they fly in. */
    class Start(
        /** Their upper left corner, or the middle of their left edge. */
        val at: Offset,
        val middle: Boolean = false,
        /** Where they show, if there's no room there for all of them: that's the end of them then. */
        val room: Rect? = null,
        /** How they look there, if that's known. */
        val before: Before? = null,
        /** That's how they'll look in the chat, too. */
        val same: Boolean = false,
        /** How wide they are there, if they're larger in the chat, */
        val wide: Float? = null,
        /** or how high, if there are pictures in it in their place. */
        val high: Float? = null,
    )

    /** Words as they were written. */
    class Before(val words: TextLayoutResult, val at: Offset, val room: Rect?)

    /** Something picked to send, as it shows over the box. */
    class Tile(
        /** The picture on it, if it's one. */
        val shows: ImageBitmap? = null,
    ) {
        /** Where it is, */
        var place: LayoutCoordinates? = null

        /** and how it looks. */
        var picture: GraphicsLayer? = null

        fun spot(air: LayoutCoordinates): Spot? = place?.takeIf { it.isAttached && air.isAttached }?.let {
            Spot(this, Rect(air.localPositionOf(it, Offset.Zero), it.size.toSize()), air.localBoundingBoxOf(it))
        }
    }

    /** Where a [tile] is: [all] of it, and what [shows] of it, as there can be more of them than have room beside each other. */
    class Spot(val tile: Tile, val all: Rect, val shows: Rect)

    /**
     * What has been sent, but isn't in the chat yet: until then it stays where
     * it was. The [tiles] by the ids of their messages, in their order.
     */
    class Waiting(val tiles: Map<String, Tile>, val words: Start?, val answered: Start?)

    /** A part of a message, on its way. */
    sealed class Piece(protected val hop: Hop) {
        /** Its place in the chat, */
        var place: LayoutCoordinates? = null

        /** and how it looks there. */
        var picture: GraphicsLayer? = null

        /** How far it has to go, in pixels, once it has been drawn where it sets out. */
        var far: Float? = null
            protected set

        val landed get() = hop.landed

        fun DrawScope.draw(air: LayoutCoordinates) {
            val place = place?.takeIf { it.isAttached } ?: return
            fly(Rect(air.localPositionOf(place, Offset.Zero), place.size.toSize()))
        }

        /** On the way to that place, which may move meanwhile. */
        protected abstract fun DrawScope.fly(there: Rect)

        /** How much it looks as it does in the chat. In its very first picture that may not have been drawn yet. */
        protected val changed get() = if (picture == null) 0f else min(hop.flown / CHANGES, 1f)
    }

    /** What's said, or what that answers. */
    class Words(hop: Hop, private val start: Start) : Piece(hop) {
        /** How far from there it set out. */
        private var off: Offset? = null

        override fun DrawScope.fly(there: Rect) {
            val small = start.wide?.let { it / max(there.width, 1f) } ?: start.high?.let { it / max(there.height, 1f) } ?: 1f
            val from = when {
                start.room != null -> Offset(start.at.x, start.room.bottom - there.height)
                start.middle -> start.at - Offset(0f, there.height * small / 2)
                else -> start.at
            }
            val off = off ?: (from - there.topLeft).also {
                off = it
                far = it.getDistance()
            }
            val now = there.topLeft + off * hop.left
            val before = start.before
            val picture = picture
            val strong = if (start.same && picture != null) 1f else changed
            if (picture != null && strong > 0) {
                val scale = 1 + (small - 1) * hop.left
                val cut = start.room?.let { max(it.top - from.y, 0f) * hop.left } ?: 0f
                withTransform({
                    translate(now.x, now.y)
                    scale(scale, scale, Offset.Zero)
                    if (cut > 0) clipRect(-size.width, cut, size.width, there.height * 2)
                }) {
                    picture.alpha = strong
                    drawLayer(picture)
                }
            }
            if (before != null && strong < 1) draw(before, now - from, 1 - strong)
        }
    }

    /**
     * What was picked, and where each of it was, if that shows. Pictures: the chat shows the first of them [whole], and the
     * others go along beside it, out of sight, as they come when one leafs through them. Anything else opens, from its corner,
     * until all of it shows.
     */
    class Picked(hop: Hop, private val tiles: List<Spot?>, private val whole: Boolean) : Piece(hop) {
        /** Where they set out from, as seen from there. */
        private var from: List<Rect?>? = null

        /** Between these they showed. The others come out from behind that. */
        private val left = tiles.minOf { it?.shows?.left ?: Float.MAX_VALUE }
        private val right = tiles.maxOf { it?.shows?.right ?: 0f }

        override fun DrawScope.fly(there: Rect) = clipRect(left = min(left, there.left)) {
            val beside = BESIDE.dp.toPx()
            val from = from ?: tiles.map { it?.all?.translate(-there.topLeft) }.also { from = it }
            // The first may be out of sight itself, before those that aren't.
            val first = from.withIndex().firstNotNullOf { (at, one) -> one?.translate(-at * (one.width + beside), 0f) }
            far = far ?: maxOf(first.topLeft.getDistance(), abs(first.width - there.width), abs(first.height - there.height))
            fun now(from: Rect, to: Offset) = Rect(there.topLeft + lerp(to, from.topLeft, hop.left), lerp(there.size, from.size, hop.left))
            val now = now(first, Offset.Zero)
            val round = 12.dp.toPx()
            val here = picture
            val before = tiles[0]?.tile
            if (whole) {
                if (tiles.size > 1) clipRect(right = lerp(there.right, right, hop.left)) {
                    for (one in 1 until tiles.size) {
                        val room = now(from[one] ?: continue, Offset(one * (there.width + beside), 0f))
                        tiles[one]?.tile?.picture?.let { fill(it, room, round, 1f, max(room.width / it.size.width, room.height / it.size.height)) }
                    }
                }
                // Before, it was a square out of the middle, and that lies right over the same part of it all the way.
                val shown = before?.shows?.let { Size(it.width.toFloat(), it.height.toFloat()) } ?: there.size
                val larger = larger(first.minDimension, shown, there.size)
                val scale = lerp(1f, larger, hop.left)
                here?.let { fill(it, now, round, 1f, scale) }
                if (changed < 1) before?.picture?.let { fill(it, now, round, 1 - changed, scale / larger) }
            } else {
                drawRoundRect(Shade.up, now.topLeft, now.size, CornerRadius(round))
                here?.let { open(it, now, round, changed) }
                if (changed < 1) before?.picture?.let { open(it, now, round, 1 - changed) }
            }
        }
    }

    /** One message on its way. */
    class Hop(
        words: Start?,
        answered: Start? = null,
        pictures: List<Spot?> = emptyList(),
        files: Map<String, Spot> = emptyMap(),
    ) {
        val words = words?.let { Words(this, it) }
        val answered = answered?.let { Words(this, it) }

        /** The pictures, which have one place, */
        val pictures = pictures.takeIf { all -> all.any { it != null } }?.let { Picked(this, it, true) }

        /** and the other files, by the ids of their messages. */
        val files = files.mapValues { Picked(this, listOf(it.value), false) }
        internal val pieces = listOfNotNull(this.pictures, this.answered, this.words) + this.files.values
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
            val far = pieces.maxOfOrNull { it.far ?: Float.NaN } ?: 0f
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

    /** Something that doesn't fly: are there [words] in it? */
    private class Fading(val words: Boolean, val draw: DrawScope.(strong: Float) -> Unit) {
        var gone by mutableFloatStateOf(0f)
    }

    /** By the id of the message. */
    private val all = mutableStateMapOf<String, Hop>()
    private val fading = mutableStateListOf<Fading>()

    /** What they fly in. */
    var air: LayoutCoordinates? = null

    var waiting by mutableStateOf<Waiting?>(null)

    operator fun get(id: String): Hop? = all[id]

    /** The message with this id is about to go. It's hidden in the chat until it's there. */
    fun start(id: String, hop: Hop) {
        all[id] = hop
    }

    /** What doesn't fly doesn't just vanish from where it was written. */
    fun fade(before: Before) {
        fading += Fading(true) { strong -> draw(before, Offset.Zero, strong) }
    }

    /** Something new is written where words were still waiting: they go on without showing there. */
    fun overwritten() {
        val waiting = waiting ?: return
        if (waiting.words != null) this.waiting = Waiting(waiting.tiles, null, waiting.answered)
    }

    /** What was waiting doesn't go anywhere. */
    fun giveUp() {
        val waiting = waiting ?: return
        this.waiting = null
        if (!Looks.still) fading += Fading(waiting.words != null) { strong -> draw(waiting, strong) }
    }

    /** How much there is to see of what's under the words where they set out: it doesn't come up through them. */
    val clear
        get() = if (waiting?.words != null) 0f
        else min(
            all.values.minOfOrNull { if (it.words == null) 1f else clear(1 - it.left) } ?: 1f,
            fading.minOfOrNull { if (it.words) clear(it.gone) else 1f } ?: 1f,
        )

    /** So many seconds later. Is any still on its way? */
    fun step(quick: Float, passed: Float): Boolean {
        for ((id, hop) in all.toList()) if (hop.landed) all -= id else hop.step(quick, passed)
        fading.forEach { it.gone += passed / FADES }
        fading.removeAll { it.gone >= 1 }
        return all.isNotEmpty() || fading.isNotEmpty()
    }

    fun DrawScope.draw() {
        val air = air?.takeIf { it.isAttached } ?: return
        waiting?.let { draw(it, 1f) }
        for (hop in all.values) if (!hop.landed) for (piece in hop.pieces) with(piece) { draw(air) }
        for (one in fading) one.draw(this, 1 - one.gone)
    }

    private fun DrawScope.draw(waiting: Waiting, strong: Float) {
        val air = air?.takeIf { it.isAttached } ?: return
        for (tile in waiting.tiles.values) {
            val spot = tile.spot(air) ?: continue
            clipRect(left = spot.shows.left, right = spot.shows.right) { tile.picture?.let { fill(it, spot.all, 11.dp.toPx(), strong) } }
        }
        waiting.words?.before?.let { draw(it, Offset.Zero, strong) }
    }

    companion object {
        /** How many seconds it takes until it looks as it does in the chat, */
        private const val CHANGES = 0.14f

        /** and until what doesn't fly is gone. */
        private const val FADES = 0.12f

        /** How much there is between pictures side by side, where they're picked and where one leafs through them, in dp. */
        const val BESIDE = 8

        /** So many pictures its place may take. */
        private const val PATIENCE = 6

        private fun clear(gone: Float) = ((gone - 0.4f) / 0.4f).coerceIn(0f, 1f)

        /** How large a picture is on a [tile] that it fills, seen from [there], where all of it shows. */
        fun larger(tile: Float, picture: Size, there: Size) =
            tile / picture.minDimension / min(there.width / picture.width, there.height / picture.height)

        private fun DrawScope.draw(before: Before, off: Offset, strong: Float) {
            fun words() = drawText(before.words, topLeft = before.at + off, alpha = strong.coerceIn(0f, 1f))
            val room = before.room ?: return words()
            clipRect(-size.width, room.top + off.y, size.width * 2, room.bottom + off.y) { words() }
        }

        /** That much larger, its middle in the middle of that [room], which it doesn't go beyond, and which has [round] corners. */
        private fun DrawScope.fill(picture: GraphicsLayer, room: Rect, round: Float, strong: Float, scale: Float = 1f) {
            if (picture.size.width == 0 || picture.size.height == 0) return
            val shown = room.size / scale
            val hidden = Offset((picture.size.width - shown.width) / 2, (picture.size.height - shown.height) / 2)
            picture.shows(hidden, shown, round / scale, strong)
            withTransform({
                translate(room.left, room.top)
                scale(scale, scale, Offset.Zero)
                translate(-hidden.x, -hidden.y)
            }) { drawLayer(picture) }
        }

        /** As large as it is, from its upper left corner on, as far as that [room] goes. */
        private fun DrawScope.open(picture: GraphicsLayer, room: Rect, round: Float, strong: Float) {
            picture.shows(Offset.Zero, room.size, round, strong)
            translate(room.left, room.top) { drawLayer(picture) }
        }

        private fun GraphicsLayer.shows(at: Offset, room: Size, round: Float, strong: Float) {
            setRoundRectOutline(at, room, round)
            clip = true
            alpha = strong.coerceIn(0f, 1f)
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
        if (piece.landed) drawLayer(picture.apply { alpha = 1f; clip = false })
    }
}

/** Something picked to send, that flies from here. Once it's [gone] it only shows where it flies. */
@Composable
internal fun Modifier.leaving(tile: Hops.Tile, gone: Boolean): Modifier {
    val picture = rememberGraphicsLayer()
    return onPlaced { tile.place = it }.drawWithContent {
        picture.record { this@drawWithContent.drawContent() }
        tile.picture = picture
        if (!gone) drawLayer(picture.apply { alpha = 1f; clip = false })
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

    /** What's picked to go with them, by what it is. */
    val tiles = HashMap<Any, Hops.Tile>()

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
     * [made]: there some of them are emojis that somebody made, and here only names.
     */
    fun words(air: LayoutCoordinates?, plain: Boolean, large: Boolean, made: Boolean): Hops.Start? {
        val before = before(air ?: return null) ?: return null
        val lines = 0 until before.words.lineCount
        val left = lines.minOf { before.words.getLineLeft(it) }
        val wide = lines.maxOf { before.words.getLineRight(it) } - left
        val high = before.words.size.height.toFloat()
        return Hops.Start(
            before.at + Offset(left, if (large) high / 2 else 0f), middle = large, room = before.room, before = before,
            same = lines.count() == 1 && (plain || large) && !made, wide = wide.takeIf { large && !made && it > 0 },
            high = high.takeIf { large && made },
        )
    }

    /** The same for what they answer. */
    fun answered(air: LayoutCoordinates?): Hops.Start? {
        val place = answered?.takeIf { it.isAttached && air?.isAttached == true } ?: return null
        return Hops.Start(air!!.localPositionOf(place, Offset(0f, place.size.height / 2f)), middle = true)
    }
}
