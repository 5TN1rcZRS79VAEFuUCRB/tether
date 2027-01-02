package xyz.t3500000.tether.ui

import android.os.SystemClock
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.center
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toOffset
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.livekit.android.room.Room
import io.livekit.android.room.track.VideoTrack
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Shown
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.core.CallDisplay
import xyz.t3500000.tether.core.CallPane
import xyz.t3500000.tether.core.CallPeople
import xyz.t3500000.tether.core.PaneKind
import xyz.t3500000.tether.core.callPanes
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Fading
import xyz.t3500000.tether.look.Focused
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.Solo
import xyz.t3500000.tether.look.Spot
import xyz.t3500000.tether.look.Stage
import xyz.t3500000.tether.look.StageBrush
import xyz.t3500000.tether.look.beside
import xyz.t3500000.tether.look.corner
import xyz.t3500000.tether.look.faceIn
import xyz.t3500000.tether.look.inDp
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.saysButton

// A video call: whoever has a camera on fills the display, together with the others.

/** What there is to see in a call. */
internal class Cameras(
    /** How high somebody's picture is for its width, by their id. Whoever isn't in here has no camera on. */
    val shapes: Map<String, Float>,
    /** The pictures get the display. Otherwise everybody is on one line. */
    val pictures: Boolean,
    /** It may be different from then on, without anything happening. */
    val until: Long?,
)

/** Finds that out, and keeps whose camera was on over moments in which there's nothing to see of them. Times are in milliseconds. */
internal class Eyes {
    /** Somebody's camera, and its [shape] once the first picture has come. Whoever is only being rung isn't [there]. */
    data class Eye(val id: String, val shape: Float?, val on: Boolean = shape != null, val there: Boolean = true)

    private var shapes = emptyMap<String, Float>()

    /** Since when a camera has been on without a picture. */
    private var dark = emptyMap<String, Long>()

    /** Since when somebody else has been there. */
    private var company: Long? = null

    /** The pictures had the display until now. Not at first: somebody may be there already, on the line. */
    private var had = false

    /** With [lost], the connection is being got back: their videos are gone with the old one, but not they. */
    fun look(all: List<Eye>, you: Eye, lost: Boolean, now: Long): Cameras {
        val others = all.filter(Eye::there)
        company = if (others.isEmpty()) null else company ?: now
        val eyes = others + you
        dark = eyes.filter { it.on && it.shape == null }.associate { it.id to (dark[it.id] ?: now) }
        shapes = eyes.mapNotNull { eye ->
            val late = dark[eye.id]?.let { now - it >= DARK } == true
            val last = shapes[eye.id]
            // The same picture in another size can be off by a pixel.
            val same = last?.takeIf { eye.shape != null && abs(eye.shape / it - 1) < .02f }
            val shape = same ?: eye.shape ?: last.takeIf { lost || eye.on } ?: UPRIGHT.takeIf { late }
            shape?.let { eye.id to it }
        }.toMap()
        // Whoever has just come may have a camera on as well: that takes a moment longer, and its first picture another one.
        // For that long you go on seeing yourself, if you did. Who's on the line stays there until there's something to see.
        val soon = company?.let { it + COMES }?.takeIf { had && now < it }
        val coming = dark.filterKeys { it !in shapes }
        val seen = others.any { it.id in shapes }
        val yours = you.id in shapes
        had = seen || yours && (company == null || soon != null || had && others.any { it.id in coming })
        return Cameras(
            shapes, had, listOfNotNull(soon.takeIf { yours && !seen }, coming.values.minOrNull()?.plus(DARK)).minOrNull(),
        )
    }

    companion object {
        const val COMES = 2000L
        const val DARK = 3000L

        /** Phones are held like that. */
        const val UPRIGHT = 16 / 9f
    }
}

@Composable
internal fun rememberCameras(call: Call, page: CallPage, mates: List<CallMate>, lost: Boolean): Cameras {
    val room = call.room
    val yours by call.camera.collectAsStateWithLifecycle()
    val all = mates.map { mate ->
        key(mate.id) {
            val tile = mate.tile?.takeIf { !it.undecryptable }
            val video = tile?.video?.takeIf { room != null }
            // There's room for your own one before it has started.
            val usual = (if (sideways()) 1 / Eyes.UPRIGHT else Eyes.UPRIGHT).takeIf { mate.you }
            val shape = videoShape(room, video)?.let { 1 / it } ?: usual
            val on = if (mate.you) yours else tile?.on == true
            val seen = remember { arrayOf<VideoTrack?>(null) }
            val film = video.takeIf { on }
            if (film == null) seen[0]?.let(Shown::picture)?.let { page.lasts[mate.id] = Last(it.asImageBitmap()) }
            seen[0] = film
            page.lasts[mate.id]?.let { last ->
                LaunchedEffect(last) {
                    try {
                        last.go()
                    } finally {
                        if (page.lasts[mate.id] === last) page.lasts -= mate.id
                    }
                }
            }
            Eyes.Eye(mate.id, shape.takeIf { on }, on, !mate.away)
        }
    }
    var again by remember(call) { mutableIntStateOf(0) }
    val cameras = remember(all, lost, again) { page.eyes.look(all.dropLast(1), all.last(), lost, SystemClock.elapsedRealtime()) }
    LaunchedEffect(cameras) {
        delay((cameras.until ?: return@LaunchedEffect) - SystemClock.elapsedRealtime())
        again++
    }
    return cameras
}

/** The corner you're in, and whoever has no camera on beside you. */
@Stable
internal class Corner {
    var right by mutableStateOf(true)
    var low by mutableStateOf(true)
}

/** How everybody in a call is shown: their pictures all over the display, all of them on one line, on one under a shared screen, or not at all beside that. */
internal enum class Way { PICTURES, LINE, STRIP, FULL }

/** What a call's page keeps while something else is there: the chat, or only the small window. */
internal class CallPage {
    val eyes = Eyes()
    val stage = Stage()
    val corner = Corner()

    /** Where everybody is, also once there's something else to see for a while. */
    val line = callLine()
    val strip = callLine(thick = 3.2f, room = 2f)

    /** The shared screen over that one, or by itself. */
    val screen = Solo()

