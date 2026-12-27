package xyz.t3500000.tether.look

import androidx.compose.ui.graphics.Color
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin
import xyz.t3500000.tether.core.hueTones

/**
 * A colour as eyes see it (OKLCH): how light it is from 0 to 1, how strong
 * from grey at 0 to about 0.3, and of which kind, as an angle. So everybody's
 * stands out as much as anybody else's.
 */
data class Tone(val light: Double, val strong: Double, val kind: Double) {
    /** As screens have it. */
    val color: Color
        get() {
            val angle = kind * PI / 180
            val a = strong * cos(angle)
            val b = strong * sin(angle)
            val long = (light + 0.3963377774 * a + 0.2158037573 * b).pow(3)
            val middle = (light - 0.1055613458 * a - 0.0638541728 * b).pow(3)
            val short = (light - 0.0894841775 * a - 1.2914855480 * b).pow(3)
            return Color(
                part(4.0767416621 * long - 3.3077115913 * middle + 0.2309699292 * short),
                part(-1.2684380046 * long + 2.6097574011 * middle - 0.3413193965 * short),
                part(-0.0041960863 * long - 0.7034186147 * middle + 1.7076147010 * short),
            )
        }

    private fun part(linear: Double): Float {
        val within = linear.coerceIn(0.0, 1.0)
        return (if (within <= 0.0031308) 12.92 * within else 1.055 * within.pow(1 / 2.4) - 0.055).toFloat()
    }
}

/**
 * Somebody's colour: their name, the ring round their picture, their piece of
 * the line and whatever else is theirs wear it. Which one is whose, and what
 * they look like, the core says (core/src/hue.rs).
 */
class Hue private constructor(val number: Int, looks: Looks) {
    private class Looks(val light: Double, val strong: Double, val angle: Double, val ground: Double, val touch: Double)

    /** The colour itself, for lines and names. */
    val line = Tone(looks.light, looks.strong, looks.angle).color

    /** Words on it. */
    val on = looks.touch(0.215, 0.035)

    /** Names under pictures, on the usual ground. */
    val name = looks.paler(0.9, 0.53)

    /** Small words on one of the grounds below. */
    val soft = looks.touch(0.82, 0.027)

    /** Dark grounds with a touch of it, each lighter than the one before. */
    val low = looks.touch(0.238, 0.02)
    val middle = looks.touch(0.3, 0.034)
    val high = looks.touch(0.36, 0.046)

    /** Under a reaction of theirs, and how many there are. */
    val mine = looks.touch(0.285, 0.038)
    val count = looks.paler(0.85, 0.84)

    override fun toString() = "Hue($number)"

    companion object {
        /** By their numbers. */
        val all: List<Hue> by lazy {
            hueTones().mapIndexed { number, tone ->
                Hue(number, Looks(tone.light, tone.strong, tone.angle, tone.ground, tone.touch))
            }
        }

        fun of(number: Int): Hue = all.getOrElse(number) { all[0] }

        /** The same, only this light, and with this much of its strength. */
        private fun Looks.paler(light: Double, part: Double) = Tone(light, strong * part, angle).color

        /** A touch of it, on something this light. */
        private fun Looks.touch(light: Double, strong: Double) = Tone(light, strong * touch, ground).color
    }
}
