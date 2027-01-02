package xyz.t3500000.tether.look

import android.view.ViewTreeObserver
import android.view.WindowManager.LayoutParams
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** It slides by less than that from one picture to the next. */
private val AT_ONCE = 120.dp

/** What was over the page has taken its keyboard along by then, in milliseconds, */
private const val ALONG = 500L

/** and when the app is in front again, its own is there again. */
private const val AGAIN = 800L

/**
 * The room the keyboard takes at the bottom. Most often it comes and goes little by little, and this with it. When it's there
 * or gone at once, as when another window has it from then on, this gets there little by little all the same. While it isn't
 * [ours], it's there for a window over the page, which stays as it is.
 */
internal class Keyboard(private val ime: WindowInsets, private val scope: CoroutineScope, ours: Boolean) : WindowInsets {
    var ours by mutableStateOf(ours)

    /** How much it took as the app was left. Most often it's there again right after that, and then nothing has moved. */
    private var kept by mutableIntStateOf(0)

    /** Where it was when somebody last asked. */
    private var last: Int? = null

    /** How far this is from there. */
    private val way = Glide(0f)
    private var rest by mutableFloatStateOf(0f)
    private var going: Job? = null

    override fun getLeft(density: Density, layoutDirection: LayoutDirection) = 0
    override fun getTop(density: Density) = 0
    override fun getRight(density: Density, layoutDirection: LayoutDirection) = 0
    override fun getBottom(density: Density) = (now(density) + rest).roundToInt()

    /** How much more room this takes than the keyboard, in pixels. */
    fun more(density: Density): Float {
        now(density)
        return rest
    }

    private fun now(density: Density): Int {
        val now = if (ours) max(ime.getBottom(density), kept) else 0
        val step = (last ?: now) - now
        last = now
        if (!Looks.jumps && abs(step) > with(density) { AT_ONCE.toPx() }) {
            way.away += step
            rest = way.away
            if (going?.isActive != true) going = scope.launch { way.home(QUICK) { rest = it } }
        }
        return now
    }

    fun leaves(density: Density) {
        kept = if (ours) ime.getBottom(density) else 0
    }

    /**
     * In [front] it's ours, and under another window of the app that one's. What's there is still whose it was, until it's gone.
     * While another app is there it stays as it was.
     */
    suspend fun follows(density: Density, front: () -> Boolean?) {
        var before: Boolean? = null
        snapshotFlow(front).collectLatest { now ->
            val was = before
            before = now
            val high = snapshotFlow { ime.getBottom(density) }
            if (now == true) {
                if (!ours) withTimeoutOrNull(ALONG) { high.first { it == 0 } }
                ours = true
                if (kept > 0) withTimeoutOrNull(AGAIN) { high.first { it >= kept } }
                kept = 0
            } else if (now == false && was == true) {
                high.first { it == 0 }
                ours = false
            }
        }
    }
}

@Composable
internal fun rememberKeyboard(ours: Boolean = true): Keyboard {
    val ime = WindowInsets.ime
    val scope = rememberCoroutineScope()
    val keyboard = remember(ime, scope) { Keyboard(ime, scope, ours) }
    val density = LocalDensity.current
    val window = LocalWindowInfo.current
    val state = LocalLifecycleOwner.current.lifecycle.currentStateAsState()
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { keyboard.leaves(density) }
    LaunchedEffect(keyboard, density, window, state) {
        keyboard.follows(density) { window.isWindowFocused.takeIf { state.value == Lifecycle.State.RESUMED } }
    }
    return keyboard
}

/**
 * For what's about to open over the app, like the phone's photos: the keyboard would slide away over that, so it goes before.
 * Once the window it was for is in front again, so is the keyboard.
 */
internal class MakesWay(
    private val keyboard: SoftwareKeyboardController?, private val ime: WindowInsets, private val density: Density, private val window: WindowInfo,
) {
    private var went = false
    private var opened = false

    /** Something else is over the app. */
    private var covered by mutableStateOf(false)
    private val there get() = ime.getBottom(density) > 0

    fun go() {
        if (!there) return
        went = true
        keyboard?.hide()
    }

    /** Nothing of it is to be seen any more. */
    suspend fun gone() {
        if (went) withTimeoutOrNull(500) { snapshotFlow { there }.first { !it } }
    }

    fun covered(now: Boolean) {
        covered = now
        if (now) opened = went
    }

    suspend fun comesBack() = snapshotFlow { window.isWindowFocused && !covered }.collect { here ->
        if (!here || !opened) return@collect
        went = false
        opened = false
        keyboard?.show()
    }
}

@Composable
internal fun rememberMakesWay(): MakesWay {
    val keyboard = LocalSoftwareKeyboardController.current
    val ime = WindowInsets.ime
    val density = LocalDensity.current
    val window = LocalWindowInfo.current
    val way = remember(keyboard, ime, density, window) { MakesWay(keyboard, ime, density, window) }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { way.covered(true) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { way.covered(false) }
    LaunchedEffect(way) { way.comesBack() }
    return way
}

/**
 * Back from another app, Android has the keyboard come up if there's a field with the cursor, also when it had been put away
 * before. With this it only does when it was there.
 */
@Composable
internal fun StaysPutAway() {
    val window = LocalActivity.current?.window ?: return
    val view = LocalView.current
    val ime = WindowInsets.ime
    val density = LocalDensity.current
    fun starts(how: Int) = window.setSoftInputMode(window.attributes.softInputMode and LayoutParams.SOFT_INPUT_MASK_STATE.inv() or how)
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) {
        if (ime.getBottom(density) == 0) starts(LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN)
    }
    DisposableEffect(view, window) {
        // Once Android has gone by it.
        val back = ViewTreeObserver.OnWindowFocusChangeListener { if (it) view.post { starts(LayoutParams.SOFT_INPUT_STATE_UNSPECIFIED) } }
        view.viewTreeObserver.addOnWindowFocusChangeListener(back)
        onDispose { view.viewTreeObserver.removeOnWindowFocusChangeListener(back) }
    }
}
