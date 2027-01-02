package xyz.t3500000.tether.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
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
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import io.livekit.android.room.Room
import kotlinx.coroutines.delay
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.JOINING
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.Volumes
import xyz.t3500000.tether.core.PaneKind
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
import xyz.t3500000.tether.look.Moves
import xyz.t3500000.tether.look.Seats
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.beside
import xyz.t3500000.tether.look.faceIn
import xyz.t3500000.tether.look.faceOf
import xyz.t3500000.tether.look.filmOf
import xyz.t3500000.tether.look.inDp
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.window
import xyz.t3500000.tether.look.windowOf
import xyz.t3500000.tether.look.wordsOf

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
    /** Without their colours, as they're missing. A group isn't. */
    val pale: Boolean = away,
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
    val own = tiles.firstOrNull { it.local && !it.screen }
    // It's you who isn't there yet, and not whoever is in it already.
    val joins = status == JOINING
    return othersOf(call, tiles, status, chat) + CallMate(
        "you", "You", LocalMine.current, me?.userId, me?.username ?: "You", own, you = true, away = joins, muted = !microphone,
        deafened = deafened, sharing = tiles.any { it.screen && it.identity == own?.identity }, said = status.takeIf { joins },
    )
}

/** Whoever is in the call, or is known to be before you are. With nobody there it's whom you're waiting for, on dots. */
internal fun othersOf(call: Call, tiles: List<Tile>, status: String?, chat: String?, hue: (String) -> Hue = Hues::of): List<CallMate> {
    val sharing = tiles.filter { it.screen }.map { it.identity }.toSet()
    val ids = mutableSetOf<String>()
    val there = tiles.filter { !it.local && !it.screen }.map { tile ->
        CallMate(
            // The same as before they were there. Somebody can be in it with two devices.
            if (ids.add(tile.userId)) tile.userId else tile.identity,
            tile.name, hue(tile.name), tile.userId, tile = tile, muted = tile.muted, sharing = tile.identity in sharing,
            said = if (tile.undecryptable) "Can't decrypt" else tile.trouble,
        )
    }
    val joins = status == JOINING
    return there.ifEmpty { if (joins) call.company.map { CallMate(it.userId, it.username, hue(it.username), it.userId) } else there }.ifEmpty {
        val said = status.takeIf { !joins }
        listOf(CallMate(chat ?: call.conversationId, call.title, hue(call.title), chat, away = true, pale = call.dm, said = said))
    }
}

/** A line for people in a call, as it moves from now on. */
internal fun callLine(thick: Float = 5f, room: Float = 4f) =
    Motion(Line(thick, slack = 1.09f, room = room, goodbye = true), sways = 0.7f, lasts = 12f)

/** Everybody trembles as loud as they talk, wherever they are on what moves there. With movement switched off they shine. */
@Composable
internal fun Voices(moves: Moves, mates: List<CallMate>, loudness: (Tile) -> Float, show: (String, Float) -> Unit) {
    val still = Looks.still
    val now by rememberUpdatedState(mates)
    val loud by rememberUpdatedState(loudness)
    val set by rememberUpdatedState(show)
    /** Whether anybody can be heard. */
    fun hear(): Boolean {
        var some = false
        for (mate in now) {
            val level = mate.tile?.let(loud) ?: 0f
            set(mate.id, level)
            some = some || level > 0.02f
        }
        return some
    }
    SideEffect { moves.hears = ::hear }
    LaunchedEffect(moves, still) { if (!still) moves.move() }
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(moves, still, owner) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val shine = Shine()
            if (still) for (mate in now) set(mate.id, 0f)
            while (true) {
                // While something moves, it asks before each picture.
                if (still) {
                    if (shine.on(now, { mate -> mate.tile?.let(loud) ?: 0f }, set)) moves.wake()
                } else if (moves.rests && hear()) {
                    moves.wake()
                }
                delay(30)
            }
        }
    }
}

/**
 * Everybody in a call on one line that ends with you. Whoever isn't there yet
 * hangs on dots. Nobody but you has a camera on: with others' pictures, a
 * call looks different (CallPictures).
 */
