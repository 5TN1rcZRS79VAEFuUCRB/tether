package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.PathNode
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The line everybody is on: how it moves, where people are on it, its knot and its colours. */
class LookTest {
    private fun onALine(count: Int): Line {
        val line = Line(thick = 5f, slack = 1.1f)
        val seats = ToAndFro(per = 3).seats(count, 900f, 500f).seats
        line.set(Size(900f, 500f), seats.mapIndexed { at, seat -> Line.Tied("$at") to seat.copy(width = 100f) })
        return line
    }

    private fun Line.run(seconds: Double): Boolean {
        var busy = true
        repeat((seconds * 60).toInt()) { busy = step(1 / 60f, sway = 0f) }
        return busy
    }

    private fun assertNear(wanted: Offset, there: Offset?, most: Float = 0.5f) {
        assertNotNull("nobody's there", there)
        assertTrue("$there and $wanted", (there!! - wanted).getDistance() < most)
    }

    @Test
    fun comesToRestWhereEverybodyBelongs() {
        val line = onALine(5)
        assertFalse("it never stops", line.run(8.0))
        for ((id, home) in listOf("0" to Offset(150f, 125f), "2" to Offset(750f, 125f), "3" to Offset(750f, 375f), "4" to Offset(450f, 375f))) {
            assertNear(home, line.knot(id)?.at)
            assertEquals(1f, line.knot(id)!!.scale)
        }
        // It hangs down between two next to each other.
        assertTrue(line.points(0, 2)[1].y > 135)
    }

    /** On a tablet two people can be far apart. */
    @Test
    fun aLongPieceDoesntHangDeep() {
        fun middle(deepest: Float): Float {
            val line = Line(thick = 3.2f, slack = 1.2f, deepest = deepest)
            val seats = listOf(60f, 760f).map { Line.Tied("$it") to Line.Seat(Offset(it, 50f), 56f) }
            line.set(Size(820f, 104f), seats, calm = true)
            return line.points(0, 2)[1].y - 50
        }
        assertEquals(18f, middle(18f), 1f)
        assertTrue(middle(Float.POSITIVE_INFINITY) > 100)
    }

    @Test
    fun whoeverIsPulledAtTakesTheNextAlongAndComesBack() {
        val line = onALine(3)
        line.run(8.0)
        line.hold("2", Offset(880f, 480f))
        line.run(3.0)
        assertTrue(line.knot("2")!!.at.y > 380)
        val next = line.knot("1")!!.at
        assertTrue("$next", next.x > 455 && next.y > 255)
        line.hold("2", null)
        assertFalse(line.run(8.0))
        assertNear(Offset(750f, 250f), line.knot("2")?.at)
    }

    /** The line is there with a voice, and goes a little after it. */
    @Test
    fun tremblesWithAVoiceAtOnce() {
        val line = onALine(3)
        line.run(8.0)
        val straight = line.points(0, 40)
        line.setLoud("1", 1f)
        line.run(0.05)
        assertTrue(line.loud(line.knot("1")!!) > 0.8)
        assertTrue(line.points(0, 40).zip(straight) { a, b -> (a - b).getDistance() }.max() > 3)
        line.setLoud("1", 0f)
        line.run(0.05)
        assertTrue(line.loud(line.knot("1")!!) > 0.4)
        line.run(0.4)
        assertTrue(line.loud(line.knot("1")!!) < 0.02)
    }

    /** For whoever doesn't want anything to move, whoever talks only has a shine around them. */
    @Test
    fun nothingTremblesWhenItMayNotMove() {
        val line = Line(thick = 5f, slack = 1.1f)
        val people = listOf(100f, 400f).mapIndexed { at, x -> Line.Tied("$at") to Line.Seat(Offset(x, 100f), 90f) }
        line.set(Size(500f, 200f), people)
        line.setLoud("0", 1f)
        line.run(1.0)
        assertTrue(line.knot("0")!!.scale > 1)
        line.set(Size(500f, 200f), people, calm = true)
        assertEquals(1f, line.loud(line.knot("0")!!))
        assertEquals(1f, line.knot("0")!!.scale)
        val hanging = line.points(0, 40)
        line.setLoud("0", 0f)
        assertEquals(0f, line.loud(line.knot("0")!!))
        assertEquals(hanging, line.points(0, 40))
    }

