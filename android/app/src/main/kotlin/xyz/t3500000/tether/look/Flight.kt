package xyz.t3500000.tether.look

import android.os.Build
import android.view.SurfaceControl
import android.view.View
import android.view.ViewTreeObserver
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitVerticalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.layout.positionOnScreen
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.LayoutAwareModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.requireDensity
import androidx.compose.ui.platform.InspectorInfo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.toSize
import kotlin.coroutines.resume
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sign
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull

/** Where a picture has its place on a page, as it lies on the screen. */
internal class Origin(
    /** All of that place, and what's to be seen of it: the rest may be under the edge of a list. */
    val all: Rect,
    val seen: Rect,
    /** How round its corners are. */
    val corner: Float,
    /** The picture fills it, or else it's whole in the middle of it. */
    val fills: Boolean,
)

/** Where the pictures on a page are. One that's opened grows out of its place there, and goes back into it. */
@Stable
internal class Origins {
    /** The one that's out of its place, which is empty meanwhile. */
    var away by mutableStateOf<String?>(null)
    internal val marks = HashSet<OriginNode>()

    /** None if so little of it is to be seen that nobody would know where it goes. */
    fun find(id: String): Origin? = marks.filter { it.id == id }.mapNotNull { it.origin() }.maxByOrNull { it.seen.width * it.seen.height }
}

internal val LocalOrigins = staticCompositionLocalOf { Origins() }

/** This is the place of that picture on its page. */
@Composable
internal fun Modifier.origin(id: String, corner: Dp, fills: Boolean = true): Modifier = this then OriginElement(LocalOrigins.current, id, corner, fills)

private data class OriginElement(val origins: Origins, val id: String, val corner: Dp, val fills: Boolean) : ModifierNodeElement<OriginNode>() {
    override fun create() = OriginNode(origins, id, corner, fills)

    override fun update(node: OriginNode) {
        node.onDetach()
        node.origins = origins
        node.onAttach()
        node.id = id
        node.corner = corner
        node.fills = fills
    }

    override fun InspectorInfo.inspectableProperties() {
        name = "origin"
    }
}

internal class OriginNode(var origins: Origins, var id: String, var corner: Dp, var fills: Boolean) :
    Modifier.Node(), LayoutAwareModifierNode, DrawModifierNode {
    private var place: LayoutCoordinates? = null

    override fun onAttach() {
        origins.marks += this
    }

    override fun onDetach() {
        origins.marks -= this
    }

    override fun onPlaced(coordinates: LayoutCoordinates) {
        place = coordinates
    }

    override fun ContentDrawScope.draw() {
        if (origins.away != id) drawContent()
    }

    fun origin(): Origin? {
        val place = place?.takeIf { it.isAttached } ?: return null
        val at = place.positionOnScreen()
        val all = Rect(at, place.size.toSize())
        // The window needn't begin where the screen does.
        val seen = place.boundsInWindow().translate(at - place.positionInWindow())
        if (seen.width * seen.height < all.width * all.height / 4) return null
        return Origin(all, seen, with(requireDensity()) { corner.toPx() }, fills)
    }
}

/** Where a picture lies that's as large as it can be with all of it in there. [wide]: its width over its height. */
internal fun whole(wide: Float, room: Rect): Rect = middle(wide, room, min(room.width, room.height * wide))

/** As small as it can be and leave nothing of that empty. */
internal fun filling(wide: Float, room: Rect): Rect = middle(wide, room, max(room.width, room.height * wide))

private fun middle(wide: Float, room: Rect, width: Float) =
    Rect(room.center - Offset(width / 2, width / wide / 2), Size(width, width / wide))

/** How what fills the screen is drawn now: so much larger, moved so far, and what shows of it before that's done (null: all of it). */
internal class Lie(val scale: Float, val move: Offset, val cut: RoundRect?)