    /** Of those whose camera has just gone off, by their id. */
    val lasts = mutableStateMapOf<String, Last>()

    /** What they're shown on. */
    var all: LayoutCoordinates? = null

    /** Whom you're calling, while you see yourself. */
    var called: Pair<String, Spot>? = null

    /** Whom the small window has shown until now, by the ids they may have, and where all of their picture is to begin on here, in dp. */
    var small: Pair<List<String>, Rect>? = null

    /** It rang on it until now: what wasn't there then comes little by little. */
    var rang = false

    /** How they were shown until now. None: the page wasn't there. */
    private var shown: Way? = null

    /** They're shown like that from now on. Where everybody is just now who was shown otherwise, by their id. */
    fun over(way: Way): Map<String, Spot> {
        val before = shown
        shown = way
        small?.let { (ids, place) -> ids.firstNotNullOfOrNull(stage::pane)?.run { begins(spot.copy(place = place, ring = 0f, round = 0f, corner = 0f)) } }
        small = null
        if (before == null) return emptyMap()
        val asked = listOfNotNull(called).toMap()
        // Somebody you've called may have a place of their own from now on.
        if (before == way) return if (way == Way.PICTURES) asked else emptyMap()
        val shared = listOfNotNull(screen.spot?.let { SCREEN to it })
        val spots = when (before) {
            Way.PICTURES -> stage.spots() + asked
            Way.LINE -> line.line.spots()
            Way.STRIP -> strip.line.spots() + shared
            Way.FULL -> shared.toMap()
        }
        when (way) {
            Way.PICTURES -> stage.clear()
            Way.LINE -> line.line.clear()
            Way.STRIP -> strip.line.clear()
            Way.FULL -> {}
        }
        // Between the two in which it's by itself it just goes on.
        val itself = setOf(Way.STRIP, Way.FULL)
        if (way in itself && before !in itself) screen.comes(spots[SCREEN])
        return spots
    }

    /** It's closed. */
    fun gone() {
        shown = null
        called = null
        rang = false
        screen.comes(null)
    }
}

/** One of the ways on a call's page: how everybody is shown now, or how they were until now, while that [goes]. */
internal data class Shows(private val page: CallPage, private val way: Way, val goes: Boolean, private val others: Set<String>) {
    /** From now on it's this one. Where everybody is just now who was shown otherwise. */
    fun takesOver() = page.over(way)

    /** They're shown in the new way already. */
    fun taken(id: String) = goes && id in others

    fun last(id: String) = page.lasts[id]

    val rang get() = page.rang

    /** Where that is on the page, in pixels. */
    fun onPage(what: LayoutCoordinates): Offset? = page.all?.takeIf { it.isAttached }?.localPositionOf(what, Offset.Zero)
}

/** Tells the second of two taps from one by itself, without letting that one wait. */
internal class Taps {
    private var last: String? = null
    private var at = 0L

    /** When the finger came down, in milliseconds. Whoever is asked about the tap may only get round to that later. */
    var down = 0L

    fun second(on: String): Boolean {
        val second = last == on && down - at < 320
        last = on.takeIf { !second }
        at = down
        return second
    }
}

/** What can be done with the pictures. */
internal class PictureActions(
    /** Somewhere on them, once. */
    val onTap: () -> Unit,
    /** Make somebody large, or show everybody again; a shared screen gets the whole display. */
    val onLarge: (Tile?) -> Unit,
    /** What of theirs can be turned up or down, with what's asked about first. */
    val sounds: (Tile) -> List<Tile>,
    /** Do that, beside where they are. */
    val onVolume: OnVolume,
    /** Film with the other camera, if there is one. */
    val onTurn: (() -> Unit)?,
)

/**
 * Everybody's pictures over the whole display. The core says where they
 * belong; [above] and [below] is how much of it something else needs, while
 * it's there: not when it's [quiet].
 */
