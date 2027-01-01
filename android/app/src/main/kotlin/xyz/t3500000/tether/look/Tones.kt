package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.LinearGradientShader
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.text.TextStyle
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import xyz.t3500000.tether.core.HueColours
import xyz.t3500000.tether.core.HueTone
import xyz.t3500000.tether.core.hueColours
import xyz.t3500000.tether.core.hueWay

/**
 * A colour as eyes see it (OKLCH): how light it is from 0 to 1, how strong
 * from grey at 0 to about 0.3, and of which kind, as an angle. So everybody's
 * stands out as much as anybody else's.
 */
typealias Tone = HueTone

/** As screens have it. */
val Tone.color: Color
    get() {
        val turn = angle * PI / 180
        val a = strong * cos(turn)
        val b = strong * sin(turn)
        val long = (light + 0.3963377774 * a + 0.2158037573 * b).pow(3)
        val middle = (light - 0.1055613458 * a - 0.0638541728 * b).pow(3)
        val short = (light - 0.0894841775 * a - 1.2914855480 * b).pow(3)
        return Color(
            part(4.0767416621 * long - 3.3077115913 * middle + 0.2309699292 * short),
            part(-1.2684380046 * long + 2.6097574011 * middle - 0.3413193965 * short),
            part(-0.0041960863 * long - 0.7034186147 * middle + 1.7076147010 * short),
        )
    }

/** How far it is from one to the other, round the circle of all kinds: 180 at most. */
fun apart(one: Tone, other: Tone): Double = abs((other.angle - one.angle + 540).mod(360.0) - 180)

private fun part(linear: Double): Float {
    val within = linear.coerceIn(0.0, 1.0)
    return (if (within <= 0.0031308) 12.92 * within else 1.055 * within.pow(1 / 2.4) - 0.055).toFloat()
}

/**
 * Somebody's two colours. The ring round their picture, or the letters in its
 * place, their name and their piece of the line go from one to the other.
 * What's small or there to be tapped only wears the first. Which ones are
 * whose, and what they look like, the core says (core/src/hue.rs).
 */
class Hue internal constructor(val number: Int, private val looks: HueColours) {
    /** The first of them, for signs and buttons too, and the second. */
    val line = looks.first.color
    val second = looks.second.color

    /** From one to the other. */
    val both = listOf(line, tone(0.5f).color, second)

    /** That across a name, and round a picture. */
    val across: Brush = Brush.horizontalGradient(both)
    val ring: Brush = Tilted(both)

    /** Names beside pictures, on the usual ground, and what's after them. */
    val pale: Brush = Brush.horizontalGradient(listOf(0f, 0.5f, 1f).map { paler(tone(it)) })
    val after = paler(looks.second)

    /** Under the letters that are there without a picture, from the upper left to the lower right, and those. */
    val face = listOf(looks.upper.color, looks.lower.color)
    val letters = touch(0.965, 0.03)

    /** Words on the first. */
    val on = touch(0.215, 0.045)

    /** Small words on one of the grounds below. */
    val soft = touch(0.82, 0.035)

    /** Dark grounds with a touch of it, each lighter than the one before. */
    val low = touch(0.243, 0.036)
    val middle = touch(0.305, 0.057)
    val high = touch(0.365, 0.073)

    /** Under a reaction of theirs, and how many there are. */
    val mine = touch(0.29, 0.06)
    val count = looks.first.copy(light = 0.85, strong = looks.first.strong * 0.84).color

    /** What's between them: 0 is the first, and 1 the second. */
    internal fun tone(part: Float): Tone {
        val (one, other) = looks.first to looks.second
        val turn = (other.angle - one.angle + 540).mod(360.0) - 180
        return Tone(one.light + (other.light - one.light) * part, one.strong + (other.strong - one.strong) * part, one.angle + turn * part)
    }

    fun at(part: Float): Color = tone(part.coerceIn(0f, 1f)).color

    private fun paler(tone: Tone) = Tone(0.87, tone.strong * 0.8, tone.angle).color

    /** A touch of the first, on something this light. */
    private fun touch(light: Double, strong: Double) = Tone(light, strong, looks.first.angle).color

    override fun toString() = "Hue($number)"

    companion object {
        /** By their numbers. */
        val all: List<Hue> by lazy { hueColours().mapIndexed(::Hue) }

        fun of(number: Int): Hue = all.getOrElse(number) { all[0] }
    }
}

/** These words go from one of somebody's colours to the other. */
fun TextStyle.of(hue: Hue) = copy(brush = hue.across)

/** The same beside pictures, where they're lighter. */
fun TextStyle.beside(hue: Hue) = copy(brush = hue.pale)

/** Which way both colours of somebody go round them: to the right, and a little down. */
private val TILT = Offset(0.9f, 0.43f)

/** Colours across whatever it is that way. */
private class Tilted(private val colours: List<Color>) : ShaderBrush() {
    override fun createShader(size: Size) = tilt(size).let { LinearGradientShader(size.center - it, size.center + it, colours) }
}

/** From the middle of something this large to where the second colour is reached. */
fun tilt(size: Size) = Offset(size.width * TILT.x, size.height * TILT.y) / 2f

/** Which part of the way from one of their colours to the other that side of them has. */
fun spot(side: Offset): Float {
    val far = max(side.getDistance(), 0.001f)
    return (0.5f + (side.x * TILT.x + side.y * TILT.y) / far / 2).coerceIn(0f, 1f)
}

private val ways = ConcurrentHashMap<Int, List<Color>>()

/**
 * From somebody's colours to somebody else's: from so far between both of the
 * one's to so far between both of the other's.
 */
typealias Ways = (from: Hue, leaves: Float, to: Hue, comes: Float) -> List<Color>

/** Straight over, … */
fun way(from: Hue, leaves: Float, to: Hue, comes: Float): List<Color> = known(from, leaves, to, comes, lingers = false)

/** … and where a piece of the line has nothing else on it: it stays with each of them for a while. */
fun lingering(from: Hue, leaves: Float, to: Hue, comes: Float): List<Color> = known(from, leaves, to, comes, lingers = true)

/** The core says what's between them. */
private fun known(from: Hue, leaves: Float, to: Hue, comes: Float, lingers: Boolean): List<Color> {
    // As exact as anybody sees.
    val one = (leaves * 8).roundToInt()
    val other = (comes * 8).roundToInt()
    return ways.getOrPut(((from.number * 100 + to.number) * 100 + one * 10 + other) * 2 + if (lingers) 1 else 0) {
        hueWay(from.tone(one / 8f), to.tone(other / 8f), lingers).map { it.color }
    }
}
