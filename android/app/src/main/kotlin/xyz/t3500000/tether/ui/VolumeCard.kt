package xyz.t3500000.tether.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.Volumes
import xyz.t3500000.tether.look.Fades
import xyz.t3500000.tether.look.Ground
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.Slide
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.of
import xyz.t3500000.tether.look.saysSlider

// How loud everybody in a call is.

/** Set how loud somebody is, or the screen they share, beside what's there on the display: that can still move. */
internal typealias OnVolume = (Tile, () -> Rect) -> Unit

/** The way to somebody's volume, on their picture or on the screen they share. It's on the first of [sounds], and there's none without any. */
@Composable
internal fun VolumeButton(
    sounds: List<Tile>,
    onVolume: OnVolume,
    side: Dp = 34.dp,
    /** So much farther out a finger still hits it. */
    out: Dp = 0.dp,
) {
    val first = sounds.firstOrNull() ?: return
    val levels by Volumes.levels.collectAsStateWithLifecycle()
    var place by remember { mutableStateOf(Rect.Zero) }
    // It moves when the call's other buttons go away, and back again when it was pressed just then.
    val press = Modifier.clickable(null, LocalIndication.current.takeIf { out == 0.dp }, role = Role.Button) { onVolume(first) { place } }
    Box(press.padding(out)) {
        Chip(
            loudSign(Volumes.get(levels, first.identity, first.screen)), Modifier.onGloballyPositioned { place = it.boundsInRoot() },
            first.volume, if (side < 34.dp) 16 else 18, side,
        )
    }
}

/** What a screen reader calls that. */
private val Tile.volume get() = "${if (screen) "Stream Volume" else "Volume"} for $owner"

private fun loudSign(level: Float) = if (level == 0f) Sign.VolumeX else if (level <= Volumes.NORMAL) Sign.Volume1 else Sign.Volume2

/** Where a card is that's [beside] something, in the [room] there is. */
internal class CardPlace(private val beside: Rect, private val room: Rect, private val gap: Float) {
    /** How high it can be without covering what it's about, if that leaves [enough] to see. */
    fun most(enough: Float): Float {
        val free = max(room.bottom - beside.bottom, beside.top - room.top) - gap
        return if (free < enough) room.height else free
    }

    /** Under it, or over it if there's no room. */
    fun at(card: Size): Offset {
        val under = beside.bottom + gap
        val over = beside.top - gap - card.height
        val lowest = room.bottom - card.height
        return Offset(
            max(min(beside.center.x - card.width / 2, room.right - card.width), room.left),
            if (under <= lowest) under else if (over >= room.top) over else max(lowest, room.top),
        )
    }
}

/** How loud these are, beside what that's about; a tap anywhere else puts it away. */
@Composable
internal fun VolumeCard(calls: Calls, tiles: List<Tile>, beside: () -> Rect, onDone: () -> Unit) {
    BackHandler(onBack = onDone)
    val clear = WindowInsets.safeDrawing
    val direction = LocalLayoutDirection.current
    Box(Modifier.fillMaxSize()) {
        // A screen reader reads what's on the card first, and nothing that's behind it.
        val away = Modifier.semantics(true) {
            traversalIndex = 1f
            contentDescription = "Close"
            onClick { onDone(); true }
        }
        Box(Modifier.matchParentSize().pointerInput(Unit) { detectTapGestures { onDone() } }.then(away))
        CompositionLocalProvider(LocalGround provides Ground.Window) {
            Column(
                Modifier.layout { measurable, all ->
                    val edge = 12.dp.toPx()
                    val room = Rect(
                        clear.getLeft(this, direction) + edge, clear.getTop(this) + edge,
                        all.maxWidth - clear.getRight(this, direction) - edge, all.maxHeight - clear.getBottom(this) - edge,
                    )
                    val place = CardPlace(beside(), room, 8.dp.toPx())
                    // With many people on a phone that's on its side, there isn't room for all.
                    val most = max(place.most(200.dp.toPx()), 0f).toInt()
                    val card = measurable.measure(Constraints(maxWidth = all.maxWidth, maxHeight = most))
                    val at = place.at(Size(card.width.toFloat(), card.height.toFloat()))
                    layout(all.maxWidth, all.maxHeight) { card.place(at.x.roundToInt(), at.y.roundToInt()) }
                }.shadow(12.dp, RoundedCornerShape(16.dp)).width(280.dp).background(Shade.up, RoundedCornerShape(16.dp))
                    .pointerInput(Unit) { detectTapGestures {} }.semantics { paneTitle = "Volume" }.verticalScroll(rememberScrollState())
                    .padding(16.dp),
                Arrangement.spacedBy(14.dp),
            ) { for (tile in tiles) key(tile.key) { VolumeRow(calls, tile) } }
        }
    }
}

@Composable
private fun VolumeRow(calls: Calls, tile: Tile) {
    val levels by Volumes.levels.collectAsStateWithLifecycle()
    val level = Volumes.get(levels, tile.identity, tile.screen)
    val percent = "${(level * 100).roundToInt()}%"
    val hue = Hues.of(tile.owner)
    val words = look(15.5, FontWeight.SemiBold)
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            // What there is to slide says these two.
            Box(Modifier.weight(1f).clearAndSetSemantics {}) {
                Text(tile.name, style = words.of(hue), maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            }
            Fades(level != Volumes.NORMAL) {
                Text(
                    "Reset", Modifier.clickable(null, null, role = Role.Button) { calls.setVolume(tile, Volumes.NORMAL) },
                    style = look(13.5, FontWeight.SemiBold), maxLines = 1,
                )
            }
            Text(percent, Modifier.clearAndSetSemantics {}, Shade.dim, style = words.copy(fontFeatureSettings = "tnum"), maxLines = 1)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(loudSign(level), null, tint = Shade.dim, across = 20.dp)
            val range = 0f..Volumes.LOUDEST
            fun set(to: Float) = calls.setVolume(tile, (to * 20).roundToInt() / 20f)
            Slide({ level }, range, Modifier.weight(1f).saysSlider(tile.volume, percent, level, range, ::set), hue.line) { set(it) }
        }
    }
}