@Composable
internal fun CallPictures(
    tether: Tether,
    /** None: you aren't in it yet. */
    room: Room?,
    page: CallPage,
    shows: Shows,
    mates: List<CallMate>,
    cameras: Cameras,
    /** Whose picture has the display, by their id. */
    large: String?,
    /** What somebody shares. */
    screen: Tile?,
    above: Dp,
    below: Dp,
    quiet: Boolean,
    /** Whose picture it is goes without saying: there's nobody else. */
    nameless: Boolean,
    /** Somebody who isn't there is being rung. */
    rings: Boolean,
    loudness: (Tile) -> Float,
    actions: PictureActions,
) {
    val stage = page.stage
    val corner = page.corner
    val still = Looks.still
    val aloud = readAloud()
    val you = mates.last()
    // Until there's something to see of the others, you see yourself.
    val waits = cameras.shapes.keys.none { it != you.id }
    val others = if (waits) emptyList() else mates.dropLast(1)
    val shares = others.indexOfFirst { it.tile != null && it.tile.identity == screen?.identity }.takeIf { it >= 0 }
    val coming = screen?.takeIf { shares != null }
    // There's room for it once it's known how much it needs: then there's something to see of it as well.
    val sharedShape = videoShape(room, coming?.video, coming?.key)
    val late by produceState(false, coming?.key) {
        value = false
        delay(1500)
        value = coming != null
    }
    val shared = coming?.takeIf { sharedShape != null || late || it.undecryptable }
    val sharer = shares.takeIf { shared != null }
    Voices(stage, mates, loudness, stage::setLoud)
    // It's as it is, also where people read from right to left.
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val size = Size(maxWidth.value, maxHeight.value)
            val density = LocalDensity.current
            val clear = edges()
            fun dp(pixels: Int) = pixels / density.density
            val display = CallDisplay(
                size.width.toDouble(), size.height.toDouble(), dp(clear.getTop(density)).toDouble(),
                dp(clear.getLeft(density, LayoutDirection.Ltr)).toDouble(), dp(clear.getRight(density, LayoutDirection.Ltr)).toDouble(),
                head = above.value.toDouble(), foot = below.value.toDouble(),
            )
            val people = CallPeople(
                others.map { cameras.shapes[it.id]?.toDouble() }, cameras.shapes[you.id]?.toDouble(),
                others.indexOfFirst { it.id == large }.takeIf { it >= 0 }?.toUInt(), sharer?.toUInt(), 1 / (sharedShape ?: (16 / 9f)).toDouble(), corner.right,
                corner.low,
            )
            val places = remember(people, display) { callPanes(people, display) }
            val all = others + you
            val who = all.map { it.id to it.hue } + listOfNotNull(sharer?.let { SCREEN to others[it].hue })
            // Before anything is drawn.
            DisposableEffect(stage, who, places, still, shows.goes) {
                if (!shows.goes) {
                    stage.set(size, who, places, still, shows.takesOver())
                    stage.wake()
                }
                onDispose {}
            }
            // By now they have a place of their own.
            LaunchedEffect(waits) { if (!waits) page.called = null }

            val scope = rememberCoroutineScope()
            val act by rememberUpdatedState(actions)
            val taps = remember { Taps() }
            // With only one thing to look at there's nothing to choose from.
            val choice = others.count { it.id in cameras.shapes } + (if (shared != null) 1 else 0) > 1
            // One tap changes what's over the pictures. The second takes that back.
            val tapped = { on: String, twice: () -> Unit ->
                val second = taps.second(on)
                act.onTap()
                if (second) twice()
            }
            val itself = places.beyond?.toInt() ?: all.lastIndex.takeIf { waits }
            // Where what's on the pictures has to be, between the head and the buttons: it glides there.
            val head = animateDpAsState(above, tween(200), label = "head")
            val low = animateDpAsState(below, tween(200), label = "low")
            val framed = all.mapIndexed { at, mate -> Framed(mate, places.people[at], cameras.shapes[mate.id], at == itself, shows.last(mate.id)) }
            val left = leaving(framed, { it.mate.id }, stage) { stage.pane(it) != null }
            Box(
                Modifier.fillMaxSize().pointerInput(taps) {
                    awaitEachGesture { taps.down = awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial).uptimeMillis }
                }.pointerInput(Unit) { detectTapGestures { act.onTap() } },
            ) {
                (framed + left).forEachIndexed { at, (mate, place, shape, alone, last) ->
                    key(mate.id) {
                        val leaves = at >= all.size
                        val zoom = remember(alone) { Zoom() }
                        if (alone) zoom.LetsGo(shows.goes) { stage.lies(mate.id, it) }
                        val touch = if (leaves) {
                            Modifier
                        } else if (mate.you) {
                            Modifier.yours(stage, mate.id, place.kind, corner, size, actions.onTap)
                        } else {
                            Modifier.theirs(stage, mate, place.kind, choice, aloud, actions) { on, all ->
                                tapped(mate.id) {
                                    if (choice) actions.onLarge(mate.tile.takeIf { place.kind != PaneKind.WHOLE })
                                    else scope.launch { zoom.twice(on - all.center.toOffset(), all) }
                                }
                            }
                        }
                        Picture(tether, room, stage, mate, place, shape, zoom.takeIf { alone }, touch, leaves, shows.taken(mate.id), last) {
                            if (mate.you) Box(Modifier.fillMaxSize().beside(stage)) {
                                val filling = lasting(place.takeIf { it.kind == PaneKind.FILLING })?.y?.toFloat() ?: 0f
                                // Each kind has a place of its own for them: they fade from one to the other.
                                for (kind in PaneKind.entries) key(kind) {
                                    val there = place.kind == kind
                                    val small = kind == PaneKind.SMALL || kind == PaneKind.ROUND
                                    val at = when (kind) {
                                        PaneKind.WHOLE ->
                                            Modifier.align(Alignment.BottomEnd).padding(end = 7.dp).offset { IntOffset(0, -low.value.roundToPx()) }
                                        // Under the head, if it's up there.
                                        PaneKind.FILLING -> Modifier.align(Alignment.TopEnd).padding(end = 4.dp)
                                            .offset { IntOffset(0, max(head.value.value - filling, 6f).dp.roundToPx()) }
                                        else -> Modifier.align(Alignment.BottomEnd)
                                    }
                                    // Whether you're muted is said beside your name on a larger one.
                                    YourSigns(
                                        mate.takeIf { there && small }, quiet, actions.onTurn.takeIf { there && mate.id in cameras.shapes }, at,
                                        round = kind == PaneKind.ROUND,
                                    )
                                }
                            }
                        }
                    }
                }
                lasting(coming?.let { Triple(it, places.screen?.kind ?: PaneKind.FILLING, sharedShape) })?.let { (tile, kind, shape) ->
                    if (coming != null || stage.pane(SCREEN) != null) {
                        Shared(room, stage, tile, kind, shape, head, low, quiet, shared != null, late, shows.taken(SCREEN), actions) {
                            tapped(SCREEN) { actions.onLarge(tile) }
                        }
                    }
                }
                val brush = remember(stage) { StageBrush(stage) }
                Box(Modifier.zIndex(2f).fillMaxSize().drawBehind { stage.picture; inDp { brush.between(this, Shade.ground) } })
                Shades(!quiet, head, low, Modifier.zIndex(3f).beside(stage))
                Box(Modifier.zIndex(6f).fillMaxSize().drawBehind { stage.picture; inDp { brush.small(this, Shade.ground) } })
                (framed + left).forEachIndexed { at, (mate, place) ->
                    key(mate.id) {
                        // Each kind has a place of its own for names: they fade from one to the other.
                        for (kind in listOf(PaneKind.WHOLE, PaneKind.FILLING, PaneKind.ROUND)) key(kind) {
                            val pane = place.takeIf { at < all.size && it.kind == kind && (!mate.you || kind == PaneKind.FILLING && !waits) }
                            val enlarge = { actions.onLarge(mate.tile.takeIf { kind != PaneKind.WHOLE }) }.takeIf { pane != null && !mate.you && choice }
                            val sounds = if (pane == null || mate.you || quiet || pane.buried(size, display)) emptyList()
                            else mate.tile?.let(actions.sounds).orEmpty()
                            Name(stage, mate, kind, pane, quiet, nameless && !choice && !mate.you, corner, size, display, head, enlarge, sounds.isNotEmpty())
                            TheirVolume(stage, mate.id, kind, sounds, corner, size, display, head, actions.onVolume)
                        }
                    }
                }
                val called = lasting(mates.first().takeIf { waits })
                AnimatedVisibility(
                    waits, Modifier.zIndex(7f).align(Alignment.TopCenter).offset { IntOffset(0, head.value.roundToPx()) }.beside(stage),
                    enter = fadeIn(tween(250)), exit = fadeOut(tween(150)),
                ) {
                    // In a group it's the group first, and then whoever comes.
                    if (called != null) AnimatedContent(
                        called, transitionSpec = { fadesIn togetherWith fadesOut using null }, contentKey = { it.id }, label = "called",
                    ) { mate ->
                        // Once there's a picture of them, that has gone on from their face.
                        Waiting(tether, mate, rings, !waits || shows.taken(mate.id)) { face ->
                            val at = shows.takeIf { waits && !it.goes && mate.id == called.id }?.onPage(face) ?: return@Waiting
                            val across = face.size.width / density.density
                            page.called = mate.id to Spot(Rect(at / density.density, Size(across, across)), 86f, 3.5f, 1f, corner(across))
                        }
                    }
                }
            }
        }
    }
}

