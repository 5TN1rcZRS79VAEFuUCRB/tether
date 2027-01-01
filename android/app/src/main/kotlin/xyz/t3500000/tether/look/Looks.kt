package xyz.t3500000.tether.look

import android.animation.ValueAnimator
import android.app.UiModeManager
import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import androidx.annotation.Keep
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit

/** What can be chosen about how Tether looks. It's kept on this phone. */
object Looks {
    private var kept: SharedPreferences? = null

    /** The phone's own animations are off. */
    var calm by mutableStateOf(false)
        private set
    private var movingState by mutableStateOf(true)
    private var strungState by mutableStateOf(true)

    /** The line runs through chats. */
    var strung: Boolean
        get() = strungState
        set(on) {
            strungState = on
            kept?.edit { putBoolean(LINE, on) }
        }

    /** The line sways and trembles. */
    var moving: Boolean
        get() = movingState
        set(on) {
            movingState = on
            kept?.edit { putBoolean(MOVEMENT, on) }
        }

    /** Nothing moves by itself: chosen here, or because the phone's animations are off. */
    val still get() = calm || !movingState

    /** What changes now is just there. */
    val jumps get() = still || !InSight.now

    /**
     * Before anything is drawn. Each state here, and of who has which colour,
     * has to be made by then: a page can't read one that another thread makes
     * while it's being drawn.
     */
    fun open(context: Context) {
        kept = context.getSharedPreferences("look", Context.MODE_PRIVATE).also {
            strungState = it.getBoolean(LINE, true)
            movingState = it.getBoolean(MOVEMENT, true)
        }
        follow(context)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            // Also while Tether is in front: with the battery saver, say.
            heard = ValueAnimator.DurationScaleChangeListener { calm = it == 0f }.also(ValueAnimator::registerDurationScaleChangeListener)
        }
        Hues.forget()
    }

    /** Android forgets whoever listens if nothing else holds them. As nobody reads this, it would be left out of the app that people get. */
    @Keep
    private var heard: Any? = null

    /** What the phone is set to, whenever Tether comes back on the screen. */
    fun follow(context: Context) {
        calm = !ValueAnimator.areAnimatorsEnabled()
        Shade.clearer = Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
            context.getSystemService(UiModeManager::class.java).contrast >= 0.5f
    }

    private const val LINE = "line"
    private const val MOVEMENT = "movement"
}
