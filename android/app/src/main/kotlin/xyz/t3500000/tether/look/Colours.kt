package xyz.t3500000.tether.look

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** What everything is painted with. Tether is dark, whatever the phone is set to. */
object Shade {
    /**
     * Grounds, each lighter than the one before: behind the list, behind a
     * chat, what lies on those (a field, a sheet), what lies on that (a
     * button, a row), and what's pressed or chosen there.
     */
    val side = Tone(0.176, 0.007, 275.0).color
    val ground = Tone(0.207, 0.01, 273.0).color
    val up = Tone(0.249, 0.013, 275.0).color
    val higher = Tone(0.294, 0.017, 277.0).color
    val highest = Tone(0.346, 0.02, 275.0).color

    /** Words, and less important ones, which are as light when the phone is set to more contrast. */
    val ink = Tone(0.94, 0.024, 84.0).color
    val dim get() = if (clearer) ink else usualDim
    val faint get() = if (clearer) ink else usualFaint
    private val usualDim = Tone(0.765, 0.014, 84.0).color
    private val usualFaint = Tone(0.66, 0.012, 84.0).color
    var clearer by mutableStateOf(false)

    /** Thin lines. */
    val rule = Tone(0.28, 0.014, 275.0).color

    /** Something went wrong, or will be gone; hanging up; switched on; careful. */
    val bad = Tone(0.7, 0.13, 22.0).color
    val leave = Tone(0.62, 0.15, 24.0).color
    val good = Tone(0.62, 0.1, 165.0).color
    val warned = Tone(0.84, 0.1, 88.0).color

    /** What leads out of Tether, whoever wrote it. */
    val link = Tone(0.76, 0.11, 250.0).color

    /** What's said for a moment, over everything: light with dark words. */
    val paper = Tone(0.94, 0.012, 75.0).color
    val print = Tone(0.22, 0.015, 275.0).color
}
