package xyz.t3500000.tether.look

import android.view.WindowManager
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogWindowProvider
import kotlin.math.abs
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** There's a call over everything: nothing opens over that. */
val LocalCovered = compositionLocalOf { false }

/**
 * For a window with nothing to write in, or nothing yet: if there's the keyboard, it stays where it is, and the window goes
 * [over] it. Without this, all that's under the window would be elsewhere at once, and back once it's closed.
 */
@Composable
internal fun OverKeyboard(over: Boolean = true) {
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window
    val keyboard = LocalSoftwareKeyboardController.current
    DisposableEffect(window, over) {
        if (over) {
            window?.addFlags(WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM)
        } else if (window != null && window.attributes.flags and WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM != 0) {
            window.clearFlags(WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM)
            // From now on it's for this one.
            keyboard?.show()
        }
        onDispose {}
    }
}

/** The sheet all this is on has come to rest: now there's time to make what takes long. */
internal val LocalArrived = compositionLocalOf { true }

/**
 * Something from the bottom of the screen, in reach of a thumb. What's chosen
 * on it happens once it has slid away: `close(then)`.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Sheet(
    onDone: () -> Unit,
    /** Off for something that scrolls by itself. */
    scrolls: Boolean = true,
    /** Somebody writes on it. */
    types: Boolean = false,
    content: @Composable ColumnScope.(close: (then: () -> Unit) -> Unit) -> Unit,
) {
    if (LocalCovered.current) return
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val goes = state.targetValue == SheetValue.Hidden && (state.isAnimationRunning || state.currentValue == SheetValue.Hidden)
    // Slid down behind the keyboard, it would be there again for a moment while that goes as well.
    val seen by animateFloatAsState(if (goes && types) 0f else 1f, tween(200), label = "seen")
    // Of the sheet's own window.
    var keyboard by remember { mutableStateOf<Keyboard?>(null) }
    var arrived by remember { mutableStateOf(false) }
    LaunchedEffect(state) {
        state.comesTo(SheetValue.Expanded)
        arrived = true
    }
    ModalBottomSheet(
        onDone,
        Modifier.graphicsLayer {
            alpha = seen
            translationY = -(keyboard?.more(this) ?: 0f)
        },
        state, shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp),
        containerColor = Shade.up, contentColor = Shade.ink, scrimColor = Behind,
        dragHandle = { Box(Modifier.padding(top = 10.dp, bottom = 14.dp).size(36.dp, 4.dp).background(Shade.highest, CircleShape)) },
    ) {
        OverKeyboard(!types)
        // By itself it would stay until all of the sheet is gone, and then be gone at once.
        val puts = LocalSoftwareKeyboardController.current
        LaunchedEffect(goes) { if (goes && types) puts?.hide() }
        val room = rememberKeyboard()
        SideEffect { keyboard = room }
        CompositionLocalProvider(LocalGround provides Ground.Window, LocalArrived provides arrived) {
            Column(
                Modifier.fillMaxWidth().then(if (scrolls) Modifier.verticalScroll(rememberScrollState()) else Modifier)
                    .navigationBarsPadding().padding(start = 14.dp, end = 14.dp, bottom = 16.dp),
                Arrangement.spacedBy(14.dp),
            ) {
                content { then ->
                    scope.launch {
                        val goes = launch { state.hide() }
                        val seen = launch {
                            state.comesTo(SheetValue.Hidden)
                            goes.cancel()
                        }
                        goes.join()
                        seen.cancel()
                    }.invokeOnCompletion {
                        onDone()
                        then()
                    }
                }
            }
        }
    }
}

/** Until it's [there], or goes on by less than anybody sees, which it does for a while. */
@OptIn(ExperimentalMaterial3Api::class)
private suspend fun SheetState.comesTo(there: SheetValue) {
    // While it moves, its current value is the one it had before.
    snapshotFlow { targetValue == there && (isAnimationRunning || currentValue == there) }.first { it }
    var last = withFrameNanos { requireOffset() }
    var moved = false
    while (isAnimationRunning && targetValue == there) {
        val now = withFrameNanos { requireOffset() }
        val step = abs(now - last)
        if (moved && step < 1f) return
        moved = moved || step > 1f
        last = now
    }
}

/** Whom a sheet is about. */
@Composable
fun SheetHead(name: String, picture: ImageBitmap?) {
    Row(Modifier.padding(horizontal = 2.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Avatar(name, 40.dp, picture)
        Text(name, Modifier.semantics { heading() }, style = title(19.0), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A window in the middle of the screen, over everything else but a call: it's there again after that. */
@Composable
fun Panel(
    title: String,
    onDone: () -> Unit,
    buttons: @Composable RowScope.() -> Unit,
    /** There's something to write in. */
    types: Boolean = false,
    content: @Composable () -> Unit,
) {
    if (LocalCovered.current) return
    Dialog(onDone) {
        if (!types) OverKeyboard()
        CompositionLocalProvider(
            LocalGround provides Ground.Window,
            LocalContentColor provides Shade.ink,
            LocalTextStyle provides panelWords,
        ) {
            Column(
                Modifier.widthIn(max = 440.dp).fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(Shade.up)
                    .semantics { paneTitle = title }.padding(20.dp),
                Arrangement.spacedBy(12.dp),
            ) {
                Text(title, Modifier.semantics { heading() }, style = title(19.0))
                Eases(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()), apart = 10.dp, content = content)
                Row(Modifier.fillMaxWidth().padding(top = 6.dp), Arrangement.spacedBy(10.dp), content = buttons)
            }
        }
    }
}

private val panelWords = look(15.0)

/** Asks before something's done, or for what it needs. */
@Composable
fun Ask(
    title: String,
    action: String,
    ready: Boolean,
    onCancel: () -> Unit,
    onAction: () -> Unit,
    /** Something will be gone. */
    danger: Boolean = false,
    busy: Boolean = false,
    cancel: String = "Cancel",
    types: Boolean = false,
    content: @Composable () -> Unit = {},
) = Panel(
    title, onCancel,
    buttons = {
        val half = Modifier.weight(1f)
        QuietButton(cancel, half, onClick = onCancel)
        if (danger) RedButton(action, half, enabled = ready, busy = busy, onClick = onAction)
        else MainButton(action, half, enabled = ready, busy = busy, onClick = onAction)
    },
    types,
) { CompositionLocalProvider(LocalContentColor provides Shade.dim) { content() } }