/** Somebody among the pictures. */
private data class Framed(
    val mate: CallMate,
    val place: CallPane,
    /** How high what their camera sees is for its width. None: there's only their face. */
    val shape: Float?,
    /** There's nobody else to see: it can be zoomed into. */
    val alone: Boolean,
    val last: Last?,
)

/** The shared screen's id among everybody's. */
internal const val SCREEN = "/shared"

/** Something on the pictures or beside them: when those have just come from elsewhere, it comes after them. With [id], it comes and goes with that one. */
private fun Modifier.beside(stage: Stage, id: String? = null) = graphicsLayer {
    alpha = stage.beside * if (id == null) 1f else stage.pane(id)?.there ?: 0f
}

/** All of it is under the buttons: as long as those are there, there's no room on it for anything else. */
internal fun CallPane.buried(size: Size, display: CallDisplay) = kind == PaneKind.FILLING && y + 38 > size.height - display.foot

/** Who's small, and mustn't be covered; whoever is round has their name under them. */
private fun Stage.whoIsSmall() = panes.mapNotNull {
    when (it.kind) {
        PaneKind.SMALL -> it.home
        PaneKind.ROUND -> it.home.copy(bottom = it.home.bottom + 25)
        else -> null
    }
}

/** Where it is on the stage just now, and as far in front of the others; and as much of it to be [seen] as there is, unless it's [taken]. */
private fun Modifier.follows(stage: Stage, id: String, kind: PaneKind, taken: Boolean, seen: () -> Float = { 1f }): Modifier {
    // What fades is cut off at its edges: there has to be room for the shadow of a small one.
    val out = if (kind == PaneKind.SMALL || kind == PaneKind.ROUND) 16.dp else 0.dp
    return layout { measurable, room ->
        val place = stage.pane(id)?.place ?: Rect.Zero
        val more = out.roundToPx()
        // From one edge to the other, so that nothing is missing at the side of the display.
        val left = (place.left * density).roundToInt()
        val top = (place.top * density).roundToInt()
        val wide = (place.right * density).roundToInt() - left
        val high = (place.bottom * density).roundToInt() - top
        val picture = measurable.measure(Constraints.fixed(max(wide, 1) + 2 * more, max(high, 1) + 2 * more))
        layout(room.maxWidth, room.maxHeight) { picture.place(left - more, top - more, stage.pane(id)?.let(stage::depth) ?: 0f) }
    }.graphicsLayer { alpha = if (taken) 0f else (stage.pane(id)?.there ?: 0f) * seen() }.padding(out)
}

/** The longest a video is on either side, in pixels: phones and webcams send nothing larger, and more is only work. */
private const val LONGEST = 1600f

/**
 * All of a video, as large as fills its picture: what's cut off of it here may
 * be seen where it's shown next. It's laid out for where that picture belongs,
 * its [home], and only drawn larger or smaller on the way there, as it is
 * [now]. Both are in dp.
 */
internal fun Modifier.covers(shape: Float, home: () -> Size, now: () -> Rect) = layout { measurable, room ->
    val whole = covering(shape, home() * density)
    val part = min(LONGEST / max(whole.width, whole.height), 1f)
    val video = measurable.measure(Constraints.fixed(max((whole.width * part).roundToInt(), 1), max((whole.height * part).roundToInt(), 1)))
    layout(room.maxWidth, room.maxHeight) {
        video.placeWithLayer(0, 0) {
            val window = now()
            val all = covering(shape, window.size * density)
            transformOrigin = TransformOrigin(0f, 0f)
            scaleX = all.width / video.width
            scaleY = all.height / video.height
            translationX = window.left * density + all.left
            translationY = window.top * density + all.top
        }
    }
}

private fun Modifier.covers(stage: Stage, id: String, shape: Float): Modifier {
    fun pane() = stage.pane(id)
    return covers(shape, { pane()?.home?.size ?: Size(1f, 1f) }, { Rect(Offset.Zero, Size(pane()?.width ?: 1f, pane()?.height ?: 1f)) })
}

/** How much larger than it's laid out a video is to be seen. */
private fun Stage.enlarged(id: String, shape: Float, density: Float): Float {
    val home = covering(shape, (pane(id)?.home?.size ?: return 1f) * density)
    return max(max(home.width, home.height) / LONGEST, 1f)
}

/** Where it's to be seen in Tether's window, which it fills. */
private fun Stage.window(id: String, density: Float): IntRect? = pane(id)?.home?.let {
    IntRect(
        IntOffset((it.left * density).roundToInt(), (it.top * density).roundToInt()),
        IntSize((it.width * density).roundToInt(), (it.height * density).roundToInt()),
    )
}

