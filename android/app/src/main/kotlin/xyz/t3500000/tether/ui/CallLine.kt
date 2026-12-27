package xyz.t3500000.tether.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import io.livekit.android.room.Room
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.delay
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.Volumes
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Focused
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.Line
import xyz.t3500000.tether.look.LineBrush
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.Motion
import xyz.t3500000.tether.look.Seats
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.corner
import xyz.t3500000.tether.look.inDp
import xyz.t3500000.tether.look.look

/** Somebody in a call, as they're on the line. */
internal data class CallMate(
    val id: String,
    val name: String,
    val hue: Hue,
    /** Whose picture. */
    val picture: String?,
    /** For their letter picture: yours isn't "You". */
    val called: String = name,
    /** None: they aren't there yet. */
    val tile: Tile? = null,
    val you: Boolean = false,
    /** Hanging on dots. */
    val away: Boolean = false,
    val muted: Boolean = false,
    /** Hearing nobody. Known only of you. */
    val deafened: Boolean = false,
    val sharing: Boolean = false,
    /** What's going on with them, if there's something to say. */
    val said: String? = null,
) {
    /** How loud they are can be set. */
    val heard get() = tile != null && !you
}

/** Everybody in the call, and you at the end. */
@Composable
internal fun matesOf(call: Call, calls: Calls): List<CallMate> {
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val status by call.status.collectAsStateWithLifecycle()
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val deafened by Volumes.deafened.collectAsStateWithLifecycle()
    val me by calls.tether.me.collectAsStateWithLifecycle()
    val chat = remember(call) { calls.pictureId(call) }
    val people = tiles.filter { !it.screen }
    val sharing = tiles.filter { it.screen }.map { it.identity }.toSet()
    val ids = mutableSetOf<String>()
    val others = people.filter { !it.local }.map { tile ->
        CallMate(
            // The same as before they were there. Somebody can be in it with two devices.
            if (ids.add(tile.userId)) tile.userId else tile.identity,
            tile.name, Hues.of(tile.name), tile.userId, tile = tile, muted = tile.muted, sharing = tile.identity in sharing,
            said = if (tile.undecryptable) "Can't decrypt" else tile.trouble,
        )
    }.ifEmpty { listOf(CallMate(chat ?: call.conversationId, call.title, Hues.of(call.title), chat, away = true, said = status)) }
    val own = people.firstOrNull { it.local }
    return others + CallMate(
        "you", "You", LocalMine.current, me?.userId, me?.username ?: "You", own, you = true, muted = !microphone, deafened = deafened,
        sharing = own?.identity in sharing,
    )
}

/** A line for people in a call, as it moves from now on. */
@Composable
internal fun rememberCallLine(of: Any?, thick: Float = 5f): Motion =
    remember(of) { Motion(Line(thick, slack = 1.09f), sways = 0.7f, lasts = 12f) }

/**
 * Everybody in a call on one line that ends with you. Whoever isn't there
 * yet hangs on dots. Pictures that move are there as large as there's room.
 */
@Composable
internal fun CallLine(
    tether: Tether,
    motion: Motion,
    mates: List<CallMate>,
    modifier: Modifier = Modifier,
    room: Room? = null,
    /** In one row, under a shared screen. */
    strip: Boolean = false,
    /** With their names. */
    named: Boolean = true,
    /** Who's pulled at again and again: it rings, there or here. */
    rings: String? = mates.firstOrNull { it.away }?.id,
    /** How loud somebody is just now. */
    loudness: (Tile) -> Float = { 0f },
    /** Set how loud somebody is, beside where they are on the screen. */
    onVolume: (Tile, Rect) -> Unit = { _, _ -> },
    /** Show that one on the whole display. */
    onFull: (Tile) -> Unit = {},
) {
    val line = motion.line
    val brush = remember(line) { LineBrush(line) }
    val still = Looks.still
    val now by rememberUpdatedState(mates)
    val loud by rememberUpdatedState(loudness)
    /** Everybody trembles as loud as they talk. Whether anybody does. */
    fun hear(): Boolean {
        var some = false
        for (mate in now) {
            val level = mate.tile?.let(loud) ?: 0f
            line.setLoud(mate.id, level)
            some = some || level > 0.02f
        }
        return some
    }
    SideEffect { motion.hears = ::hear }
    LaunchedEffect(motion, still) { if (!still) motion.move() }
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(motion, still, owner) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val shine = Shine(line)
            while (true) {
                // While the line moves, it asks before each picture.
                if (still) {
                    if (shine.on(now) { mate -> mate.tile?.let(loud) ?: 0f }) motion.wake()
                } else if (motion.rests && hear()) {
                    motion.wake()
                }
                delay(30)
            }
        }
    }
    LaunchedEffect(motion, rings, still) {
        while (rings != null && !still) {
            delay(1500)
            line.pluck(rings, 210f)
            motion.wake()
        }
    }
    val shapes = mates.map { mate -> key(mate.id) { highOf(room, mate.tile) } }
    // It goes from left to right, also where people read the other way.
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        BoxWithConstraints(modifier) {
            val size = Size(maxWidth.value, maxHeight.value)
            val seats = remember(shapes, size, strip) { if (strip) Seats.strip(shapes, size) else Seats.inCall(shapes, size) }
            val tied = mates.map { Line.Tied(it.id, it.hue, it.away) }
            // Before anything is drawn.
            DisposableEffect(line, tied, seats, still) {
                val before = line.knots.associate { it.who.id to it.who.away }
                line.set(size, tied.zip(seats), calm = still)
                // Somebody has just come.
                if (before.isNotEmpty()) for (one in tied) if (!one.away && before[one.id] != false) line.pluck(one.id, 330f)
                motion.wake()
                onDispose {}
            }
            Box(
                Modifier.fillMaxSize().drawWithContent {
                    drawContent()
                    motion.picture
                    inDp {
                        for (knot in line.knots) knot.who.hue?.let { brush.ring(this, knot, it, if (strip) 6f else 9f) }
                        brush.draw(this, Shade.ground)
                    }
                },
            ) {
                mates.forEachIndexed { at, mate ->
                    key(mate.id) { Person(tether, motion, mate, seats[at], shapes[at], room, strip, named, onVolume, onFull) }
                }
            }
            if (named) {
                mates.forEachIndexed { at, mate ->
                    val seat = seats[at]
                    if (strip || shapes[at] == null) {
                        key(mate.id) {
                            val most = when {
                                strip -> Seats.nameInStrip(seat.at.x, mates.size, size.width)
                                mates.size == 2 -> 260f
                                else -> seat.width * 1.45f
                            }
                            // Above the first one, where the line goes on under them.
                            val above = if (strip) at % 2 == 0 && Seats.crowded(mates.size, size.width) else at == 0 && seat.stands
                            Named(motion, mate, seat, most, above, small = strip)
                        }
                    }
                }
            }
        }
    }
}

