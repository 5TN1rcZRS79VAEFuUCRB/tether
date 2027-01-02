package xyz.t3500000.tether.ui

import android.app.Activity
import android.app.PendingIntent
import android.app.PictureInPictureParams
import android.app.RemoteAction
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.graphics.SurfaceTexture
import android.graphics.drawable.Icon
import android.os.Build
import android.util.Rational
import android.view.accessibility.AccessibilityManager
import androidx.activity.ComponentActivity
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.toAndroidRect
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toOffset
import androidx.compose.ui.unit.toRect
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.util.lerp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.app.PictureInPictureModeChangedInfo
import androidx.core.util.Consumer
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import io.livekit.android.renderer.TextureViewRenderer
import io.livekit.android.room.Room
import io.livekit.android.room.track.VideoTrack
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import livekit.org.webrtc.RendererCommon
import livekit.org.webrtc.VideoFrame
import livekit.org.webrtc.VideoSink
import xyz.t3500000.tether.R
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.CallService
import xyz.t3500000.tether.calls.Shown
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.Watching
import xyz.t3500000.tether.calls.shapeOf
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.look

// The videos of a call, and what the phone does while they're watched.

/** A phone held sideways, or half a display: too low for much above a picture and below it. */
@Composable
internal fun sideways(): Boolean = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() } < 480.dp

/** A shared screen or somebody's camera, by itself; or else who it is. */
@Composable
internal fun TileView(
    tether: Tether,
    room: Room,
    tile: Tile,
    modifier: Modifier = Modifier,
    /** All of it, or as large as fills the room. */
    fit: Boolean = true,
    face: Dp = 72.dp,
    zoom: () -> Float = { 1f },
    onCome: () -> Unit = {},
) {
    Box(modifier.semantics { contentDescription = tile.name }, Alignment.Center) {
        val video = tile.video
        if (video != null && !tile.undecryptable) {
            VideoView(
                room, video, tile.mirrored, fit, Modifier.fillMaxSize(), videoShape(room, video, tile.key), rare = tile.screen, zoom = zoom, onCome = onCome,
            )
        } else if (!tile.screen || tile.undecryptable) {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Avatar(tile.name, face, rememberPicture(tether, tile.userId))
                if (tile.undecryptable) Text("Can't decrypt", color = Shade.bad, style = look(13.0, FontWeight.SemiBold))
            }
        }
    }
}

/** `zoom`: how much what's shown in here is enlarged. */
@Composable
internal fun VideoView(
    room: Room,
    track: VideoTrack,
    mirror: Boolean,
    fit: Boolean,
    modifier: Modifier = Modifier,
    shape: Float? = videoShape(room, track),
    /** A screen that doesn't change comes once a second. */
    rare: Boolean = false,
    zoom: () -> Float = { 1f },
    /** Where in Tether's window it's to be seen, if it goes on beyond that. */
    seen: (() -> IntRect?)? = null,
    /** Its first picture is there. */
    onCome: () -> Unit = {},
) {
    var renderer by remember { mutableStateOf<VideoScreen?>(null) }
    // It's black until the next picture comes: so here's the last one from where it was shown till now.
    var before by remember(track) { mutableStateOf<Shown.Before?>(Shown.Before(Shown.picture(track))) }
    // Shared screens are shown whole, so the view takes the video's shape.
    val filled = if (fit && shape != null) Modifier.aspectRatio(shape) else Modifier.fillMaxSize()
    Box(modifier, contentAlignment = Alignment.Center) {
        // Laid out for another shape, the first one would be stretched until the next.
        if (shape != null || !rare) AndroidView(
            factory = { context -> VideoScreen(context).also { room.initVideoRenderer(it); renderer = it } },
            update = { view ->
                view.setMirror(mirror)
                view.setScalingType(
                    if (fit) RendererCommon.ScalingType.SCALE_ASPECT_FIT else RendererCommon.ScalingType.SCALE_ASPECT_FILL,
                )
            },
            onRelease = { it.release() },
            modifier = filled,
        )
        before?.picture?.asImageBitmap()?.let {
            Canvas(filled.clipToBounds()) {
                val part = partOf(it.width / it.height.toFloat(), shape, size, fit)
                drawImage(
                    it, dstOffset = IntOffset(((size.width - part.width) / 2).roundToInt(), ((size.height - part.height) / 2).roundToInt()),
                    dstSize = IntSize(part.width.roundToInt(), part.height.roundToInt()),
                )
            }
        }
    }
    val early = remember(track) { Early().takeIf { rare } }
    if (early != null) {
        DisposableEffect(track) {
            track.goesTo(early)
            onDispose {
                track.goesTo(early, no = true)
                early.goesTo(null)
            }
        }
    }
    val view = renderer ?: return
    val known by rememberUpdatedState(shape)
    val come by rememberUpdatedState(onCome)
    val place by rememberUpdatedState(seen)
    val side by rememberUpdatedState { (shorterSide(IntSize(view.width, view.height), shape, fit) * zoom()).roundToInt() }
    DisposableEffect(track, view) {
        // Told once, on a thread of its own; a moment later it's on the display.
        val there = {
            before = null
            come()
        }
        view.addFrameListener({ view.postDelayed(there, 50) }, 0f)
        view.onReady = {
            early?.let { track.goesTo(it, no = true) }
            early?.goesTo(view)
        }
        track.goesTo(view)
        val gone = Shown.add(track, view, { known }, { before }, seen?.let { { place?.invoke() } }) { side() }
        onDispose {
            gone()
            track.goesTo(view, no = true)
        }
    }
    // Behind another app it isn't in sight, though still here.
    LifecycleResumeEffect(view) {
        Shown.changed()
        onPauseOrDispose {}
    }
}

