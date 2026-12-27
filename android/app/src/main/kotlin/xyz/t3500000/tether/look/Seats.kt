package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import kotlin.math.max
import kotlin.math.min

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
     * Everybody in a call. A number says that somebody's picture moves, and
     * how high it is for its width. The last one is you.
     */
    fun inCall(shapes: List<Float?>, size: Size): List<Line.Seat> {
        val wide = size.width
        val high = size.height
        val count = shapes.size
        val small = wide < 560
        if (count == 0) return emptyList()
        val cameras = shapes.any { it != null }
        if (count == 2 && cameras) return two(shapes, wide, high, small)
        if (cameras) return tiles(shapes, wide, high, small)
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
        return rows.seats.map { it.copy(at = it.at - Offset(0f, 16f), width = max(across, 24f)) }
    }

    /** In one row under a shared screen. */
    fun strip(shapes: List<Float?>, size: Size): List<Line.Seat> {
        val count = shapes.size
        val gap = gapInStrip(count, size.width)
        val across = min(min(66f, size.height * 0.4f), gap * 0.78f)
        // Names are under them, or on both sides.
        val high = size.height * (if (crowded(count, size.width)) 0.5f else 0.4f)
        return shapes.mapIndexed { at, moving ->
            val off = (at - (count - 1) / 2f) * gap
            val middle = Offset(size.width / 2 + off, high + (if (at % 2 == 0) -4 else 5))
            if (moving == null) return@mapIndexed Line.Seat(middle, across)
            val shape = moving.coerceIn(0.75f, 1.34f)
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

    /** The other one is large, and you're small under them; or beside them, on a phone that's on its side. */
    private fun two(shapes: List<Float?>, wide: Float, high: Float, small: Boolean): List<Line.Seat> {
        // How large yours is, by its shape.
        val mine = shapes[1]?.let { shape ->
            val long = if (small) 120f else 200f
            if (shape > 1) Size(long * 0.75f, long) else Size(long * 1.4f, long * 1.4f * shape.coerceIn(0.5625f, 1f))
        }
        if (high < 420 && wide > high * 1.4f) {
            val tall = high - 20
            val mineWide = min(mine?.width ?: 84f, wide * 0.24f)
            val shape = shapes[0]?.coerceIn(0.5625f, 1.34f)
            val round = min(tall * 0.6f, 150f)
            val across = shape?.let { min(tall / it, wide - mineWide - 72) } ?: round
            val left = max((wide - across - mineWide - 44) / 2, 10f)
            val right = wide - left - mineWide / 2
            return listOf(
                shape?.let { Line.Seat(Offset(left + across / 2, high / 2), across, across * it) }
                    ?: Line.Seat(Offset(left + across / 2, high / 2 - 10), round),
                mine?.let { Line.Seat(Offset(right, high / 2), mineWide, min(mineWide * it.height / it.width, tall)) }
                    ?: Line.Seat(Offset(right, high / 2 - 10), min(round, 84f)),
            )
        }
        val mineHigh = mine?.height ?: 84f
        val room = max(high - (if (mine == null) mineHigh + 26 else mineHigh) - (if (small) 60 else 66), 80f)
        val most = wide * (if (small) 0.93f else 0.92f)
        val first = shapes[0]?.let { shape ->
            // As large as there's room, even if a little of it is cut off.
            val tall = min(
                if (small) shape.coerceIn(0.75f, 1.5f) else shape.coerceIn(0.5625f, 1.34f),
                max(room / most, if (small) 0.75f else 0.5625f),
            )
            val across = min(most, room / tall)
            Line.Seat(Offset(wide / 2, 10 + room / 2), across, across * tall)
        } ?: Line.Seat(Offset(wide / 2, 44 + (room - 34) / 2), min(170f, room - 44).coerceAtLeast(40f))
        val second = mine?.let { Line.Seat(Offset(wide / 2, high - 10 - it.height / 2), it.width, it.height) }
            ?: Line.Seat(Offset(wide / 2, high - 36 - mineHigh / 2), mineHigh)
        return listOf(first.upright(), second.upright())
    }

    /** Cameras get pictures of the same size, as large as there's room for. */
    private fun tiles(shapes: List<Float?>, wide: Float, high: Float, small: Boolean): List<Line.Seat> {
        val count = shapes.size
        val usual = shapes.filterNotNull().average().toFloat()
        val shape = if (small) usual.coerceIn(0.75f, 1.2f) else usual.coerceIn(0.5625f, 1f)
        val beside = if (small) 26f else 44f
        val under = if (small) 34f else 40f
        var best = 0f
        var per = 1
        for (some in 1..count) {
            val rows = rows(count, some)
            val across = min((wide - 28 - beside * (some - 1)) / some, (high - 24 - under * (rows - 1)) / rows / shape)
            if (across > best + 2) {
                best = across
                per = some
            }
        }
        val across = max(best, 40f)
        val tall = across * shape
        val whole = (tall + under) * rows(count, per)
        val seats = ToAndFro(per, cell = across + beside).seats(count, wide, whole).seats
        val top = Offset(0f, (high - whole) / 2)
        return seats.zip(shapes) { seat, camera ->
            if (camera == null) {
                seat.copy(at = seat.at + top, width = min(min(tall, across) * 0.6f, 170f))
            } else {
                seat.copy(at = seat.at + top, width = across, height = tall)
            }
        }
    }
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