/** What somebody's camera sees, or their picture. */
@Composable
private fun Picture(
    tether: Tether,
    room: Room?,
    stage: Stage,
    mate: CallMate,
    place: CallPane,
    shape: Float?,
    zoom: Zoom?,
    modifier: Modifier,
    /** They aren't in the call any more. */
    leaves: Boolean,
    /** They're shown in another way already. */
    taken: Boolean,
    last: Last?,
    over: @Composable BoxScope.() -> Unit,
) {
    val density = LocalDensity.current.density
    val round = place.kind == PaneKind.ROUND
    val video = mate.tile?.video?.takeIf { room != null && shape != null && !round }
    var come by rememberCome(video)
    // You know who you are, and mostly your camera is there in a moment: until then your face only goes along with its circle.
    val soon by produceState(mate.you, video) {
        delay(1500)
        value = false
    }
    val face by animateFloatAsState(if (round || !soon) 1f else 0f, tween(200), label = "face")
    Box(
        Modifier.follows(stage, mate.id, place.kind, taken).then(modifier).then(
            if (leaves) Modifier.clearAndSetSemantics {}
            else Modifier.semantics(mergeDescendants = true) {
                contentDescription = mate.name
                stateDescription = mate.state
            },
        ),
    ) {
        Box(Modifier.fillMaxSize().shines(stage, mate.id).edged(stage, mate.id)) {
            if (room != null && video != null && shape != null) {
                zoom?.shape = 1 / shape
                zoom?.covers = true
                Box(Modifier.fillMaxSize().then(if (zoom != null) Modifier.pinches(zoom) else Modifier)) {
                    VideoView(
                        room, video, mate.tile.mirrored, fit = false, Modifier.covers(stage, mate.id, 1 / shape), 1 / shape,
                        zoom = { (zoom?.scale ?: 1f) * stage.enlarged(mate.id, 1 / shape, density) },
                        seen = { stage.window(mate.id, density) }, onCome = { come = true },
                    )
                }
            }
            // When their camera goes off, the last of what it saw goes over this.
            val comes = if (video == null) EnterTransition.None else fadeIn(tween(200))
            AnimatedVisibility(video == null || !come, Modifier.fillMaxSize(), enter = comes, exit = fadeOut(tween(200))) {
                Box(
                    Modifier.fillMaxSize().drawBehind { drawRect(lerp(mate.hue.low, Shade.ground, stage.pane(mate.id)?.round ?: 0f)) }, Alignment.Center,
                ) {
                    val across = faceIn(place.kind, Size(place.width.toFloat(), place.height.toFloat()))
                    Avatar(
                        mate.called, across.dp, rememberPicture(tether, mate.picture),
                        // As large as where it belongs, also while there's less room.
                        Modifier.requiredSize(across.dp).graphicsLayer {
                            val pane = stage.pane(mate.id)
                            val now = (pane?.face ?: across) / across
                            scaleX = now
                            scaleY = now
                            alpha = max(face, pane?.round ?: 0f)
                        },
                    )
                }
            }
            if (last != null) Box(Modifier.fillMaxSize().filled(last) { Rect(Offset.Zero, size) })
        }
        over()
    }
}

/** A shine round somebody while they talk. */
private fun Modifier.shines(stage: Stage, id: String) = drawBehind {
    stage.picture
    val pane = stage.pane(id) ?: return@drawBehind
    val out = stage.loud(pane) * 7 * density
    if (out < 0.14f * density || pane.round == 0f) return@drawBehind
    val round = CornerRadius(pane.corner(0) * density + out)
    drawRoundRect(pane.hue.ring, Offset(-out, -out), Size(size.width + 2 * out, size.height + 2 * out), round, alpha = 0.28f * pane.round)
}

/**
 * With corners as round as they are just now; and while it lies above others,
 * with a shadow, and a ring in their colours. A large one has round corners
 * where they aren't at the edge of the display.
 */
private fun Modifier.edged(stage: Stage, id: String) = graphicsLayer {
    val pane = stage.pane(id) ?: return@graphicsLayer
    shadowElevation = pane.lift * density
    clip = true
    shape = if (pane.large) RectangleShape else RoundedCornerShape(
        pane.corner(0) * density, pane.corner(1) * density, pane.corner(2) * density, pane.corner(3) * density,
    )
}.drawWithCache {
    // What's beside the bow in a corner that's round, in the colour of the ground: for a large one that's less work than cutting it off.
    val beside = Path().apply {
        lineTo(1f, 0f)
        arcTo(Rect(0f, 0f, 2f, 2f), 270f, -90f, false)
        close()
    }
    onDrawWithContent {
        drawContent()
        val pane = stage.pane(id) ?: return@onDrawWithContent
        if (pane.large) {
            for (which in 0 until 4) {
                val round = pane.corner(which) * density
                if (round > 0) withTransform({
                    translate(if (which == 1 || which == 2) size.width else 0f, if (which >= 2) size.height else 0f)
                    scale(if (which == 1 || which == 2) -round else round, if (which >= 2) -round else round, Offset.Zero)
                }) { drawPath(beside, Shade.ground) }
            }
        } else if (pane.ring > 0) {
            val thick = pane.ring * density
            val round = CornerRadius(max(pane.corner(0) * density - thick / 2, 0f))
            drawRoundRect(pane.hue.ring, Offset(thick / 2, thick / 2), Size(size.width - thick, size.height - thick), round, style = Stroke(thick))
        }
    }
}

// Touches.

/** Somebody else: a tap for what's over the pictures, two to make them large, and holding them for how loud they are. */
@Composable
private fun Modifier.theirs(
    stage: Stage, mate: CallMate, kind: PaneKind, choice: Boolean, aloud: Boolean, actions: PictureActions, onTap: (Offset, IntSize) -> Unit,
): Modifier {
    val density = LocalDensity.current.density
    val tile = mate.tile ?: return this
    var at by remember { mutableStateOf(Offset.Zero) }
    var size by remember { mutableStateOf(IntSize.Zero) }
    val volume = {
        val place = (stage.pane(mate.id)?.place ?: Rect.Zero).let { Rect(it.topLeft * density, it.size * density) }
        // On a large picture, where it's held.
        val large = kind == PaneKind.FILLING || kind == PaneKind.WHOLE
        val here = if (large && !aloud) Rect(place.topLeft + at, 20 * density) else place
        actions.onVolume(tile) { here }
    }
    // Whoever has it read out has the buttons there all the time.
    val enlarges = kind == PaneKind.SMALL || aloud && choice && kind != PaneKind.ROUND
    return onSizeChanged { size = it }.pointerInput(Unit) {
        awaitEachGesture { at = awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial).position }
    }.combinedClickable(
        null, Focused, role = Role.Button,
        onClickLabel = when {
            enlarges && kind == PaneKind.WHOLE -> "show everybody"
            enlarges -> "show them large"
            else -> "change the volume"
        },
        onLongClickLabel = "change the volume",
        onLongClick = volume.takeIf { kind != PaneKind.ROUND },
    ) {
        when {
            enlarges -> actions.onLarge(tile.takeIf { kind != PaneKind.WHOLE })
            aloud || kind == PaneKind.ROUND -> volume()
            else -> onTap(at, size)
        }
    }
}