@Composable
internal fun CallLine(
    tether: Tether,
    motion: Motion,
    mates: List<CallMate>,
    modifier: Modifier = Modifier,
    room: Room? = null,
    /** How high your own picture is for its width, if it moves. */
    mine: Float? = null,
    /** In one row, under a shared screen. */
    strip: Boolean = false,
    /** With their names. */
    named: Boolean = true,
    /** Who's pulled at again and again: it rings, there or here. */
    rings: String? = null,
    /** How loud somebody is just now. */
    loudness: (Tile) -> Float = { 0f },
    /** Set how loud somebody is, beside where they are on the screen. */
    onVolume: OnVolume = { _, _ -> },
    /** Film with the other camera, if there is one. */
    onTurn: (() -> Unit)? = null,
    /** What it's one way on, if there are others. */
    shows: Shows? = null,
) {
    val line = motion.line
    val brush = remember(line) { LineBrush(line) }
    val still = Looks.still
    val window = LocalWindowInfo.current.containerSize.width
    val goes = shows?.goes == true
    Voices(motion, mates, loudness, line::setLoud)
    LaunchedEffect(motion, rings, still) {
        while (rings != null && !still) {
            delay(1500)
            line.pluck(rings, 210f)
            motion.wake()
        }
    }
    // It goes from left to right, also where people read the other way.
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        BoxWithConstraints(modifier) {
            val size = Size(maxWidth.value, maxHeight.value)
            val seats = remember(mates.size, mine, size, strip) {
                if (strip) Seats.strip(mates.size, mine, size) else Seats.inCall(mates.size, mine, size)
            }
            val tied = mates.map { Line.Tied(it.id, it.hue, it.away) }
            val placed = mates.mapIndexed { at, mate ->
                val seat = seats[at]
                val most = when {
                    strip -> Seats.nameInStrip(seat.at.x, mates.size, size.width)
                    mates.size == 2 -> 260f
                    else -> seat.width * 1.45f
                }
                // Above the first one, where the line goes on under them.
                val above = if (strip) at % 2 == 0 && Seats.crowded(mates.size, size.width) else at == 0 && seat.stands
                Placed(mate, seat, most, above)
            }
            val left = leaving(placed, { it.mate.id }, motion) { line.knot(it) != null }
            // Before anything is drawn.
            DisposableEffect(line, tied, seats, still, goes) {
                if (!goes) {
                    val from = shows?.takesOver().orEmpty()
                    val before = line.knots.associate { it.who.id to it.who.away }
                    val turned = motion.turned(window) && before.isNotEmpty()
                    line.set(size, tied.zip(seats), calm = still, from = from, turned = turned)
                    // Somebody has just come.
                    if (before.isNotEmpty()) for (one in tied) if (!one.away && before[one.id] != false) line.pluck(one.id, 330f)
                    motion.wake()
                }
                onDispose {}
            }
            val density = LocalDensity.current.density
            Box(
                Modifier.fillMaxSize().onPlaced { all ->
                    val at = shows?.takeIf { !it.goes }?.onPage(all) ?: return@onPlaced
                    if (line.lies(at / density)) motion.wake()
                }.drawWithContent {
                    motion.picture
                    inDp { for (knot in line.knots) if (shows?.taken(knot.who.id) != true) brush.inside(this, knot) }
                    drawContent()
                    inDp {
                        for (knot in line.knots) if (shows?.taken(knot.who.id) != true) brush.ring(this, knot, if (strip) 6f else 9f)
                        brush.draw(this, Shade.ground)
                    }
                },
            ) {
                (placed + left).forEachIndexed { at, (mate, seat) ->
                    key(mate.id) {
                        Person(
                            tether, motion, mate, seat, mine.takeIf { mate.you }, room, strip, named, onVolume, onTurn,
                            taken = shows?.taken(mate.id) == true, leaves = at >= mates.size, last = shows?.last(mate.id),
                        )
                    }
                }
            }
            if (named) {
                for (one in placed + left) {
                    val mate = one.mate
                    if (strip || !mate.you || mine == null) key(mate.id) { Named(motion, one, small = strip, comes = shows?.rang == true) }
                }
            }
        }
    }
}

/** Somebody on the line, and the room that's beside their picture for their name. */
private data class Placed(
    val mate: CallMate,
    val seat: Line.Seat,
    /** How wide it can be, and whether it's above them instead of below. */
    val most: Float,
    val above: Boolean,
)

/** Who has been [there], isn't any more, and is still [shown] on what moves. They're as they were then. */
@Composable
internal fun <T> leaving(there: List<T>, id: (T) -> String, moves: Moves, shown: (String) -> Boolean): List<T> {
    val known = remember { LinkedHashMap<String, T>() }
    val ids = there.mapTo(HashSet(), id)
    there.associateByTo(known, id)
    val gone = known.values.filter { id(it) !in ids }
    if (gone.isEmpty()) return gone
    val left by remember(moves, gone) {
        derivedStateOf {
            moves.picture
            gone.filter { shown(id(it)) }
        }
    }
    known.keys.retainAll(ids + left.map(id))
    return left
}

/** What it was last, if there isn't anything now. */
@Composable
internal fun <T : Any> lasting(now: T?): T? {
    val last = remember { mutableListOf<T>() }
    if (now != null) {
        last.clear()
        last += now
    }
    return last.firstOrNull()
}

