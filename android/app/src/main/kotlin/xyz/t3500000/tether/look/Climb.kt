package xyz.t3500000.tether.look

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.max
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * When something new is said all of a chat goes up, and what's new comes out
 * from under its lower edge. The list is at its end from the start: only what's
 * drawn of it is still on the way, so nothing has to be laid out again until
 * it's there. Your own words get to their place by [hops] meanwhile.
 */
@Stable
internal class Climb(private val list: LazyListState, private val scope: CoroutineScope) {
    val hops = Hops()

    /** How far the chat still is under its place, in pixels. */
    var under by mutableFloatStateOf(0f)
        private set

    /** It's about to set out, or on its way. */
    var goes by mutableStateOf(false)
        private set

    /**
     * How much there is to see of what stays under the newest message. What's
     * new goes up past it: it's gone before that gets there, and comes back
     * when it's over it.
     */
    var aside by mutableFloatStateOf(1f)
        private set
    private var whole = 0f

    /** So much further up it goes on meanwhile, beyond where it does otherwise. */
    var over = 0
        private set
    private var rests by mutableIntStateOf(0)

    /** What moves in a row, by the row's key. */
    val rows = HashMap<Any, Below>()
    private val way = Glide(0f)
    private var going: Job? = null

    /** Which rows were laid out the last time, */
    private var laid: Any? = null

    /** and where each of them was, while it waits for the new ones. */
    private var from: Map<Any, Float>? = null

    private var waited = 0

    /** What moves along is as quick as it, */
    fun quick() = if (goes) QUICK else xyz.t3500000.tether.look.QUICK

    /** and what can't fly there fades. */
    fun fade(before: Hops.Before) {
        hops.fade(before)
        set()
    }

    /** What was waiting to go there doesn't. */
    fun giveUp() {
        if (hops.waiting == null) return
        hops.giveUp()
        if (!Looks.still) set()
    }

    /** The new ones aren't there yet. */
    val about get() = from != null

    /**
     * The end of the chat shows, but for [near]. Only from there do words fly: otherwise they'd cross what comes up from
     * under where one writes.
     */
    fun ends(near: Float) = list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset + under < near

    /**
     * Something new will be at its end in the next picture: does it go up by itself? Not with a finger on it, nor when
     * that's far down. If nothing is to move it's up there at once.
     */
    fun begin(): Boolean {
        if (list.isScrollInProgress || list.firstVisibleItemIndex > FAR || laid == null) return false
        if (!Looks.still) {
            if (from == null) from = tops().toMap()
            set()
        }
        list.requestScrollToItem(0)
        return true
    }

    /** These are laid out now, but nothing that was there before: what's new is higher than the list. So that much more of it is needed. */
    fun needs(rows: Any, high: Int): Boolean {
        val before = from ?: return false
        if (rows === laid || before.isEmpty() || over + high > MOST * high || climbed(before, tops()) != Float.MAX_VALUE) return false
        over += high
        return true
    }

    /**
     * These are laid out now, in a list that high, with the [name] that high over their words. Have they been waited
     * for? Then it sets out from where it was.
     */
    fun sets(rows: Any, high: Int, name: Float): Boolean {
        // Once more when it rests, as high as it is otherwise.
        rests
        val before = from
        val new = rows !== laid
        laid = rows
        if (before == null || !new) return false
        val now = tops()
        // With nothing there before, all of it comes in, but for a day over it: so whose words they are goes along with them.
        val up = if (before.isEmpty()) now.lastOrNull()?.let { it.second + name } ?: 0f else climbed(before, now)
        way.away += up.coerceIn(-high.toFloat(), MOST * high.toFloat())
        under = way.away
        whole = max(whole, under)
        over = max(over, ceil(under).toInt())
        return true
    }

    /** Some rows have come closer, or got further away from each other: they go there on the way. */
    fun parts() {
        val before = from ?: return
        from = null
        for ((row, off) in apart(before, tops())) rows[row]?.push?.invoke(off)
    }

    /** A finger moves it now, on from where it is. */
    fun grabbed() {
        if (under == 0f) return
        way.away -= list.dispatchRawDelta(under)
        if (abs(way.away) < 1) way.away = 0f
        way.speed = 0f
        under = way.away
    }