/** One after the other, as they're asked for. */
private val sinks = CoroutineScope(Dispatchers.IO.limitedParallelism(1))

/**
 * Its pictures go there from now on, or [no] longer. WebRTC sees to that on a thread of its own, and whoever asks for it has
 * to wait: a fifth of a second while a call ends. In here that isn't the one that draws.
 */
private fun VideoTrack.goesTo(sink: VideoSink, no: Boolean = false) {
    sinks.launch { runCatching { if (no) removeRenderer(sink) else addRenderer(sink) } }
}

/** It says when it can draw: whatever has come before that is lost. */
private class VideoScreen(context: Context) : TextureViewRenderer(context) {
    private var ready = false

    var onReady = {}
        set(value) {
            field = value
            if (ready) value()
        }

    override fun onSurfaceTextureAvailable(surface: SurfaceTexture, i: Int, i1: Int) {
        super.onSurfaceTextureAvailable(surface, i, i1)
        ready = true
        onReady()
    }

    override fun onSurfaceTextureDestroyed(surface: SurfaceTexture): Boolean {
        ready = false
        return super.onSurfaceTextureDestroyed(surface)
    }
}

/** Keeps the last picture of a video until there's something to draw it on. */
private class Early : VideoSink {
    private var last: VideoFrame? = null
    private var over = false

    @Synchronized
    override fun onFrame(frame: VideoFrame) {
        if (over) return
        // A copy: as long as somebody has one of its own, the decoder may have to wait.
        val copy = VideoFrame(frame.buffer.toI420() ?: return, frame.rotation, frame.timestampNs)
        last?.release()
        last = copy
    }

    /** From now on [view] gets them by itself. */
    @Synchronized
    fun goesTo(view: VideoSink?) {
        over = true
        last?.let {
            view?.onFrame(it)
            it.release()
        }
        last = null
    }
}

/** What somebody's camera saw last, once it has gone off: that fades away over their face. */
@Stable
internal class Last(val picture: ImageBitmap) {
    private val goes = Animatable(1f)

    /** How much of it is still to be seen. */
    val there get() = goes.value

    suspend fun go() {
        goes.animateTo(0f, tween(200))
    }
}

/** Filled with that, as it was with the video: in the [window] they have just now, in pixels. */
internal fun Modifier.filled(last: Last, window: DrawScope.() -> Rect) = drawBehind {
    val part = window()
    val picture = last.picture
    val all = covering(picture.width / picture.height.toFloat(), part.size)
    withTransform({
        translate(part.left + all.left, part.top + all.top)
        scale(all.width / picture.width, all.height / picture.height, Offset.Zero)
    }) { drawImage(picture, alpha = last.there) }
}

/**
 * How large that part of a video of this shape is in a view of this size, of
 * which a view of the shape `seen` showed as much as filled it.
 */
internal fun partOf(seen: Float, shape: Float?, view: Size, fit: Boolean): Size {
    val whole = shape ?: seen
    val high = if (fit) minOf(view.width / whole, view.height) else maxOf(view.width / whole, view.height)
    return if (seen < whole) Size(high * seen, high) else Size(high * whole, high * whole / seen)
}

/** How long the shorter side of a picture of this shape is in there, with what's cut off. */
private fun shorterSide(room: IntSize, shape: Float?, fit: Boolean): Float {
    val (width, height) = room.width.toFloat() to room.height.toFloat()
    if (shape == null || width == 0f || height == 0f) return minOf(width, height)
    val asWide = (shape >= width / height) == fit
    return if (asWide) minOf(width, width / shape) else minOf(height * shape, height)
}

/** How long the last picture of what has stopped stays, once it has been asked for anew. */
private const val STAYS = 3000L

/** Whether there's a picture of that one. */
private class Come(val video: VideoTrack?, there: Boolean) {
    val there = mutableStateOf(there)
}