/** With movement switched off, whoever talks has a shine around them, that stays between two words. */
private class Shine {
    private val heard = mutableMapOf<String, Long>()

    /** Whether it's another picture now. */
    fun on(mates: List<CallMate>, loudness: (CallMate) -> Float, set: (String, Float) -> Unit): Boolean {
        val now = System.nanoTime()
        var other = false
        for (mate in mates) {
            if (loudness(mate) > 0.15f) {
                if (heard.put(mate.id, now) != null) continue
                set(mate.id, 0.6f)
            } else {
                if (now - (heard[mate.id] ?: continue) < 600_000_000) continue
                heard.remove(mate.id)
                set(mate.id, 0f)
            }
            other = true
        }
        return other
    }
}

/** Their picture, or what your camera sees, where they are on the line. */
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
    onVolume: OnVolume,
    onTurn: (() -> Unit)?,
    /** They're shown in another way already. */
    taken: Boolean,
    /** They aren't in the call any more, and there's nothing to do with them. */
    leaves: Boolean,
    last: Last?,
) {
    val line = motion.line
    val still = Looks.still
    // Somebody who has just got another one's place comes into sight over them.
    val seen by remember(line, mate.id, leaves) {
        derivedStateOf {
            motion.picture
            line.seen(mate.id).let { if (leaves && it > 0) 1f else it }
        }
    }
    var place by remember { mutableStateOf(Rect.Zero) }
    val pluck = {
        line.pluck(mate.id, 330f)
        motion.wake()
    }
    val touched = if (mate.heard) {
        Modifier.clickable(null, Focused, role = Role.Button, onClickLabel = "change the volume") {
            pluck()
            // Where they are when nothing swings.
            val here = place
            mate.tile?.let { onVolume(it) { here } }
        }
    } else {
        // There's nothing to do with these, only something to play with.
        Modifier.pointerInput(mate.id) { detectTapGestures { pluck() } }
    }
    Box(
        // Coming from the whole display, your camera's picture would hide everybody.
        Modifier.zIndex(if (leaves) -2f else if (mate.you) -1f else 0f)
            .offset((seat.at.x - seat.width / 2).dp, (seat.at.y - seat.high / 2).dp).size(seat.width.dp, seat.high.dp)
            .onGloballyPositioned { place = it.boundsInRoot() }
            .then(if (still || leaves) Modifier else Modifier.pulled(mate.id, motion))
            .then(if (leaves) Modifier else touched)
            .then(
                // It rings: who it is and what to do about it is said beside them.
                if (!named || leaves) Modifier.clearAndSetSemantics {}
                else Modifier.semantics(mergeDescendants = true) {
                    contentDescription = mate.name
                    stateDescription = mate.state
                },
            ).graphicsLayer { alpha = if (taken) 0f else seen },
        contentAlignment = Alignment.Center,
    ) {
        val video = mate.tile?.video?.takeIf { shape != null && room != null }
        var come by rememberCome(video)
        if (video != null && room != null && shape != null) {
            val film = Modifier.fillMaxSize().filmOf(motion, mate.id, seat).covers(1 / shape, { Size(seat.width, seat.high) }, { motion.window(mate.id, seat) })
            val there by animateFloatAsState(if (come) 1f else 0f, tween(200), label = "there")
            VideoView(room, video, mate.tile.mirrored, fit = false, film.graphicsLayer { alpha = there }, 1 / shape) { come = true }
        }
        val across = if (shape == null) line.face(seat.width) else faceIn(PaneKind.SMALL, Size(seat.width, seat.high))
        // What fades is cut off at its edges: so it's in here that they move.
        Box(Modifier.faceOf(motion, mate.id, seat.at, across)) {
            // A camera's first picture takes a moment, and then comes into sight while their face goes.
            AnimatedVisibility(
                video == null || !come, enter = if (video == null) EnterTransition.None else fadeIn(tween(200)), exit = fadeOut(tween(200)),
            ) {
                Avatar(mate.called, across.dp, rememberPicture(tether, mate.picture), Modifier.pales(mate.pale))
            }
        }
        if (last != null) {
            Box(Modifier.fillMaxSize().filmOf(motion, mate.id, seat).filled(last) { motion.window(mate.id, seat).let { Rect(it.topLeft * density, it.size * density) } })
        }
        if (mate.you && !strip) {
            // On what there is to see of it just now.
            Box(Modifier.fillMaxSize().wordsOf(motion, mate.id, seat.at).windowOf(motion, mate.id, seat)) {
                YourSigns(mate.takeIf { video != null }, quiet = false, onTurn.takeIf { video != null }, Modifier.align(Alignment.BottomEnd))
            }
        }
    }
}

private val faded = fading(1f)
private fun fading(part: Float) = ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(1 - 0.85f * part) })

