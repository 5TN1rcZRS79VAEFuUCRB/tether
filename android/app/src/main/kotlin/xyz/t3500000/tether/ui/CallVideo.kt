package xyz.t3500000.tether.ui

import android.app.Activity
import android.app.PictureInPictureParams
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.os.Build
import android.util.Rational
import android.view.View
import android.view.accessibility.AccessibilityManager
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.app.PictureInPictureModeChangedInfo
import androidx.core.util.Consumer
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.livekit.android.renderer.TextureViewRenderer
import io.livekit.android.room.Room
import io.livekit.android.room.track.VideoTrack
import kotlin.math.roundToInt
import livekit.org.webrtc.RendererCommon
import livekit.org.webrtc.VideoSink
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Shown
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.shapeOf
import xyz.t3500000.tether.look.Avatar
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
) {
    Box(modifier.semantics { contentDescription = tile.name }, Alignment.Center) {
        val video = tile.video
        if (video != null && !tile.undecryptable) {
            VideoView(room, video, tile.mirrored, fit, Modifier.fillMaxSize(), zoom = zoom)
        } else {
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
    zoom: () -> Float = { 1f },
) {
    var renderer by remember { mutableStateOf<TextureViewRenderer?>(null) }
    Box(modifier, contentAlignment = Alignment.Center) {
        AndroidView(
            factory = { context -> TextureViewRenderer(context).also { room.initVideoRenderer(it); renderer = it } },
            update = { view ->
                view.setMirror(mirror)
                view.setScalingType(
                    if (fit) RendererCommon.ScalingType.SCALE_ASPECT_FIT else RendererCommon.ScalingType.SCALE_ASPECT_FILL,
                )
            },
            onRelease = { it.release() },
            // Shared screens are shown whole, so the view takes the video's shape.
            modifier = if (fit && shape != null) Modifier.aspectRatio(shape) else Modifier.fillMaxSize(),
        )
    }
    val view = renderer ?: return
    val side by rememberUpdatedState { (shorterSide(view, shape, fit) * zoom()).roundToInt() }
    DisposableEffect(track, view) {
        track.addRenderer(view)
        val gone = Shown.add(track, view) { side() }
        onDispose {
            gone()
            track.removeRenderer(view)
        }
    }
    // Behind another app it isn't in sight, though still here.
    LifecycleResumeEffect(view) {
        Shown.changed()
        onPauseOrDispose {}
    }
}

/** How long the shorter side of a picture of this shape is in there, with what's cut off. */
private fun shorterSide(view: View, shape: Float?, fit: Boolean): Float {
    val (width, height) = view.width.toFloat() to view.height.toFloat()
    if (shape == null || width == 0f || height == 0f) return minOf(width, height)
    val asWide = (shape >= width / height) == fit
    return if (asWide) minOf(width, width / shape) else minOf(height * shape, height)
}

/** The video's width over its height, once that's known. */
@Composable
internal fun videoShape(room: Room?, track: VideoTrack?): Float? {
    var aspect by remember(track) { mutableStateOf(track?.let { room?.shapeOf(it) }) }
    if (track != null) {
        DisposableEffect(track) {
            val sink = VideoSink { frame ->
                val shape = frame.rotatedWidth.toFloat() / frame.rotatedHeight.coerceAtLeast(1)
                if (shape != aspect) aspect = shape
            }
            track.addRenderer(sink)
            onDispose { track.removeRenderer(sink) }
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
    return remember { context.getSystemService(AccessibilityManager::class.java)?.isTouchExplorationEnabled == true }
}

/**
 * Lets Android shrink the call into a small window when the person goes to
 * another app while `video` is there to watch. True while it's shrunk.
 */
@Composable
internal fun pictureInPicture(room: Room?, video: VideoTrack?): Boolean {
    val activity = LocalContext.current.findActivity() as? ComponentActivity ?: return false
    var shrunk by remember { mutableStateOf(activity.isInPictureInPictureMode) }
    DisposableEffect(activity) {
        val listener = Consumer<PictureInPictureModeChangedInfo> { shrunk = it.isInPictureInPictureMode }
        activity.addOnPictureInPictureModeChangedListener(listener)
        onDispose { activity.removeOnPictureInPictureModeChangedListener(listener) }
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        val shape = videoShape(room, video)
        DisposableEffect(activity, video != null, shape) {
            // Android takes no shapes narrower or wider than these.
            val ratio = Rational(((shape ?: 0.75f).coerceIn(0.45f, 2.3f) * 1000).roundToInt(), 1000)
            fun set(on: Boolean) = runCatching {
                activity.setPictureInPictureParams(PictureInPictureParams.Builder().setAspectRatio(ratio).setAutoEnterEnabled(on).build())
            }
            set(video != null)
            onDispose { set(false) }
        }
    }
    return shrunk
}

/** Hide the phone's bars and turn the screen to suit what's shown, while `on`. */
@Composable
internal fun FullScreenMode(on: Boolean, landscape: Boolean) {
    val activity = LocalContext.current.findActivity() ?: return
    // By itself: turning the screen mustn't bring the bars back.
    DisposableEffect(on) {
        val bars = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
        if (on) {
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose { if (on) bars.show(WindowInsetsCompat.Type.systemBars()) }
    }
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

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