/** With movement switched off, whoever talks has a shine around them, that stays between two words. */
private class Shine(private val line: Line) {
    private val heard = mutableMapOf<String, Long>()

    init {
        for (knot in line.knots) line.setLoud(knot.who.id, 0f)
    }

    /** Whether it's another picture now. */
    fun on(mates: List<CallMate>, loudness: (CallMate) -> Float): Boolean {
        val now = System.nanoTime()
        var other = false
        for (mate in mates) {
            if (loudness(mate) > 0.15f) {
                if (heard.put(mate.id, now) != null) continue
                line.setLoud(mate.id, 0.6f)
            } else {
                if (now - (heard[mate.id] ?: continue) < 600_000_000) continue
                heard.remove(mate.id)
                line.setLoud(mate.id, 0f)
            }
            other = true
        }
        return other
    }
}

/** How high somebody's moving picture is for its width, if there is one that can be seen. */
@Composable
private fun highOf(room: Room?, tile: Tile?): Float? {
    val video = tile?.video?.takeIf { room != null && !tile.undecryptable }
    val shape = videoShape(room, video)
    if (video == null) return null
    // Until it's known: phones are held upright, and computers have wide cameras.
    return if (shape != null) 1 / shape else if (tile.local && !sideways()) 16 / 9f else 9 / 16f
}

/** Their picture, or what their camera sees, where they are on the line. */
@Composable
private fun Person(
    tether: Tether,
    motion: Motion,
    mate: CallMate,
    seat: Line.Seat,
    shape: Float?,
    room: Room?,
    strip: Boolean,
    named: Boolean,
    onVolume: (Tile, Rect) -> Unit,
    onFull: (Tile) -> Unit,
) {
    val line = motion.line
    val still = Looks.still
    var place by remember { mutableStateOf(Rect.Zero) }
    val large = shape != null && !mate.you
    val pluck = {
        line.pluck(mate.id, 330f)
        motion.wake()
    }
    val volume = { mate.tile?.let { onVolume(it, place) } }
    val touched = when {
        // There's nothing to do with these, only something to play with.
        !mate.heard -> Modifier.pointerInput(mate.id) { detectTapGestures { pluck() } }
        else -> Modifier.combinedClickable(
            null, Focused, role = Role.Button,
            onClickLabel = if (large) "show it on the whole display" else "change the volume",
            onLongClickLabel = "change the volume".takeIf { large },
            onLongClick = { volume() },
        ) {
            pluck()
            if (large) mate.tile?.let(onFull) else volume()
        }
    }
    Box(
        Modifier.offset((seat.at.x - seat.width / 2).dp, (seat.at.y - seat.high / 2).dp).size(seat.width.dp, seat.high.dp)
            .onGloballyPositioned { place = it.boundsInRoot() }
            .then(if (still) Modifier else Modifier.pulled(mate.id, motion))
            .then(touched)
            .semantics {
                contentDescription = mate.name
                stateDescription = mate.state
            }
            .graphicsLayer {
                motion.picture
                val knot = line.knot(mate.id) ?: return@graphicsLayer
                translationX = (knot.at.x - seat.at.x) * density
                translationY = (knot.at.y - seat.at.y) * density
                scaleX = knot.scale
                scaleY = knot.scale
            },
        contentAlignment = Alignment.Center,
    ) {
        val video = mate.tile?.video
        if (shape != null && video != null && room != null) {
            VideoView(
                room, video, mate.tile.mirrored, fit = false,
                Modifier.fillMaxSize().clip(RoundedCornerShape(corner(seat.high).dp)).background(Shade.side), 1 / shape,
            )
            // In a small one, both would cover who's in it. A tap shows it large all the same.
            val roomy = seat.width >= ROOMY
            if (!strip && large && roomy) Chip(Sign.Maximize2, Modifier.align(Alignment.BottomEnd).padding(10.dp), across = 16)
            if (!strip && named) {
                val edge = if (roomy) 10 else 6
                val most = seat.width - 2 * edge - (if (large && roomy) 40 else 0)
                Box(
                    Modifier.align(Alignment.BottomStart).padding(edge.dp).widthIn(max = max(most, 40f).dp).onPicture(9)
                        .padding(horizontal = 10.dp, vertical = 5.dp).clearAndSetSemantics {},
                ) { NameTag(mate, small = true) }
            }
        } else {
            // The ring round it, and the room between them.
            val ring = if (strip) 5.2f else 9f
            Avatar(
                mate.called, max(seat.width - 2 * ring, 1f).dp, rememberPicture(tether, mate.picture),
                if (mate.away) Modifier.graphicsLayer { alpha = 0.5f; colorFilter = faded } else Modifier,
            )
        }
    }
}