    @Test
    fun goesAroundWhoeverIsWider() {
        val line = Line(thick = 5f, slack = 1.1f)
        val above = Line.Seat(Offset(600f, 100f), 100f)
        val below = Line.Seat(Offset(600f, 380f), 320f, 180f, into = Offset(1f, 0f))
        line.set(Size(800f, 500f), listOf(Line.Tied("a") to above, Line.Tied("b") to below), calm = true)
        for (spot in line.points(0, 40)) if (spot.y > 380 - 90) assertTrue("over the tile at $spot", spot.x >= 600 + 160 - 0.01)
    }

    @Test
    fun staysCalmWhenPicturesAreLate() {
        val line = onALine(6)
        repeat(600) { line.step(2f, sway = 1f) }
        for (id in 0 until 6) {
            val at = line.knot("$id")!!.at
            assertTrue("$at", at.x in 0f..900f && at.y in 0f..500f)
        }
    }

    /** When the whole page with the line comes, everybody's on it already. */
    @Test
    fun whoComesWithThePageIsThereAtOnce() {
        val people = listOf(100f, 300f, 500f).mapIndexed { at, x -> Line.Tied("$at") to Line.Seat(Offset(x, 100f), 90f) }
        fun line(there: Boolean) = Line(thick = 5f, slack = 1.1f).apply { set(Size(600f, 200f), people.take(2), there = there) }
        assertEquals("one after the other", 0f, line(there = false).knot("1")!!.scale)
        val line = line(there = true)
        assertEquals(1f, line.knot("1")!!.scale)
        val hanging = line.points(0, 40)
        line.run(5.0)
        hanging.zip(line.points(0, 40)) { before, after -> assertNear(before, after) }
        line.set(Size(600f, 200f), people, there = true)
        assertEquals("whoever comes later grows", 0f, line.knot("2")!!.scale)
    }

    /** Whoever stays keeps their place on the way to the new one; whoever's new begins small. */
    @Test
    fun peopleComeAndGo() {
        val line = onALine(3)
        line.settle()
        val seats = ToAndFro(per = 3).seats(3, 900f, 700f).seats
        line.set(Size(900f, 700f), listOf("0" to 0, "new" to 1, "2" to 2).map { (id, at) -> Line.Tied(id) to seats[at].copy(width = 100f) })
        assertNear(Offset(150f, 250f), line.knot("0")?.at, 0.01f)
        assertEquals(0f, line.knot("new")!!.scale)
        assertNull(line.knot("1"))
        line.run(8.0)
        assertNear(Offset(150f, 350f), line.knot("0")?.at)
        assertEquals(1f, line.knot("new")!!.scale)
    }

    @Test
    fun rowsGoToAndFro() {
        val rows = ToAndFro(per = 3).seats(5, 900f, 500f)
        assertEquals(300f, rows.room.width)
        assertEquals(listOf(150f, 450f, 750f, 750f, 450f), rows.seats.map { it.at.x })
        assertEquals(Offset(1f, 0f), rows.seats[3].into)
    }

    /** In a call everybody has room, whatever the screen is like, also when your camera is on. */
    @Test
    fun everybodyHasRoomInACall() {
        val screens = listOf(
            320f to 380f, 360f to 520f, 402f to 640f, 700f to 240f, 820f to 1000f, 1180f to 640f, 375f to 300f, 900f to 330f,
        )
        for ((wide, high) in screens) for (count in 1..9) for (mine in listOf(null, 9 / 16f, 1f, 16 / 9f)) {
            check(Seats.inCall(count, mine, Size(wide, high)), wide, high, "$count, $mine in $wide x $high")
            check(Seats.strip(count, mine, Size(wide, 122f)), wide, 122f, "$count, $mine under a screen in $wide")
        }
    }

