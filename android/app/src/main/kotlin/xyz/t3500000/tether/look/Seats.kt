package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt

/** Where everybody belongs on the line, in the room there is, in dp. */
object Seats {
    /** Beside each other, over the list of chats: how far they're apart, and how wide each is. */
    const val APART = 78f
    const val ACROSS = 56f

    // A little uneven, so it doesn't look like a table.
    private val uneven = floatArrayOf(-2f, 3f, 0f, 4f)

    fun besideEachOther(count: Int): List<Line.Seat> =
        List(count) { at -> Line.Seat(Offset(44 + at * APART, 42 + uneven[at % 4]), ACROSS) }

    /**
     * Everybody in a call in which nobody has a camera on, or only you: then
     * [mine] is how high your picture is for its width. The last one is you.
     * (Where others have theirs on, the core says where everybody is.)
     */
    fun inCall(count: Int, mine: Float?, size: Size): List<Line.Seat> {
        if (mine == null || count == 0) return round(count, size)
        val beside = size.height < 420 && size.width > size.height * 1.4f
        // In the corner, and as large as it is there beside others' pictures.
        val shape = mine.coerceIn(2 / 3f, 1.5f)
        val scale = ((if (beside) size.height * 1.3f else size.width) / 390).coerceIn(0.8f, 1.5f)
        val usual = (if (count == 2) 104f else 86f) * scale * sqrt(1.5f / shape)
        val width = min(usual, size.height * (if (beside) 0.8f else 0.4f) / shape)
        val high = width * shape
        val you = Line.Seat(Offset(size.width - 14 - width / 2, size.height - 10 - high / 2), width, high)
        if (beside) return round(count - 1, Size(size.width - width - 40, size.height)) + you
        val others = round(count - 1, Size(size.width, size.height - high - 24))
        return (if (count == 2) others.map { it.upright() } else others) + you.upright()
    }

    private fun round(count: Int, size: Size): List<Line.Seat> {
        val wide = size.width
        val high = size.height
        val small = wide < 560
        if (count == 0) return emptyList()
        if (count == 1) return listOf(Line.Seat(Offset(wide / 2, high * 0.46f), min(if (small) 150f else 196f, high * 0.4f)))
        if (count == 2 && small) {
            val across = min(150f, high * 0.27f)
            return listOf(0.3f, 0.74f).map { Line.Seat(Offset(wide / 2, high * it), across).upright() }
        }
        var per = if (small) (if (count > 6) 3 else 2) else min(count, if (wide > 1100) 5 else 4)
        // A phone on its side has room for one or two rows.
        while (!small && per < count && high / rows(count, per) < 110 && wide / (per + 1) > 90) per++
        val rows = ToAndFro(
            per, side = if (small) 8f else 24f, bottom = 10f, uneven = if (count == 2) 0f else if (small) 8f else 14f,
            cell = if (count == 2) 430f else 300f,
        ).seats(count, wide, high)
        val across = min(
            min(if (count == 2) 196f else 156f, rows.room.width * (if (small) 0.6f else 0.58f)), (rows.room.height - 46) * 0.72f,
        )
        val width = max(across, 24f)
        // Room for their names under them.
        return rows.seats.map { it.copy(at = Offset(it.at.x, max(it.at.y - 16, width / 2)), width = width) }
    }

    /** The same in one row under a shared screen. */
    fun strip(count: Int, mine: Float?, size: Size): List<Line.Seat> {
        val gap = gapInStrip(count, size.width)
        val across = min(min(66f, size.height * 0.4f), gap * 0.78f)
        // Names are under them, or on both sides.
        val high = size.height * (if (crowded(count, size.width)) 0.5f else 0.4f)
        return List(count) { at ->
            val off = (at - (count - 1) / 2f) * gap
            val middle = Offset(size.width / 2 + off, high + (if (at % 2 == 0) -4 else 5))
            if (mine == null || at < count - 1) return@List Line.Seat(middle, across)
            val shape = mine.coerceIn(0.75f, 1.34f)
            val width = min(min(size.height * 0.6f, 86f) / shape, gap * 0.8f)
            Line.Seat(middle, width, width * shape)
        }
    }

    /** So many in one row that their names would run into each other: every second one is over its picture then. */
    fun crowded(count: Int, wide: Float): Boolean = gapInStrip(count, wide) < 52

    /** How wide the name of somebody at [x] can be in that row. */
    fun nameInStrip(x: Float, count: Int, wide: Float): Float {
        val gap = gapInStrip(count, wide)
        return if (crowded(count, wide)) min(2 * gap - 6, 2 * min(x, wide - x) - 6) else gap - 6
    }

    private fun gapInStrip(count: Int, wide: Float) = min(160f, (wide - 16) / max(count, 1))

    private fun rows(count: Int, per: Int) = (count + per - 1) / per
}

/** Seats on a line that goes to and fro: the first row to the right, the next one back. */
class ToAndFro(
    /** How many in a row. */
    per: Int,
    /** Room that stays free at the sides and at the bottom. */
    private val side: Float = 0f,
    private val bottom: Float = 0f,
    /** How far they're off the row, so it doesn't look like a table. */
    private val uneven: Float = 0f,
    /** The most room for each. */
    private val cell: Float = Float.MAX_VALUE,
) {
    private val per = max(per, 1)

    /** The room for each, and all the seats, their `width` still to be said. */
    class Seated(val room: Size, val seats: List<Line.Seat>)

    fun seats(count: Int, wide: Float, high: Float): Seated {
        val rows = max((count + per - 1) / per, 1)
        val across = min((wide - 2 * side) / per, cell)
        val left = (wide - across * per) / 2
        val tall = (high - bottom) / rows
        val seats = List(count) { at ->
            val row = at / per
            val back = row % 2 == 1
            val place = if (back) per - 1 - at % per else at % per
            val seat = Line.Seat(Offset(left + across * (place + 0.5f), tall * (row + 0.5f) + off[at % 4] * uneven), 0f)
            when {
                per == 1 -> seat.upright()
                back -> seat.copy(into = seat.out, out = seat.into)
                else -> seat
            }
        }
        return Seated(Size(across, tall), seats)
    }

    private companion object {
        val off = floatArrayOf(-1f, 0.8f, -0.35f, 1f)
    }
}