/**
 * There's a picture of it, here or elsewhere. When nothing comes of somebody's camera or screen any more, it's asked for
 * anew, and then it's another [video]: the last picture stays for a while instead of going until the next one is here.
 */
@Composable
internal fun rememberCome(video: VideoTrack?, whose: Any? = null): MutableState<Boolean> {
    val last = remember(whose) { arrayOf<Come?>(null) }
    val come = remember(video, whose) {
        val stays = last[0]?.let { it.video != null && it.there.value } == true
        Come(video, video != null && (stays || Shown.has(video))).also { last[0] = it }
    }
    LaunchedEffect(come) {
        if (video == null || !come.there.value) return@LaunchedEffect
        delay(STAYS)
        if (!Shown.has(video)) come.there.value = false
    }
    return come.there
}

/** The video's width over its height, once that's known: what's said of it before its first picture may be wrong. */
@Composable
internal fun videoShape(room: Room?, track: VideoTrack?, whose: Any? = null): Float? {
    val last = remember(whose) { arrayOf<Float?>(null) }
    // Asked for anew, it's most likely still of the same one.
    var aspect by remember(track) { mutableStateOf(track?.let { Shown.shape(it) ?: last[0] }) }
    last[0] = aspect
    if (track != null) {
        DisposableEffect(track) {
            val sink = VideoSink { frame ->
                val shape = frame.rotatedWidth.toFloat() / frame.rotatedHeight.coerceAtLeast(1)
                if (shape != aspect) aspect = shape
            }
            track.goesTo(sink)
            onDispose { track.goesTo(sink, no = true) }
        }
        // Only once that's known there's room for it somewhere.
        if (aspect == null) {
            val window = LocalWindowInfo.current.containerSize
            LifecycleStartEffect(track) {
                Shown.awaited += track to shorterSide(window, room?.shapeOf(track), fit = true).roundToInt()
                onStopOrDispose { Shown.awaited -= track }
            }
        }
    }
    return aspect
}

/** Keep the screen on while this is shown: someone's video or screen
 * being watched doesn't count as using the phone. */
@Composable
internal fun KeepScreenOn(on: Boolean) {
    val view = LocalView.current
    DisposableEffect(view, on) {
        view.keepScreenOn = on
        onDispose { view.keepScreenOn = false }
    }
}

/** Someone has the screen read out, and can't find buttons that hide. */
@Composable
internal fun readAloud(): Boolean {
    val context = LocalContext.current
    val manager = remember { context.getSystemService(AccessibilityManager::class.java) }
    var on by remember { mutableStateOf(manager.isTouchExplorationEnabled) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { on = it }
        manager.addTouchExplorationStateChangeListener(listener)
        onDispose { manager.removeTouchExplorationStateChangeListener(listener) }
    }
    return on
}

/** Tether itself is that small window over other apps just now: there's only room for a picture. */
@Composable
internal fun shrunk(): Boolean {
    val activity = LocalContext.current.findActivity() as? ComponentActivity ?: return false
    var shrunk by remember { mutableStateOf(activity.isInPictureInPictureMode) }
    DisposableEffect(activity) {
        val listener = Consumer<PictureInPictureModeChangedInfo> {
            // What was to be seen till now goes on, in the one as in the other.
            Shown.keep()
            shrunk = it.isInPictureInPictureMode
        }
        activity.addOnPictureInPictureModeChangedListener(listener)
        onDispose { activity.removeOnPictureInPictureModeChangedListener(listener) }
    }
    return shrunk
}

/**
 * Lets Android shrink Tether into a small window when the person goes to
 * another app while there's something to watch in the call, and shows it there.
 */
