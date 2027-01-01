package xyz.t3500000.tether.look

import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import kotlin.math.max
import kotlin.math.min

/**
 * One thing by itself on a call's page, the shared screen: it goes to where
 * it's laid out from where it was shown until now, and a finger can take it
 * along. People are on a line or on a stage instead. All of it is in dp.
 */
class Solo : Moves() {
    private val moment = Springs(ALL)
    private val goals = FloatArray(ALL)

    /** Where it belongs, once that's known. */
    var home: Rect? = null
        private set

    /** It's somewhere already, and there's something to see of it. */
    private var placed = false
    private var seen = false

    /** How wide the page is that it's on, if it was there before. */
    private var wide = 0f

    /** Where it was to be seen until now, for what it's shown on next. */
    val spot get() = if (placed && seen) Spot(place, face = 0f, ring = 0f, round = 0f, corner = corner) else null

    /** Where it is. */
    val place get() = Rect(Offset(moment[X], moment[Y]), Size(max(moment[WIDTH], 1f), max(moment[HEIGHT], 1f)))

    /** How round its corners are. */
    val corner get() = max(moment[CORNER], 0f)

    /** How much further down its lower edge is than where that belongs, and with it what's under that: this never jumps, seen or not. */
    val below: Float
        get() {
            picture
            return place.bottom - (home ?: place).bottom + moment[UNDER]
        }

    /** It's where it belongs. */
    val there get() = (0 until UNDER).all { moment[it] == goals[it] }

    override var held = false
        private set

    /** How far a finger has pulled it. */
    var pulled = Offset.Zero
        private set

    /** It's shown here from now on, and goes on [from] where it was. */
    fun comes(from: Spot?) {
        placed = from != null
        wide = 0f
        if (from == null) return
        lies(from.place)
        moment[CORNER] = from.corner
        wake()
    }

    /** That's where it's to be seen now. */
    fun lies(place: Rect) {
        moment[X] = place.left
        moment[Y] = place.top
        moment[WIDTH] = place.width
        moment[HEIGHT] = place.height
    }

    /** A finger takes it along. It gets a little smaller further down. */
    fun pull(by: Offset) {
        fun small() = 1 - min(max(pulled.y, 0f) / Flight.SHRINKS, 0.3f)
        val before = small()
        held = true
        pulled += by
        val size = place.size * (small() / before)
        lies(Rect(place.center + by - Offset(size.width, size.height) / 2f, size))
        wake()
    }

    /** It goes back, or on to somewhere else, at the finger's [speed]. */
    fun letGo(speed: Offset) {
        held = false
        pulled = Offset.Zero
        moment.push(X, speed.x)
        moment.push(Y, speed.y)
        wake()
    }

    /**
     * It goes there, with corners that are so round, on a page that [wide].
     * With nothing to be [seen] of it yet, with a phone that has been turned,
     * or if nothing may move, it's there at once.
     */
    fun belongs(home: Rect, corner: Float, wide: Float, seen: Boolean, still: Boolean) {
        val anew = still || !placed || this.wide != 0f && wide != this.wide
        val now = anew || !seen
        this.wide = wide
        this.seen = seen
        if (home == this.home && corner == goals[CORNER] && !now) return
        this.home = home
        goals[X] = home.left
        goals[Y] = home.top
        goals[WIDTH] = home.width
        goals[HEIGHT] = home.height
        goals[CORNER] = corner
        val low = place.bottom
        if (now) for (which in 0 until UNDER) moment[which] = goals[which]
        if (anew) moment[UNDER] = 0f else if (now) moment.shift(UNDER, low - place.bottom)
        placed = true
        wake()
    }

    public override fun step(passed: Float): Boolean {
        var busy = false
        if (!held) for (which in 0 until ALL) busy = moment.step(which, goals[which], passed) || busy
        return busy
    }

    private companion object {
        const val X = 0
        const val Y = 1
        const val WIDTH = 2
        const val HEIGHT = 3
        const val CORNER = 4
        const val UNDER = 5
        const val ALL = 6
    }
}

/**
 * Laid out where it belongs on that [page], and drawn where it is just now:
 * as large as covers its place, and nothing of it is seen beside that. What's
 * so [wide] for its height lies in the middle of the room, as large as it
 * fits. Without a page it stays as it is.
 */
internal fun Modifier.drawnAt(
    solo: Solo, corner: Float, seen: Boolean, still: Boolean, page: () -> LayoutCoordinates?, wide: Float? = null,
    more: GraphicsLayerScope.() -> Unit,
) = layout { measurable, room ->
    val content = measurable.measure(room)
    val box = Size(content.width / density, content.height / density)
    layout(content.width, content.height) {
        val all = page()?.takeIf { it.isAttached }
        val here = coordinates
        if (all != null && here != null) {
            val own = Rect(all.localPositionOf(here, Offset.Zero) / density, box)
            solo.belongs(if (wide == null) own else whole(wide, own), corner, all.size.width / density, seen, still)
        }
        content.placeWithLayer(0, 0) {
            solo.picture
            val home = solo.home ?: return@placeWithLayer
            val now = solo.place
            val larger = max(now.width / home.width, now.height / home.height)
            scaleX = larger
            scaleY = larger
            translationX = (now.center.x - home.center.x) * density
            translationY = (now.center.y - home.center.y) * density
            val window = now.size / larger
            val beside = Offset(box.width - window.width, box.height - window.height) / 2f
            shape = Window(Rect(beside * density, window * density), solo.corner / larger * density)
            // Once it's there somebody may zoom into it, beyond that.
            clip = solo.corner > 0 || !solo.there
            more()
        }
    }
}
