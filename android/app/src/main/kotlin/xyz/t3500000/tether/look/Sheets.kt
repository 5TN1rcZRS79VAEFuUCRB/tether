package xyz.t3500000.tether.look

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
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import kotlinx.coroutines.launch

/** There's a call over everything: nothing opens over that. */
val LocalCovered = compositionLocalOf { false }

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
    content: @Composable ColumnScope.(close: (then: () -> Unit) -> Unit) -> Unit,
) {
    if (LocalCovered.current) return
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    ModalBottomSheet(
        onDone, sheetState = state, shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp),
        containerColor = Shade.up, contentColor = Shade.ink, scrimColor = Behind,
        dragHandle = { Box(Modifier.padding(top = 10.dp, bottom = 14.dp).size(36.dp, 4.dp).background(Shade.highest, CircleShape)) },
    ) {
        CompositionLocalProvider(LocalGround provides Ground.Window) {
            Column(
                Modifier.fillMaxWidth().then(if (scrolls) Modifier.verticalScroll(rememberScrollState()) else Modifier)
                    .navigationBarsPadding().padding(start = 14.dp, end = 14.dp, bottom = 16.dp),
                Arrangement.spacedBy(14.dp),
            ) {
                content { then ->
                    scope.launch { state.hide() }.invokeOnCompletion {
                        onDone()
                        then()
                    }
                }
            }
        }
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
fun Panel(title: String, onDone: () -> Unit, buttons: @Composable RowScope.() -> Unit, content: @Composable ColumnScope.() -> Unit) {
    if (LocalCovered.current) return
    Dialog(onDone) {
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
                Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()), Arrangement.spacedBy(10.dp), content = content)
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
    content: @Composable ColumnScope.() -> Unit = {},
) = Panel(
    title, onCancel,
    buttons = {
        val half = Modifier.weight(1f)
        QuietButton(cancel, half, onClick = onCancel)
        if (danger) RedButton(action, half, enabled = ready, busy = busy, onClick = onAction)
        else MainButton(action, half, enabled = ready, busy = busy, onClick = onAction)
    },
) { CompositionLocalProvider(LocalContentColor provides Shade.dim) { content() } }