/** Without their colours, and when they come, little by little with them. */
@Composable
internal fun Modifier.pales(pale: Boolean): Modifier {
    val now = animateFloatAsState(if (pale) 1f else 0f, if (Looks.still) snap() else tween(220), label = "pale")
    val some by remember { derivedStateOf { now.value > 0 } }
    return if (!some) this else graphicsLayer {
        alpha = 1 - 0.5f * now.value
        colorFilter = if (now.value == 1f) faded else fading(now.value)
    }
}

/** For a screen reader. Not that they're talking: it would say so again and again, while they do. */
internal val CallMate.state
    get() = listOfNotNull(
        said, "Muted".takeIf { muted && !away }, "Deafened".takeIf { deafened }, "Sharing their screen".takeIf { sharing && !you },
        "Sharing your screen".takeIf { sharing && you },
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

/** Their name beside their picture, wherever that goes. At first it's just there, unless it [comes]. */
@Composable
private fun Named(motion: Motion, one: Placed, small: Boolean, comes: Boolean) {
    val (mate, seat, most) = one
    // Room for a few lines.
    val high = 90f
    val gap = if (small) 5f else 9f
    // From one side to the other it doesn't jump.
    for (above in listOf(true, false)) key(above) {
        val there = one.above == above
        val shown = remember { MutableTransitionState(there && !comes) }.apply { targetState = there }
        AnimatedVisibility(shown, Modifier.fillMaxSize(), enter = fadeIn(tween(150)), exit = fadeOut(tween(150))) {
            val top = if (above) seat.at.y - seat.high / 2 - gap - high else seat.at.y + seat.high / 2 + gap
            // What fades is cut off at its edges: so those are the edges of all of it.
            Box(Modifier.fillMaxSize()) {
                Box(
                    Modifier.offset((seat.at.x - most / 2).dp, top.dp).size(most.dp, high.dp)
                        .wordsOf(motion, mate.id, seat.at, edge = seat.high / 2 * (if (above) -1 else 1)).clearAndSetSemantics {},
                    if (above) Alignment.BottomCenter else Alignment.TopCenter,
                ) { NameTag(mate, small) }
            }
        }
    }
}

@Composable
private fun NameTag(mate: CallMate, small: Boolean) {
    Column(verticalArrangement = Arrangement.spacedBy(1.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                mate.name, Modifier.weight(1f, fill = false), style = (if (small) smallName else name).beside(mate.hue), maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Beside(Sign.MonitorUp.takeIf { mate.sharing }, mate.hue)
            Beside(if (mate.deafened) Sign.HeadphoneOff else Sign.MicOff.takeIf { mate.muted }, mate.hue)
        }
        // What goes is as it was, and the name glides to where it is without that.
        val last = lasting(mate.takeIf { it.said != null })
        AnimatedVisibility(
            mate.said != null, enter = fadeIn(tween(200)) + expandVertically(tween(200)), exit = fadeOut(tween(150)) + shrinkVertically(tween(200)),
        ) {
            val colour = if (last?.away == true) Shade.dim else if (last?.tile?.undecryptable == true) Shade.bad else Shade.warned
            Text(last?.said.orEmpty(), color = colour, style = said, textAlign = TextAlign.Center)
        }
    }
}

/** A sign beside a name. It fades as it was, and the name takes the room little by little. */
@Composable
private fun Beside(sign: Sign?, hue: Hue) {
    val last = lasting(sign)
    AnimatedVisibility(
        sign != null, enter = fadeIn(tween(200)) + expandHorizontally(tween(200), Alignment.Start, clip = false),
        exit = fadeOut(tween(150)) + shrinkHorizontally(tween(200), Alignment.Start, clip = false),
    ) {
        if (last != null) Icon(last, null, Modifier.padding(start = 6.dp), tint = hue.after, across = 15.dp)
    }
}

private val name = look(15.0, FontWeight.SemiBold)
private val smallName = look(13.5, FontWeight.SemiBold)
/** Two lines of it are about as long as each other. */
private val said = look(13.0).copy(lineBreak = LineBreak.Heading)

/** The ground of something on a picture, or [part] of it: dark, so it can be read whatever is under it. */
internal fun Modifier.onPicture(round: Int = 10, part: Float = 1f) =
    clip(RoundedCornerShape(round.dp)).background(Shade.side.copy(alpha = 0.82f * part))

/** A sign on a picture. */
@Composable
internal fun Chip(sign: Sign, modifier: Modifier = Modifier, says: String? = null, across: Int = 18, side: Dp = 34.dp) {
    Box(modifier.size(side).onPicture(), Alignment.Center) { Icon(sign, says, tint = Shade.ink, across = across.dp) }
}