    /** Your own picture, the only one that moves, is in the corner, and no larger than it is there beside others' pictures. */
    @Test
    fun yourPictureIsInTheCorner() {
        val (other, you) = Seats.inCall(2, 1.5f, Size(390f, 640f))
        assertNull(other.height)
        assertEquals(195f, other.at.x)
        assertEquals(Line.Seat(Offset(390 - 14 - 52f, 640 - 10 - 78f), 104f, 156f).upright(), you)
        // Sideways it's beside them.
        val seats = Seats.inCall(3, 9 / 16f, Size(850f, 260f))
        assertTrue("$seats", seats.dropLast(1).all { it.at.x + it.width / 2 < seats.last().at.x - seats.last().width / 2 })
        assertEquals(836f, seats.last().let { it.at.x + it.width / 2 }, 0.01f)
    }

    /** Under a shared screen their names don't run into each other. */
    @Test
    fun namesHaveRoomUnderAScreen() {
        for (wide in listOf(320f, 360f, 411f, 820f)) for (count in 1..12) {
            val names = Seats.strip(count, null, Size(wide, 122f)).map { seat ->
                val most = Seats.nameInStrip(seat.at.x, count, wide)
                seat.at.x - most / 2..seat.at.x + most / 2
            }
            val sides = if (Seats.crowded(count, wide)) 2 else 1
            names.forEachIndexed { at, name ->
                val what = "$name of $count in $wide"
                assertTrue(what, name.start > 0 && name.endInclusive < wide)
                assertTrue(what, name.endInclusive - name.start > 35)
                if (at >= sides) assertTrue(what, name.start > names[at - sides].endInclusive)
            }
        }
    }

    private fun check(seats: List<Line.Seat>, wide: Float, high: Float, what: String) {
        seats.forEachIndexed { at, seat ->
            assertTrue("$what: $seat is small", min(seat.width, seat.high) > 20)
            assertTrue("$what: $seat", seat.at.x - seat.width / 2 >= 0 && seat.at.x + seat.width / 2 <= wide)
            assertTrue("$what: $seat", seat.at.y - seat.high / 2 >= 0 && seat.at.y + seat.high / 2 <= high)
            for (other in seats.take(at)) {
                val off = seat.at - other.at
                // Computers' numbers have an end.
                val apart = abs(off.x) + 0.01 >= (seat.width + other.width) / 2 || abs(off.y) + 0.01 >= (seat.high + other.high) / 2
                assertTrue("$what: $at is over another", apart)
            }
        }
    }

    // How loud a voice is.

    /** One after the other, so many 10 ms of so many decibels, and how loud it's said to be at the end of each. */
    private fun after(vararg parts: Pair<Int, Double>): List<Float> {
        val heard = Heard()
        var now = 1_000.0
        return parts.map { (times, decibels) ->
            repeat(times) {
                now += 0.01
                heard.sound(10.0.pow(decibels / 20), 0.01, now)
            }
            heard.loudness(now)!!
        }
    }

    @Test
    fun aVoiceIsThereAtOnceAndSoonGone() {
        val loud = after(200 to -70.0, 1 to -30.0, 1 to -16.0, 3 to -70.0, 30 to -70.0)
        assertEquals(0f, loud[0])
        assertTrue("$loud", loud[1] in 0.5f..0.6f)
        assertTrue(loud[2] > 0.99)
        assertTrue("$loud: it isn't missed when it's asked for now and then", loud[3] in 0.7f..0.95f)
        assertEquals(0f, loud[4])
    }

    @Test
    fun aNoiseThatStaysIsNoVoice() {
        // A fan starts. After three seconds it's known, and a voice still shows.
        val loud = after(200 to -90.0, 10 to -38.0, 320 to -38.0, 3 to -20.0, 100 to -38.0)
        assertTrue(loud[1] > 0.2)
        assertEquals(0f, loud[2])
        assertTrue(loud[3] > 0.6)
        assertEquals(0f, loud[4])
    }