/** You: a tap for what's over the pictures. While you're small, you can be put into another corner. */
@Composable
private fun Modifier.yours(stage: Stage, id: String, kind: PaneKind, corner: Corner, size: Size, onTap: () -> Unit): Modifier {
    val display by rememberUpdatedState(size)
    val tap by rememberUpdatedState(onTap)
    val taps = Modifier.pointerInput(Unit) { detectTapGestures { tap() } }
    if (kind != PaneKind.SMALL && kind != PaneKind.ROUND) return then(taps)
    return pointerInput(stage) {
        var at = Offset.Zero
        val speeds = VelocityTracker()
        fun drop(speed: Offset) {
            val pane = stage.pane(id) ?: return
            // Where it would be a moment later.
            val middle = at + Offset(pane.width, pane.height) / 2f + speed * 0.12f
            corner.right = middle.x > display.width / 2
            corner.low = middle.y > display.height / 2
            stage.release(id, speed)
        }
        detectDragGestures(
            onDragStart = {
                at = stage.pane(id)?.place?.topLeft ?: Offset.Zero
                speeds.resetTracking()
            },
            onDragEnd = { drop(speeds.calculateVelocity().let { Offset(it.x, it.y) }) },
            onDragCancel = { drop(Offset.Zero) },
        ) { change, amount ->
            change.consume()
            at += amount / density
            speeds.addPosition(change.uptimeMillis, at)
            stage.hold(id, at)
        }
    }.then(taps)
}

// What's on the pictures.

/** On your own picture: the way to the other camera, where a thumb can reach it, at [modifier]; and in a small one that nobody hears you. */
@Composable
internal fun BoxScope.YourSigns(small: CallMate?, quiet: Boolean, onTurn: (() -> Unit)?, modifier: Modifier, round: Boolean = false) {
    // A face isn't covered by it.
    val at = if (round) Modifier.align(Alignment.BottomStart).offset((-5).dp, 3.dp) else Modifier.align(Alignment.TopStart).padding(6.dp)
    Fading(small?.run { if (deafened) Sign.HeadphoneOff else Sign.MicOff.takeIf { muted } }, at) { sign ->
        Box(Modifier.size(24.dp).onPicture(if (round) 12 else 8), Alignment.Center) { Icon(sign, null, across = if (round) 14.dp else 15.dp) }
    }
    val turn = lasting(onTurn) ?: return
    AnimatedVisibility(comes(!quiet && onTurn != null), modifier, enter = fadeIn(tween(200)), exit = fadeOut(tween(200))) {
        Box(Modifier.size(46.dp).clickable(null, null, onClick = turn).saysButton("Switch Camera", does = turn), Alignment.Center) {
            Box(Modifier.size(32.dp).onPicture(), Alignment.Center) { Icon(Sign.SwitchCamera, null, across = 17.dp) }
        }
    }
}