/** A moving picture this wide has room for a name and a button. */
private const val ROOMY = 170f

private val faded = ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(0.15f) })

private val CallMate.state
    get() = listOfNotNull(
        said, "Muted".takeIf { muted && !away }, "Deafened".takeIf { deafened }, "Sharing their screen".takeIf { sharing && !you },
        "Sharing your screen".takeIf { sharing && you }, "Talking".takeIf { tile?.speaking == true && !muted },
    ).joinToString(", ")

/** Whoever's pulled at comes along, and takes the others with them. */
private fun Modifier.pulled(id: String, motion: Motion) = pointerInput(id, motion) {
    var at = Offset.Zero
    fun hold(place: Offset?) {
        motion.line.hold(id, place)
        motion.wake()
    }
    detectDragGestures(
        onDragStart = { at = motion.line.knot(id)?.at ?: Offset.Zero },
        onDragEnd = { hold(null) },
        onDragCancel = { hold(null) },
    ) { change, amount ->
        change.consume()
        at += amount / density
        hold(at)
    }
}

/** Their name beside their picture, wherever that goes. */
@Composable
private fun Named(motion: Motion, mate: CallMate, seat: Line.Seat, most: Float, above: Boolean, small: Boolean) {
    // Room for a few lines.
    val high = 90f
    val gap = if (small) 5f else 9f
    val top = if (above) seat.at.y - seat.high / 2 - gap - high else seat.at.y + seat.high / 2 + gap
    Box(
        Modifier.offset((seat.at.x - most / 2).dp, top.dp).size(most.dp, high.dp).graphicsLayer {
            motion.picture
            val knot = motion.line.knot(mate.id) ?: return@graphicsLayer
            // At the edge of the picture, also while that grows.
            val grown = (knot.scale - 1) * seat.high / 2 * (if (above) -1 else 1)
            translationX = (knot.at.x - seat.at.x) * density
            translationY = (knot.at.y - seat.at.y + grown) * density
            alpha = min(knot.scale, 1f)
        }.clearAndSetSemantics {},
        if (above) Alignment.BottomCenter else Alignment.TopCenter,
    ) { NameTag(mate, small) }
}

@Composable
private fun NameTag(mate: CallMate, small: Boolean) {
    Column(verticalArrangement = Arrangement.spacedBy(1.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                mate.name, Modifier.weight(1f, fill = false), mate.hue.name, style = if (small) smallName else name, maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (mate.sharing) Icon(Sign.MonitorUp, null, tint = mate.hue.name, across = 15.dp)
            if (mate.deafened || mate.muted) Icon(if (mate.deafened) Sign.HeadphoneOff else Sign.MicOff, null, tint = mate.hue.name, across = 15.dp)
        }
        if (mate.said != null) {
            val colour = if (mate.away) Shade.dim else if (mate.tile?.undecryptable == true) Shade.bad else Shade.warned
            Text(mate.said, color = colour, style = said, textAlign = TextAlign.Center)
        }
    }
}

private val name = look(15.0, FontWeight.SemiBold)
private val smallName = look(13.5, FontWeight.SemiBold)
/** Two lines of it are about as long as each other. */
private val said = look(13.0).copy(lineBreak = LineBreak.Heading)

/** The ground of something on a picture: dark, so it can be read whatever is under it. */
internal fun Modifier.onPicture(round: Int = 10) = clip(RoundedCornerShape(round.dp)).background(Shade.side.copy(alpha = 0.82f))

/** A sign on a picture. */
@Composable
internal fun Chip(sign: Sign, modifier: Modifier = Modifier, says: String? = null, across: Int = 18) {
    Box(modifier.size(34.dp).onPicture(), Alignment.Center) { Icon(sign, says, tint = Shade.ink, across = across.dp) }
}
