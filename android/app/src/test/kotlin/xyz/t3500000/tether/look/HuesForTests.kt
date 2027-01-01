package xyz.t3500000.tether.look

import androidx.compose.ui.graphics.Color
import xyz.t3500000.tether.core.HueColours
import xyz.t3500000.tether.core.HueTone

/** Somebody's colours without the core, which isn't there in these tests. */
internal fun hueAt(angle: Int): Hue {
    val first = HueTone(0.8, 0.12, angle.toDouble())
    val second = HueTone(0.75, 0.14, angle + 46.0)
    return Hue(angle, HueColours(first, second, upper = first, lower = second))
}

/** And only the beginning and the end of a way between them. */
internal fun straight(from: Hue, leaves: Float, to: Hue, comes: Float): List<Color> = listOf(from.at(leaves), to.at(comes))