/** Takes a picture from its place on a page to the whole screen, where a finger can pull it away, and back into its place. */
@Stable
internal class Flight(
    /** It's there at once, for people who turned animations off. */
    private val still: Boolean,
    private val density: Float,
) {
    /** Where it comes from or goes to. None: it fades in or out. */
    var origin by mutableStateOf<Origin?>(null)

    /** The picture's width over its height. */
    var wide by mutableFloatStateOf(1f)

    /** How far it's on its way out of its place, of 1. */
    var out by mutableFloatStateOf(if (still) 1f else 0f)
        private set
    private var speed = 0f

    /** It's there: now there's time for everything else. */
    var arrived by mutableStateOf(still)
        private set

    /** It's on its way back. */
    var leaving by mutableStateOf(false)
        private set

    /** How far it's been pulled from the middle. */
    var pulled by mutableStateOf(Offset.Zero)
        private set
    private var held = false

    /** What was zoomed into sets out from there. */
    private var zoomed by mutableFloatStateOf(1f)
    private var zoomedAt by mutableStateOf(Offset.Zero)

    /** How dark it is behind it. */
    val dark: Float get() = out * (1 - min(pulled.getDistance() / density / FADES, 0.7f))

    /** It's taken along by a finger. */
    fun pull(by: Offset) {
        held = true
        pulled += by
    }

    suspend fun arrive() {
        val way = Glide(out - 1, speed)
        frames { passed ->
            if (leaving) return@frames false
            way.step(COMES, passed)
            speed = way.speed
            out = min(1 + way.away, 1f)
            -way.away > NEAR
        }
        if (leaving) return
        out = 1f
        speed = 0f
        arrived = true
    }

    /** Back to the middle, with the finger's speed. */
    suspend fun letGo(thrown: Velocity) {
        held = false
        if (!still) {
            val x = Glide(pulled.x, thrown.x)
            val y = Glide(pulled.y, thrown.y)
            frames { passed ->
                if (held || leaving) return@frames false
                x.step(COMES, passed)
                y.step(COMES, passed)
                pulled = Offset(x.away, y.away)
                pulled.getDistance() > 0.5f
            }
        }
        if (!held && !leaving) pulled = Offset.Zero
    }

    /** Back into its place, with the finger's speed, and from what was zoomed into. */
    suspend fun leave(thrown: Velocity, zoomed: Float, zoomedAt: Offset) {
        leaving = true
        arrived = false
        this.zoomed = zoomed
        this.zoomedAt = zoomedAt
        val way = Glide(out, speed)
        val x = Glide(pulled.x, thrown.x)
        val y = Glide(pulled.y, thrown.y)
        frames { passed ->
            way.step(GOES, passed)
            x.step(GOES, passed)
            y.step(GOES, passed)
            // Without a place to go to, it goes on where the finger took it.
            pulled = if (origin != null) Offset(x.away, y.away) else pulled + Offset(thrown.x, thrown.y) * (min(passed, Glide.LATE) * out)
            out = max(way.away, 0f)
            way.away > NEAR * 2
        }
        out = 0f
    }

    private suspend fun frames(step: (Float) -> Boolean) {
        var last = withFrameNanos { it }
        do {
            val on = withFrameNanos { now -> step((now - last) / 1e9f).also { last = now } }
        } while (on)
    }

    /** [room]: what it has all to itself in the end, and [at]: where that begins on the screen. */
    fun lie(room: Rect, at: Offset): Lie {
        val there = whole(wide, room)
        val size = zoomed * (1 - min(max(pulled.y, 0f) / density / SHRINKS, 0.3f))
        val held = Rect(room.center + (there.topLeft - room.center) * size + zoomedAt + pulled, there.size * size)
        val from = origin
        if (from == null || out == 1f) return Lie(size, held.topLeft - there.topLeft * size, null)
        val place = from.all.translate(-at)
        val now = lerp(if (from.fills) filling(wide, place) else whole(wide, place), held, out)
        val scale = now.width / there.width
        val move = now.topLeft - there.topLeft * scale
        val seen = lerp(from.seen.translate(-at), held, out)
        val round = CornerRadius(from.corner * (1 - out) / scale)
        // Where its place goes on under an edge, it's cut off straight.
        val (left, top) = (from.seen.left < from.all.left + 1) to (from.seen.top < from.all.top + 1)
        val (right, bottom) = (from.seen.right > from.all.right - 1) to (from.seen.bottom > from.all.bottom - 1)
        fun corner(there: Boolean) = if (there) round else CornerRadius.Zero
        return Lie(
            scale, move,
            RoundRect(
                Rect((seen.topLeft - move) / scale, seen.size / scale),
                corner(left && top), corner(right && top), corner(right && bottom), corner(left && bottom),
            ),
        )
    }

    fun GraphicsLayerScope.fly(at: Offset) {
        if (size.isEmpty()) return
        val lie = lie(Rect(Offset.Zero, size), at)
        transformOrigin = TransformOrigin(0f, 0f)
        scaleX = lie.scale
        scaleY = lie.scale
        translationX = lie.move.x
        translationY = lie.move.y
        if (origin == null) {
            alpha = out
            compositingStrategy = CompositingStrategy.ModulateAlpha
        }
        lie.cut?.let {
            clip = true
            shape = Cut(it)
        }
    }

    /** For what lies in the middle of it in its place: that stays as large as it is, and goes. */
    fun GraphicsLayerScope.goes() {
        if (size.isEmpty()) return
        val scale = lie(Rect(Offset.Zero, size), Offset.Zero).scale
        scaleX = 1 / scale
        scaleY = 1 / scale
        alpha = if (origin == null) 0f else max(1 - 3 * out, 0f)
        compositingStrategy = CompositingStrategy.ModulateAlpha
    }

    private class Cut(val rect: RoundRect) : Shape {
        override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline = Outline.Rounded(rect)
    }

    companion object {
        /** How quick it is on its way out of its place, and back. */
        const val COMES = 19f
        const val GOES = 21f

        /** Nothing one would see. */
        const val NEAR = 0.001f

        /** Pulled so many dp, there's nothing dark behind it any more, or it's nothing but a point. It never gets that far. */
        const val FADES = 400f
        const val SHRINKS = 1000f
    }
}