@Composable
internal fun SmallWindow(tether: Tether, call: Call?, page: CallPage, shrunk: Boolean) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return
    val activity = LocalContext.current.findActivity() ?: return
    if (call == null) {
        // The call is over, and nothing else belongs in there.
        if (shrunk) {
            Box(Modifier.fillMaxSize().background(Shade.side))
            LaunchedEffect(Unit) { activity.moveTaskToBack(true) }
        }
        return
    }
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val full by call.full.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val room = call.room
    val watching = remember(call) { Watching() }
    val watched = remember(watching, tiles, full) { watching.choose(tiles, full) }
    // Not while your own screen is shared: they'd see it on there.
    val video = watched?.video?.takeIf { !sharing && !watched.undecryptable }

    // Without a picture the window keeps its shape. Android takes no narrower or wider ones than these.
    val shape = remember(call) { mutableFloatStateOf(0.75f) }
    val known = videoShape(room, video)?.coerceIn(0.45f, 2.3f)
    LaunchedEffect(known) { if (known != null) shape.floatValue = known }
    // It's their picture that shrinks, from where it is: people move about on their line. And where there'd be all of it.
    var place by remember(call) { mutableStateOf<IntRect?>(null) }
    var whole by remember(call) { mutableStateOf(Rect.Zero) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val window = LocalWindowInfo.current.containerSize
    if (!shrunk) {
        LaunchedEffect(video, lifecycle, window) {
            lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                do {
                    val picture = video?.let(Shown::place)
                    place = picture?.let { cutOut(it, shape.floatValue, window) }
                    if (picture != null) whole = covering(shape.floatValue, picture.size.toSize()).translate(picture.topLeft.toOffset())
                    delay(400)
                } while (video != null)
            }
        }
    }
    fun set(on: Boolean) = runCatching {
        val ratio = Rational((shape.floatValue * 1000).roundToInt(), 1000)
        val (sign, does) = if (microphone) R.drawable.sign_mic to "Mute" else R.drawable.sign_mic_off to "Unmute"
        fun button(sign: Int, does: String, asks: PendingIntent) = RemoteAction(Icon.createWithResource(activity, sign), does, does, asks)
        activity.setPictureInPictureParams(
            PictureInPictureParams.Builder().setAspectRatio(ratio).setSourceRectHint(place?.toAndroidRect())
                .setActions(listOf(button(sign, does, CallService.mute(activity)), button(R.drawable.sign_phone_off, "Leave", CallService.hangUp(activity))))
                .setAutoEnterEnabled(on).build(),
        )
    }
    LaunchedEffect(activity, video != null, shape.floatValue, place, microphone) { set(video != null) }
    DisposableEffect(activity, call) { onDispose { set(false) } }

    if (shrunk) {
        KeepScreenOn(video != null)
        Box(Modifier.fillMaxSize().background(if (video != null) Color.Black else Shade.side), Alignment.Center) {
            if (watched == null) return@Box
            // At first there's only as much of the picture as went in here. On the way back all of it sets out from where that was.
            val goes = remember { Animatable(if (Looks.still) 0f else 1f) }
            LaunchedEffect(Unit) { goes.animateTo(0f, tween(300)) }
            val cut = place?.toRect()
            val density = LocalDensity.current.density
            page.small = cut?.takeIf { video != null && !watched.screen }
                ?.let { listOf(watched.userId, watched.identity) to Rect(it.topLeft / density, it.size / density) }
            LifecycleEventEffect(Lifecycle.Event.ON_STOP) { page.small = null }
            val begins = Modifier.graphicsLayer {
                if (cut == null || video == null) return@graphicsLayer
                scaleX = lerp(1f, whole.width / cut.width, goes.value)
                scaleY = scaleX
                translationX = (whole.center.x - cut.center.x) / cut.width * size.width * goes.value
                translationY = (whole.center.y - cut.center.y) / cut.height * size.height * goes.value
            }
            if (room != null) TileView(tether, room, watched, Modifier.fillMaxSize().then(begins), fit = watched.screen, face = 44.dp)
            else Avatar(watched.name, 44.dp, rememberPicture(tether, watched.userId))
        }
    }
}

/**
 * What of Tether's window turns into the small one of this shape (its width
 * over its height): as much of the picture as has it, out of the middle. That
 * has to be larger than the small window, or Android shows Tether's icon
 * meanwhile: so it's a small picture with what's around it.
 */
internal fun cutOut(picture: IntRect, shape: Float, window: IntSize): IntRect {
    val (wide, high) = picture.width.toFloat() to picture.height * shape
    val least = 0.6f * minOf(window.width, window.height) * minOf(shape, 1f)
    var width = minOf(wide, high)
    if (width < least) width = maxOf(wide, high, least).coerceAtMost(minOf(window.width.toFloat(), window.height * shape))
    val size = IntSize(width.roundToInt(), (width / shape).roundToInt())
    val middle = picture.center
    return IntRect(
        IntOffset(
            (middle.x - size.width / 2).coerceIn(0, maxOf(window.width - size.width, 0)),
            (middle.y - size.height / 2).coerceIn(0, maxOf(window.height - size.height, 0)),
        ),
        size,
    )
}

/** Hide the phone's bars, while `on`. */
@Composable
internal fun HideBars(on: Boolean) {
    val activity = LocalContext.current.findActivity() ?: return
    DisposableEffect(on) {
        val bars = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
        if (on) {
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose { if (on) bars.show(WindowInsetsCompat.Type.systemBars()) }
    }
}

/** Turn the screen to suit what's shown, while `on`. */
@Composable
internal fun TurnScreen(on: Boolean, landscape: Boolean) {
    val activity = LocalContext.current.findActivity() ?: return
    DisposableEffect(on, landscape) {
        if (on) {
            activity.requestedOrientation = if (landscape) {
                ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            } else {
                ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
            }
        }
        onDispose { if (on) activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
    }
}

/** The edges of the screen, also while the phone's own bars are hidden: what goes with them doesn't jump. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun edges() = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout)

internal tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