    @Test
    fun aLongNoteStaysOne() = assertTrue(after(1 to -20.0, 1_000 to -18.0)[1] > 0.7)

    @Test
    fun nothingSaysHowLoudItIsOnceNoSoundComes() {
        val heard = Heard()
        assertNull(heard.loudness(5.0))
        heard.sound(0.1, 0.01, 5.0)
        assertNotNull(heard.loudness(5.4))
        assertNull(heard.loudness(5.6))
    }

    @Test
    fun largePiecesOfASoundFadeAsFastAsSmallOnes() {
        val small = Heard()
        val large = Heard()
        for (heard in listOf(small, large)) heard.sound(0.1, 0.01, 0.0)
        for (at in 1..4) small.sound(1e-5, 0.01, at / 100.0)
        large.sound(1e-5, 0.04, 0.04)
        assertEquals(small.loudness(0.04)!!, large.loudness(0.04)!!, 1e-6f)
        assertTrue(large.loudness(0.04)!! > 0.5)
    }

    @Test
    fun theKnotLiesAcrossTheLineAndTheTurnsBesideIt() {
        for ((post, thick) in listOf(5f to 5f, 3.2f to 3.2f, 20f to 10f)) {
            val knot = Hitch(post, thick)
            val (lower, upper, over) = knot.pieces.map(::ends)
            // The same upside down.
            assertTrue(lower.zip(upper) { a, b -> (a + b).getDistance() }.max() < 0.01)
            assertEquals(over.maxOf { it.y }, -over.minOf { it.y }, 0.01f)
            assertEquals(over.maxOf { it.x }, -over.minOf { it.x }, 0.01f)
            // As far as it hides what it's tied round.
            assertEquals(knot.half - knot.gap, over.maxOf { it.y }, 0.01f)
            assertTrue(over.all { it.x.isFinite() && it.y.isFinite() })
        }
    }

    /** Where its parts end. */
    private fun ends(piece: List<PathNode>) = piece.mapNotNull {
        when (it) {
            is PathNode.MoveTo -> Offset(it.x, it.y)
            is PathNode.LineTo -> Offset(it.x, it.y)
            is PathNode.ArcTo -> Offset(it.arcStartX, it.arcStartY)
            else -> null
        }
    }

    @Test
    fun coloursAreWhatBrowsersMakeOfThem() {
        fun hex(light: Double, strong: Double, kind: Double) = "%06x".format(Tone(light, strong, kind).color.toArgb() and 0xffffff)
        assertEquals("ffffff", hex(1.0, 0.0, 0.0))
        assertEquals("000000", hex(0.0, 0.0, 0.0))
        // Pure red is oklch(0.62796 0.25768 29.234).
        assertEquals("ff0000", hex(0.62796, 0.25768, 29.234))
        assertEquals("16171c", hex(0.207, 0.01, 273.0))
        assertEquals("f3eada", hex(0.94, 0.024, 84.0))
    }

    /** Where one row's piece of the line through a chat ends, the next one's begins, and goes the same way. */
    @Test
    fun theLineThroughAChatIsWhole() {
        for (right in listOf(true, false)) {
            val first = Strand.piece(Tie(last = false, right = right), Strand.FACE_AT, 0f, 90f)
            val middle = Strand.piece(Tie(first = false, last = false, right = right), 0f, 0f, 40f)
            val last = Strand.piece(Tie(first = false, right = right, below = Strand.FACE_AT), 0f, 0f, 60f)
            assertEquals(Offset(Strand.X, Strand.FACE_AT), first.a)
            for ((upper, lower, high) in listOf(Triple(first, middle, 90f), Triple(middle, last, 40f))) {
                assertNear(lower.a, upper.d - Offset(0f, high), 0.001f)
                // Straight down, both.
                assertEquals(upper.c.x, upper.d.x)
                assertEquals(lower.a.x, lower.b.x)
            }
            // To the middle of whoever is next, whose row it isn't.
            assertNear(Offset(Strand.X, 60 + Strand.FACE_AT), last.d, 0.001f)
            assertEquals(right, middle.at(0.5f).x > Strand.X)
        }
    }