/** Pulled [far] enough and let go it goes back where it came from, or thrown, but not if it's on its way to the middle again. */
internal fun goesAway(pulled: Float, speed: Float, far: Float): Boolean {
    val on = speed * sign(pulled)
    return on > far * 6 || abs(pulled) > far && on > -far * 2
}

/**
 * Follows a finger that sets out up or down, wherever it goes then, if it [may]
 * when it comes down. This stays where it is when it may not: taken away, it
 * would end whatever fingers are doing just then to what's in it, such as
 * zooming into that, which is why it may not any more.
 */
@Composable
internal fun Modifier.pulls(may: Boolean, onPull: (Offset) -> Unit, onLetGo: (Velocity) -> Unit): Modifier {
    val allowed by rememberUpdatedState(may)
    val pull by rememberUpdatedState(onPull)
    val letGo by rememberUpdatedState(onLetGo)
    return pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            if (!allowed) return@awaitEachGesture
            val speed = VelocityTracker()
            speed.addPointerInputChange(down)
            val begun = awaitVerticalTouchSlopOrCancellation(down.id) { change, over ->
                change.consume()
                pull(Offset(0f, over))
            } ?: return@awaitEachGesture
            speed.addPointerInputChange(begun)
            val done = drag(begun.id) { change ->
                speed.addPointerInputChange(change)
                pull(change.positionChange())
                change.consume()
            }
            letGo(if (done) speed.calculateVelocity() else Velocity.Zero)
        }
    }
}

/** What the window this is in draws next is on the screen. */
internal suspend fun View.shown() {
    withFrameNanos { }
    withTimeoutOrNull(500) {
        suspendCancellableCoroutine { waiting ->
            fun go() {
                if (waiting.isActive) waiting.resume(Unit)
            }
            val surface = if (Build.VERSION.SDK_INT >= 33) rootSurfaceControl else null
            if (surface != null && Build.VERSION.SDK_INT >= 33) {
                surface.applyTransactionOnDraw(SurfaceControl.Transaction().addTransactionCommittedListener({ post(it) }, ::go))
            } else if (Build.VERSION.SDK_INT >= 29) {
                viewTreeObserver.registerFrameCommitCallback { post(::go) }
            } else {
                viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
                    override fun onPreDraw(): Boolean {
                        viewTreeObserver.removeOnPreDrawListener(this)
                        post(::go)
                        return true
                    }
                })
            }
            invalidate()
        }
    }
    // Before Android 13 there's no word of when it's seen: a few pictures after it was drawn.
    repeat(if (Build.VERSION.SDK_INT >= 33) 1 else 3) { withFrameNanos { } }
}