    /** How far aside the line through the chat is where it comes out from under the list, in dp. */
    fun lean(density: Float): Float {
        if (under <= 0f) return 0f
        val shown = Snapshot.withoutReadObservation { list.layoutInfo }
        val end = under + shown.viewportStartOffset
        val row = shown.visibleItemsInfo.firstOrNull { it.offset + it.size > end } ?: return 0f
        return rows[row.key]?.lean?.invoke((end - row.offset) / density) ?: 0f
    }

    /** How far the words of each row are from the list's lower end, from the newest one on. */
    private fun tops(): List<Pair<Any, Float>> = Snapshot.withoutReadObservation {
        list.layoutInfo.visibleItemsInfo.map { it.key to (it.offset + it.size - (rows[it.key]?.over ?: 0)).toFloat() }
    }

    private fun set() {
        goes = true
        waited = 0
        if (going?.isActive == true) return
        going = scope.launch {
            while (waits()) withFrameNanos { }
            eachPicture { passed ->
                way.step(QUICK, passed)
                if (abs(way.away) < 0.5f && abs(way.speed) < 15) {
                    way.away = 0f
                    way.speed = 0f
                }
                under = way.away
                if (whole > 0) aside = aside(aside, passed, under / whole)
                val hop = hops.step(QUICK, passed)
                waits() || hop || under != 0f
            }
            goes = false
            aside = 1f
            whole = 0f
            over = 0
            rests++
        }
    }

    /** It's the next picture that has them, unless nothing new has come after all. */
    private fun waits(): Boolean {
        if (from != null && waited++ > PATIENCE) from = null
        return from != null
    }

    companion object {
        /** More gently than everything else, as this is what one looks at: after half a second it's there. */
        const val QUICK = 12.57f

        /** It goes up by no more than so many times as much as there is to see. */
        private const val MOST = 2

        /** From more rows up it isn't a step any more. */
        private const val FAR = 3
        private const val PATIENCE = 30

        /** How much there still is to see of what's under the newest message: it's gone at once, and comes back over the last of the way. */
        fun aside(now: Float, passed: Float, left: Float) = max(now - passed / FADES, (0.1f - left) / FADES).coerceIn(0f, 1f)
        private const val FADES = 0.08f

        /**
         * How far everything has gone up between those two: by as much as the newest that was there [before] and is [now].
         * If there's none, as far as it can.
         */
        fun climbed(before: Map<Any, Float>, now: List<Pair<Any, Float>>): Float {
            val known = now.firstOrNull { it.first in before } ?: return Float.MAX_VALUE
            return known.second - before.getValue(known.first)
        }

        /** Those that have gone up more or less than that, and by how much. What wasn't there goes with the one under it. */
        fun apart(before: Map<Any, Float>, now: List<Pair<Any, Float>>): List<Pair<Any, Float>> {
            val all = climbed(before, now)
            var off = 0f
            return now.mapNotNull { (row, top) ->
                before[row]?.let { off = top - it - all }
                if (abs(off) < 1) null else row to off
            }
        }
    }
}

/**
 * The list of a chat, whose [rows] these are, on its way up. It goes on, unseen,
 * beyond its upper edge by [hidden]. [before]: what's to be done just before
 * it's laid out, which is that high.
 */
internal fun Modifier.climbs(climb: Climb, rows: Any, hidden: Dp, before: (Int) -> Unit) = layout { list, room ->
    before(room.maxHeight)
    fun all() = (room.maxHeight + hidden.roundToPx() + climb.over).let { list.measure(room.copy(minHeight = it, maxHeight = it)) }
    var all = all()
    while (climb.needs(rows, room.maxHeight)) all = all()
    val were = climb.over
    if (climb.sets(rows, room.maxHeight, Strand.FACE_AT.dp.toPx())) {
        if (climb.over != were) all = all()
        climb.parts()
    }
    val more = all.height - room.maxHeight
    layout(all.width, room.maxHeight) { all.placeWithLayer(0, -more) { translationY = climb.under } }
}