    /** On its way up a chat is cut off somewhere, and where one writes the line goes on from there. */
    @Test
    fun theLineIsAsFarAsideWhereItsCutOff() {
        for (right in listOf(true, false)) {
            val side = if (right) 1 else -1
            val newest = Tie(right = right, below = Strand.END, ends = true)
            assertEquals("at the end it's upright", 0f, Strand.lean(newest, Strand.FACE_AT, 90f, -Strand.END), 0.01f)
            val piece = Strand.piece(newest, Strand.FACE_AT, Strand.FACE_AT + 19, 90f)
            for (part in 0..10) {
                val spot = piece.at(part / 10f)
                assertEquals(spot.x - Strand.X, Strand.lean(newest, Strand.FACE_AT, 90f, 90f - spot.y), 0.01f)
            }
            assertTrue(side * Strand.lean(newest, Strand.FACE_AT, 90f, 20f) > 1)
            val between = Tie(first = false, last = false, right = right)
            assertEquals(side * Strand.ASIDE, Strand.lean(between, 0f, 40f, 15f), 0.001f)
        }
    }

    /** What's behind something at either end doesn't count: what's seen of a piece goes all the way from 0 to 1. */
    @Test
    fun theLineIsAsFarAlongWhereItsCutOff() {
        val reach = Strand.reach(Tie(below = 20f, half = 15f), 10f, 5f, 100f)
        for ((y, along) in listOf(0f to -1f, 10f to -1f, 12.5f to -0.5f, 15f to 0f, 60f to 0.5f, 105f to 1f, 112.5f to 1.5f, 120f to 2f, 200f to 2f)) {
            assertEquals("$y", along, reach.along(y), 0.001f)
            if (y in 10f..120f) assertEquals("$along", (y - 10) / 110, reach.part(along), 0.001f)
        }
        // Between two of a few in a row there's nothing on it.
        val bare = Strand.reach(Tie(first = false, last = false), 0f, 0f, 40f)
        assertEquals(listOf(0f, 0f, 0.25f, 1f, 1f), listOf(-5f, 0f, 10f, 40f, 45f).map(bare::along))
        // Two signs that are too close to each other.
        val none = Strand.reach(Tie(below = 30f, half = 15f), 30f, 15f, 20f)
        assertEquals(listOf(-1f, 0f, 1f), listOf(30f, 45f, 46f).map(none::along))
        assertEquals(1f, none.part(2f), 0.001f)
    }

    /** It goes through both of somebody's colours beside what they say, and then through both of whoever is next. */
    @Test
    fun theLineGoesThroughEverybodysColours() {
        val (one, next) = hueAt(30) to hueAt(200)
        fun turns(tie: Tie) = Turns.beside(tie, one, next, ::straight)
        fun assertGoes(turns: Turns, vararg stops: Pair<Float, Color>) = stops.forEach { (along, colour) -> assertEquals("$along", colour, turns.at(along)) }
        for (back in listOf(false, true)) {
            val (from, to) = if (back) one.second to one.line else one.line to one.second
            assertGoes(turns(Tie(last = false, back = back)), 0f to from, 0.5f to one.at(0.5f), 1f to to)
            val third = 1 / 3f
            assertGoes(turns(Tie(back = back)), 0f to from, third to to, 2 * third to next.line, 1f to next.second)
            // That's your picture, and the line beside it goes on to your first colour.
            assertGoes(turns(Tie(ends = true, back = back)), 0f to from, 0.5f to to, 1f to next.second, 2f to next.second)
        }
        // Behind what's on it it's the same for whoever comes there and leaves from there.
        assertGoes(turns(Tie()), -1f to one.at(0.5f), 2f to next.at(0.5f))
        // From one that's almost the same as the next there's nowhere to go.
        val near = hueAt(30 + 46 + 2)
        assertEquals(near.line, Turns.beside(Tie(), one, near, ::straight).at((1 + 2 / 46f) / (2 + 2 / 46f)))
    }