/** Somebody's name on their picture, or under it when it's a small round one; and what else there is to say about them. */
@Composable
private fun Name(
    stage: Stage,
    mate: CallMate,
    kind: PaneKind,
    /** Where they belong. None: they've left, or are shown as another kind. */
    now: CallPane?,
    quiet: Boolean,
    nameless: Boolean,
    corner: Corner,
    size: Size,
    display: CallDisplay,
    /** How far that reaches just now. */
    head: State<Dp>,
    onLarge: (() -> Unit)?,
    /** If they have the whole display, that's beside it. */
    volume: Boolean,
) {
    val round = kind == PaneKind.ROUND
    val there = now?.takeIf { !round || it.width >= 38 }
    val room = (lasting(there) ?: return).width.toFloat()
    val tiny = round || room < 100
    val names = !quiet && !nameless
    val sign = if (mate.deafened) Sign.HeadphoneOff else if (mate.muted) Sign.MicOff else null
    val shown = there != null && (names || sign != null || mate.said != null) && !there.buried(size, display)
    // It goes as it was.
    val words = lasting(NameWords(names, names && mate.sharing && !tiny, sign, mate.said, names && onLarge != null && !tiny).takeIf { shown }) ?: return
    val low by animateFloatAsState(
        size.height - display.foot.toFloat() + 2, if (Looks.still) snap() else spring(stiffness = 300f), label = "low",
    )
    val beside by animateFloatAsState(if (volume) VOLUME + 6 else 0f, if (Looks.still) snap() else tween(250), label = "beside")
    // It's easier to hit than it looks.
    val out = if (tiny) 0f else 8f
    val edge = if (tiny) 5f else 10f
    AnimatedVisibility(
        comes(shown),
        Modifier.zIndex(7f).layout { measurable, all ->
            val most = 2 * out + if (round) room + 17 else if (kind == PaneKind.WHOLE) size.width * 0.6f else room - 2 * edge
            val name = measurable.measure(Constraints(maxWidth = max((most * density).roundToInt(), 1)))
            layout(all.maxWidth, all.maxHeight) {
                val place = stage.pane(mate.id)?.place ?: return@layout
                val wide = name.width / density - 2 * out
                val high = name.height / density - 2 * out
                val at = when (kind) {
                    PaneKind.ROUND -> Offset(place.center.x - wide / 2, place.bottom + 4)
                    // Under the head, across from you.
                    PaneKind.WHOLE -> Offset(
                        if (corner.right && !corner.low) 14 + display.left.toFloat() + beside
                        else size.width - display.right.toFloat() - 14 - beside - wide,
                        head.value.value,
                    )
                    else -> {
                        val left = max(place.left, display.left.toFloat()) + edge
                        val end = min(place.bottom, low) - edge
                        // Nobody who's small down there is covered.
                        val covered = stage.whoIsSmall().filter { left + wide > it.left - 8 && left < it.right + 8 && end - high < it.bottom }
                        Offset(left, max(min(end, covered.minOfOrNull { it.top - 8 } ?: end) - high, place.top + 6))
                    }
                }
                name.place(((at.x - out) * density).roundToInt(), ((at.y - out) * density).roundToInt())
            }
        }.beside(stage, mate.id).clearAndSetSemantics {},
        enter = fadeIn(tween(250)), exit = fadeOut(tween(250)),
    ) {
        Row(
            (if (onLarge == null || quiet) Modifier else Modifier.clickable(null, null, onClick = onLarge)).padding(out.dp)
                .onPicture(if (tiny) 7 else 10).heightIn(min = if (tiny) 21.dp else 32.dp).padding(horizontal = if (tiny) 5.dp else 10.dp),
            Arrangement.spacedBy(if (tiny) 4.dp else 6.dp),
            Alignment.CenterVertically,
        ) {
            val across = if (tiny) 12.dp else 15.dp
            if (words.name) {
                Text(
                    mate.name, Modifier.weight(1f, fill = false), style = (if (tiny) tinyName else pictureName).beside(mate.hue), maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (words.sharing) Icon(Sign.MonitorUp, null, tint = mate.hue.after, across = across)
            if (words.sign != null) Icon(words.sign, null, tint = mate.hue.after, across = across)
            if (words.said != null) {
                val broken = mate.tile?.undecryptable == true
                val colour = if (broken) Shade.bad else Shade.warned
                Icon(if (broken) Sign.CircleAlert else Sign.TriangleAlert, null, tint = colour, across = across)
                if (!tiny) Text(words.said, color = colour, style = pictureName, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (words.large) {
                Icon(if (kind == PaneKind.WHOLE) Sign.Minimize2 else Sign.Maximize2, null, tint = Shade.ink.copy(alpha = 0.8f), across = across)
            }
        }
    }
}

/** How large the button for that is, and with the room round it for a finger. */
private const val VOLUME = 32f
private const val TOUCH = 46f

/**
 * Where that is on a picture beside others, from which [left] is in sight: where your own one has the way to the other camera, under
 * the [head]. If somebody [small] lies there, it's on the other side.
 */
internal fun volumeAt(place: Rect, head: Float, left: Float, small: List<Rect>): Offset {
    val top = max(head, place.top + 6)
    val right = place.right - TOUCH - 4
    val across = max(place.left, left) + 4
    fun free(x: Float) = small.none { it.overlaps(Rect(Offset(x, top), Size(TOUCH, TOUCH))) }
    return Offset(if (free(right) || !free(across)) right else across, top)
}

/**
 * Where the buttons of that [size] go on a shared screen that's there: into its lower right corner, as far as that's to be seen between
 * [head] and [low]. Nobody who's [small] is covered: then they're beside them, or above them.
 */
internal fun buttonsAt(place: Rect, size: Size, head: Float, low: Float, small: List<Rect>): Offset {
    val edge = 8f
    val corner = Offset(place.right - edge - size.width, min(place.bottom, low) - edge - size.height)
    fun near(at: Offset) = Rect(at, size).inflate(edge - 1).let { all -> small.filter { it.overlaps(all) } }
    val there = near(corner).ifEmpty { return corner }
    val beside = corner.copy(x = there.minOf { it.left } - edge - size.width)
    val above = corner.copy(y = there.minOf { it.top } - edge - size.height)
    return listOf(beside, above).firstOrNull { it.x >= place.left + edge && it.y >= max(place.top, head) && near(it).isEmpty() } ?: corner
}

/** Whether it's [there]. It fades in as well when that's so from the beginning. */
@Composable
private fun comes(there: Boolean) = remember { MutableTransitionState(false) }.apply { targetState = there }

/** How loud somebody is, on their picture. A finger that stays there does the same, but nobody knows. */
@Composable
private fun TheirVolume(
    stage: Stage, id: String, kind: PaneKind, sounds: List<Tile>, corner: Corner, size: Size, display: CallDisplay, head: State<Dp>,
    onVolume: OnVolume,
) {
    if (kind != PaneKind.FILLING && kind != PaneKind.WHOLE) return
    // It goes as it was.
    val last = lasting(sounds.ifEmpty { null }) ?: return
    val room = (TOUCH - VOLUME) / 2
    AnimatedVisibility(
        comes(sounds.isNotEmpty()),
        Modifier.zIndex(7f).layout { measurable, all ->
            val button = measurable.measure(Constraints())
            layout(all.maxWidth, all.maxHeight) {
                val place = stage.pane(id)?.place ?: return@layout
                val at = if (kind == PaneKind.WHOLE) {
                    // Beside their name.
                    val x = if (corner.right && !corner.low) 14 + display.left.toFloat() else size.width - display.right.toFloat() - 14 - VOLUME
                    Offset(x - room, head.value.value - room)
                } else {
                    volumeAt(place, head.value.value, display.left.toFloat(), stage.whoIsSmall())
                }
                button.place((at.x * density).roundToInt(), (at.y * density).roundToInt())
            }
            // Whoever has it read out does that with the picture.
        }.beside(stage, id).clearAndSetSemantics {},
        enter = fadeIn(tween(200)), exit = fadeOut(tween(200)),
    ) { VolumeButton(last, onVolume, VOLUME.dp, room.dp) }
}

/** What's beside somebody's name, or without it once everything else is gone. */
private class NameWords(val name: Boolean, val sharing: Boolean, val sign: Sign?, val said: String?, val large: Boolean)

private val pictureName = look(13.5, FontWeight.SemiBold)
private val tinyName = look(12.0, FontWeight.SemiBold)

/** What somebody shares, among everybody's pictures; or small, beside somebody large. */
@Composable
private fun Shared(
    room: Room?, stage: Stage, tile: Tile, kind: PaneKind,
    /** Its width over its height, once that's known. */
    shape: Float?,
    above: State<Dp>, below: State<Dp>, quiet: Boolean,
    /** It's among them. Otherwise it's about to be, or isn't shared any more. */
    there: Boolean,
    /** There should have been a picture of it by now. */
    late: Boolean,
    /** It's shown in another way already. */
    taken: Boolean,
    actions: PictureActions, onTap: () -> Unit,
) {
    val density = LocalDensity.current.density
    val small = kind == PaneKind.SMALL
    val video = tile.video
    val sounds = actions.sounds(tile)
    var come by rememberCome(video, tile.key)
    // Until then it would only be black.
    val dark = late || tile.undecryptable
    val seen by animateFloatAsState(if (come || dark) 1f else 0f, tween(250), label = "seen")
    var at by remember { mutableStateOf(Offset.Zero) }
    val volume = {
        val place = (stage.pane(SCREEN)?.place ?: Rect.Zero).let { Rect(it.topLeft * density, it.size * density) }
        // If it's large, where it's held.
        val here = if (small) place else Rect(place.topLeft + at, 20 * density)
        actions.onVolume(sounds.first()) { here }
    }
    val touch = if (!there) {
        Modifier.clearAndSetSemantics {}
    } else {
        Modifier.pointerInput(Unit) {
            awaitEachGesture { at = awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial).position }
        }.combinedClickable(
            null, Focused, role = Role.Button, onClickLabel = if (small) "show everybody" else "show it on the whole display",
            onLongClickLabel = "change the volume", onLongClick = volume.takeIf { sounds.isNotEmpty() },
        ) { if (small) actions.onLarge(null) else onTap() }.semantics(mergeDescendants = true) { contentDescription = tile.name }
    }
    Box(Modifier.follows(stage, SCREEN, kind, taken) { seen }.then(touch)) {
        Box(Modifier.fillMaxSize().edged(stage, SCREEN).background(Color.Black)) {
            if (room != null && video != null && !tile.undecryptable) {
                val whole = shape ?: 1f
                VideoView(
                    room, video, false, fit = false, Modifier.covers(stage, SCREEN, whole), shape, rare = true,
                    zoom = { stage.enlarged(SCREEN, whole, density) }, seen = { stage.window(SCREEN, density) }, onCome = { come = true },
                )
            }
            AnimatedVisibility(dark && !come, enter = EnterTransition.None, exit = fadeOut(tween(200))) {
                Box(Modifier.fillMaxSize().background(Color.Black))
            }
        }
    }
    AnimatedVisibility(
        comes(there && !quiet && !small),
        Modifier.zIndex(7f).layout { measurable, all ->
            val buttons = measurable.measure(all.copy(minWidth = 0, minHeight = 0))
            layout(all.maxWidth, all.maxHeight) {
                val place = stage.pane(SCREEN)?.place ?: return@layout
                val at = buttonsAt(
                    place, Size(buttons.width / density, buttons.height / density), above.value.value, all.maxHeight / density - below.value.value,
                    stage.whoIsSmall(),
                )
                buttons.place((at.x * density).roundToInt(), (at.y * density).roundToInt())
            }
        }.beside(stage, SCREEN),
        enter = fadeIn(tween(200)), exit = fadeOut(tween(200)),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            VolumeButton(sounds, actions.onVolume)
            FullButton { actions.onLarge(tile) }
        }
    }
}

/** Dark behind what's over the pictures, so it can be read whatever is under it. */
@Composable
private fun BoxScope.Shades(shown: Boolean, above: State<Dp>, below: State<Dp>, modifier: Modifier) {
    fun Modifier.high(by: State<Dp>, more: Dp) = layout { measurable, room ->
        val high = (by.value + more).roundToPx()
        val shade = measurable.measure(Constraints.fixed(room.maxWidth, high))
        layout(shade.width, high) { shade.place(0, 0) }
    }
    val dark = Color(0xFF0E0F12)
    AnimatedVisibility(shown, modifier.align(Alignment.TopCenter), enter = fadeIn(tween(300)), exit = fadeOut(tween(300))) {
        Box(
            Modifier.high(above, 30.dp).background(
                Brush.verticalGradient(0f to dark.copy(alpha = 0.78f), 0.55f to dark.copy(alpha = 0.48f), 1f to dark.copy(alpha = 0f)),
            ),
        )
    }
    AnimatedVisibility(shown, modifier.align(Alignment.BottomCenter), enter = fadeIn(tween(300)), exit = fadeOut(tween(300))) {
        Box(
            Modifier.high(below, 56.dp).background(
                Brush.verticalGradient(0f to dark.copy(alpha = 0f), 0.45f to dark.copy(alpha = 0.6f), 1f to dark.copy(alpha = 0.86f)),
            ),
        )
    }
}

/** Whom you're calling, while you see yourself. */
@Composable
private fun Waiting(
    tether: Tether, mate: CallMate, rings: Boolean,
    /** They're shown in another way already. */
    taken: Boolean,
    /** Their face is there. */
    onPlaced: (LayoutCoordinates) -> Unit,
) {
    val still = Looks.still
    val pull = remember { Animatable(0f) }
    LaunchedEffect(still, rings) {
        // Somebody pulls at the line.
        while (rings && !still) {
            pull.animateTo(
                0f,
                keyframes {
                    durationMillis = 1500
                    5f at 120
                    -4f at 240
                    2f at 360
                    -1f at 480
                    0f at 675
                },
            )
        }
    }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 28.dp).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(4.dp),
        Alignment.CenterHorizontally,
    ) {
        Box(
            // Only drawn there: a screen reader would be told of every step otherwise.
            Modifier.onPlaced(onPlaced).drawWithContent { if (!taken) translate(top = pull.value * density) { this@drawWithContent.drawContent() } }.size(99.dp)
                .background(Shade.ground, CircleShape)
                .drawBehind { drawCircle(mate.hue.ring, size.minDimension / 2 - 1.75f * density, style = Stroke(3.5f * density)) },
            Alignment.Center,
        ) { Avatar(mate.called, 86.dp, rememberPicture(tether, mate.picture)) }
        Text(
            mate.name, Modifier.padding(top = 8.dp), style = look(25.0, FontWeight.Bold), textAlign = TextAlign.Center, maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        val said = lasting(mate.said)
        Softly(mate.said != null) { Text(said.orEmpty(), color = Shade.ink, style = look(16.0), textAlign = TextAlign.Center) }
    }
}