    /** A sign of somebody's, and another one: to both of their colours from somebody else's, and the next time back. */
    @Test
    fun betweenTheSignsOfOnePersonTheLineGoesThereAndBack() {
        val (mine, theirs) = hueAt(300) to hueAt(100)
        val there = Turns.between(mine, theirs, ways = ::straight)
        val back = Turns.between(mine, theirs, back = true, ::straight)
        assertEquals(listOf(mine.line, mine.second, theirs.line, theirs.second), (0..3).map { there.at(it / 3f) })
        for (part in 0..12) assertNear(there.at(part / 12f), back.at(1 - part / 12f))
        assertEquals(theirs.at(0.5f), there.at(-1f))
        assertEquals(theirs.at(0.5f), back.at(2f))
    }

    /** At the end of a chat it's your second colour already, and goes on to the first all the way down to your picture. */
    @Test
    fun besideWhereOneWritesTheLineGetsToYourFirstColour() {
        val (mine, other) = hueAt(300) to hueAt(100)
        val end = Turns.home(mine.second, mine)
        assertEquals(mine.second to mine.line, end.at(0f) to end.at(1f))
        assertNear(lerp(mine.second, mine.line, 0.5f), end.at(0.5f))
        val above = Turns.home(other.line, mine)
        assertEquals(listOf(other.line, mine.second, mine.line), listOf(0f, 0.45f, 1f).map(above::at))
    }

    private fun assertNear(one: Color, other: Color) =
        listOf(one.red to other.red, one.green to other.green, one.blue to other.blue).forEach { (a, b) -> assertEquals("$one $other", a, b, 0.02f) }

    /** Round them, from the left to the right. */
    @Test
    fun aKnotHasTheColourOfTheRingItsTiedTo() {
        val around = (0..360 step 45).map { spot(Offset(cos(it * PI.toFloat() / 180), sin(it * PI.toFloat() / 180)) * 30f) }
        assertEquals("to the right it's nearly the second", 0.95f, around[0], 0.01f)
        assertEquals("below it's further than in the middle", 0.715f, around[2], 0.01f)
        assertEquals(0.05f, around[4], 0.01f)
        assertEquals(around.first(), around.last(), 0.001f)
        assertEquals("in the middle of them it's neither", 0.5f, spot(Offset.Zero), 0.001f)
    }

    /** What's behind a picture isn't drawn, and the rest is where it was. */
    @Test
    fun theLineBeginsUnderAPicture() {
        val whole = Strand.piece(Tie(), Strand.FACE_AT, 0f, 140f)
        val seen = Strand.piece(Tie(), Strand.FACE_AT, Strand.FACE_AT + 18, 140f)
        assertEquals(Strand.FACE_AT + 18, seen.a.y, 0.01f)
        assertNear(whole.d, seen.d, 0.001f)
        for (part in 0..10) {
            val spot = seen.at(part / 10f)
            assertTrue((0..400).minOf { (whole.at(it / 400f) - spot).getDistance() } < 0.4)
        }
    }

    /** What's read out about something that plays says where it began. A step from there is one from where it is by now. */
    @Test
    fun stepsWhilePlaying() {
        assertEquals(0.35f, stepped(0.15f, 0.1f, 0.3f), 0.0001f)
        assertEquals(0.25f, stepped(0.05f, 0.1f, 0.3f), 0.0001f)
        // Sent to a place.
        assertEquals(0.5f, stepped(0.5f, 0.1f, 0.3f), 0.0001f)
        // Not past its ends.
        assertEquals(1f, stepped(0.15f, 0.1f, 0.98f), 0.0001f)
        assertEquals(0f, stepped(0.05f, 0.1f, 0.02f), 0.0001f)
    }
}
