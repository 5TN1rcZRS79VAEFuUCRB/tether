package xyz.t3500000.tether.ui

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ScreenShare
import androidx.compose.material.icons.automirrored.filled.StopScreenShare
import androidx.compose.material.icons.automirrored.filled.VolumeDown
import androidx.compose.material.icons.automirrored.filled.VolumeMute
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.CallEnd
import androidx.compose.material.icons.filled.Headset
import androidx.compose.material.icons.filled.HeadsetOff
import androidx.compose.material.icons.filled.Cameraswitch
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.FullscreenExit
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.MicOff
import androidx.compose.material.icons.filled.PhoneInTalk
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material.icons.filled.VideocamOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilledTonalIconToggleButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.livekit.android.renderer.TextureViewRenderer
import io.livekit.android.room.Room
import io.livekit.android.room.track.VideoTrack
import kotlin.math.ceil
import kotlin.math.roundToInt
import kotlin.math.sqrt
import kotlinx.coroutines.delay
import livekit.org.webrtc.RendererCommon
import livekit.org.webrtc.VideoSink
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.Volumes

private val CallBackground = Color(0xFF101114)

/** For the tiles' pictures. */
private val LocalTether = staticCompositionLocalOf<Tether?> { null }
private val TileBackground = Color(0xFF24262C)

@Composable
fun IncomingCall(ringing: Ringing, calls: Calls, onAnswer: () -> Unit) {
    BackHandler { calls.decline() }
    Column(
        Modifier.fillMaxSize().background(CallBackground).safeDrawingPadding().padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
            Avatar(ringing.caller, 112.dp, rememberPicture(calls.tether, ringing.callerUserId.ifEmpty { null }))
            Text(ringing.caller, Modifier.padding(top = 24.dp), color = Color.White, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
            Text(
                if (ringing.video) "Incoming video call" else "Incoming call",
                Modifier.padding(top = 8.dp),
                color = Color.White.copy(alpha = 0.7f),
            )
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
            RoundButton("Decline", Icons.Default.CallEnd, Color(0xFFD93F3F)) { calls.decline() }
            RoundButton("Answer", if (ringing.video) Icons.Default.Videocam else Icons.Default.Call, Color(0xFF2E9E5B)) { onAnswer() }
        }
    }
}

@Composable
private fun RoundButton(label: String, icon: androidx.compose.ui.graphics.vector.ImageVector, color: Color, onClick: () -> Unit) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        FilledIconButton(
            onClick,
            Modifier.size(72.dp),
            colors = IconButtonDefaults.filledIconButtonColors(containerColor = color, contentColor = Color.White),
        ) { Icon(icon, label, Modifier.size(32.dp)) }
        Text(label, Modifier.padding(top = 8.dp), color = Color.White)
    }
}

@Composable
fun CallScreen(call: Call, calls: Calls, onHide: () -> Unit) {
    CompositionLocalProvider(LocalTether provides calls.tether) { CallContent(call, calls, onHide) }
}

/** Keep the screen on while this is shown: someone's video or screen
 * being watched doesn't count as using the phone. */
@Composable
private fun KeepScreenOn(on: Boolean) {
    val view = LocalView.current
    DisposableEffect(view, on) {
        view.keepScreenOn = on
        onDispose { view.keepScreenOn = false }
    }
}

@Composable
private fun CallContent(call: Call, calls: Calls, onHide: () -> Unit) {
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val status by call.status.collectAsStateWithLifecycle()
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val deafened by Volumes.deafened.collectAsStateWithLifecycle()
    val camera by call.camera.collectAsStateWithLifecycle()
    val speaker by call.speaker.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val twoCameras = remember {
        listOf(PackageManager.FEATURE_CAMERA, PackageManager.FEATURE_CAMERA_FRONT).all(context.packageManager::hasSystemFeature)
    }
    // Android asks the person first (and lets them pick one app or the whole screen).
    val askToShare = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val permission = result.data
        if (result.resultCode == Activity.RESULT_OK && permission != null) calls.startScreenShare(permission)
    }
    var controls by rememberSaveable { mutableStateOf(true) }
    val room = call.room
    val screen = tiles.firstOrNull { it.screen && !it.local }
    // Watching a shared screen (or someone's camera) on the whole phone,
    // turned to suit it.
    var fullKey by rememberSaveable { mutableStateOf<String?>(null) }
    val full = tiles.firstOrNull { it.key == fullKey }
    val fullScreen = full != null
    val fullShape = videoShape(full?.video)
    // Whoever was on the whole display left, or stopped sharing.
    LaunchedEffect(fullKey != null && full == null) { if (fullKey != null && full == null) fullKey = null }
    FullScreenMode(fullScreen, landscape = (fullShape ?: if (full?.screen != false) 1.6f else 0.75f) >= 1f)
    BackHandler(fullScreen) { fullKey = null }
    // Back goes to the chat; the call carries on.
    BackHandler(!fullScreen) { onHide() }
    KeepScreenOn(tiles.any { !it.local && it.video != null })
    // In full screen the buttons get out of the way after a moment.
    LaunchedEffect(fullScreen, controls) {
        if (fullScreen && controls) {
            delay(3000)
            controls = false
        }
    }

    if (full != null && room != null) {
        SharedScreen(
            room, full, Modifier.fillMaxSize().background(Color.Black),
            fullScreen = true,
            showButtons = controls,
            onTap = { controls = !controls },
            onFullScreen = { fullKey = null },
        )
        return
    }
    val showFull = { tile: Tile -> fullKey = tile.key; controls = true }

    Box(Modifier.fillMaxSize().background(CallBackground)) {
        Column(Modifier.fillMaxSize().safeDrawingPadding()) {
            if (controls) {
                Box(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp)) {
                    IconButton(onHide, Modifier.align(Alignment.CenterStart)) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back to Chat", tint = Color.White)
                    }
                    Column(
                        Modifier.align(Alignment.Center).padding(horizontal = 56.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(call.title, color = Color.White, style = MaterialTheme.typography.titleLarge, maxLines = 1)
                        status?.let { Text(it, color = Color.White.copy(alpha = 0.7f)) }
                    }
                    if (camera && twoCameras) {
                        IconButton({ calls.switchCamera() }, Modifier.align(Alignment.CenterEnd)) {
                            Icon(Icons.Default.Cameraswitch, "Switch Camera", tint = Color.White)
                        }
                    }
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                if (room != null && screen != null) {
                    // Someone's sharing their screen: it gets the room.
                    Column(Modifier.fillMaxSize()) {
                        SharedScreen(
                            room, screen, Modifier.weight(1f).fillMaxWidth().padding(horizontal = 8.dp),
                            fullScreen = false,
                            showButtons = controls,
                            onTap = { controls = !controls },
                            onFullScreen = { showFull(screen) },
                        )
                        if (controls) {
                            LazyRow(
                                Modifier.fillMaxWidth().height(120.dp).padding(8.dp),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                items(tiles.filter { it.key != screen.key }, key = { it.key }) { tile ->
                                    Box(Modifier.width(160.dp).fillMaxSize()) {
                                        TileView(room, tile, Modifier.fillMaxSize())
                                        // Someone's camera can have the whole display too.
                                        if (!tile.local) FullScreenButton(tile, Modifier.align(Alignment.TopEnd)) { showFull(tile) }
                                    }
                                }
                            }
                        }
                    }
                } else if (room != null) {
                    val me = tiles.firstOrNull { it.local }
                    val others = tiles.filter { !it.local }
                    if (me != null && others.size == 1) {
                        // Just the two of you: them on the whole screen, shown
                        // whole, and you in a small window in the corner.
                        TileView(room, others[0], Modifier.fillMaxSize().padding(8.dp), fit = true)
                        if (others[0].video != null) {
                            FullScreenButton(others[0], Modifier.align(Alignment.BottomEnd).padding(12.dp)) { showFull(others[0]) }
                        }
                        TileView(
                            room,
                            me,
                            Modifier.align(Alignment.TopEnd).padding(20.dp).width(108.dp).height(160.dp),
                            small = true,
                        )
                    } else {
                        Grid(room, tiles, showFull)
                    }
                }
            }
            if (controls) {
                Row(
                    Modifier.fillMaxWidth().padding(vertical = 24.dp),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Toggle(microphone, if (microphone) "Mute" else "Unmute", if (microphone) Icons.Default.Mic else Icons.Default.MicOff) {
                        calls.setMicrophone(!microphone)
                    }
                    Toggle(!deafened, if (deafened) "Undeafen" else "Deafen", if (deafened) Icons.Default.HeadsetOff else Icons.Default.Headset) {
                        calls.setDeafened(!deafened)
                    }
                    Toggle(camera, if (camera) "Turn Camera Off" else "Turn Camera On", if (camera) Icons.Default.Videocam else Icons.Default.VideocamOff) {
                        calls.setCamera(!camera)
                    }
                    Toggle(
                        sharing,
                        if (sharing) "Stop Sharing Your Screen" else "Share Your Screen",
                        if (sharing) Icons.AutoMirrored.Filled.StopScreenShare else Icons.AutoMirrored.Filled.ScreenShare,
                    ) {
                        if (sharing) {
                            calls.stopScreenShare()
                        } else {
                            val projection = context.getSystemService(MediaProjectionManager::class.java)
                            askToShare.launch(projection.createScreenCaptureIntent())
                        }
                    }
                    Toggle(speaker, if (speaker) "Use Earpiece" else "Use Speaker", if (speaker) Icons.AutoMirrored.Filled.VolumeUp else Icons.Default.PhoneInTalk) {
                        calls.setSpeaker(!speaker)
                    }
                    FilledIconButton(
                        { calls.hangUp() },
                        Modifier.size(64.dp),
                        colors = IconButtonDefaults.filledIconButtonColors(containerColor = Color(0xFFD93F3F), contentColor = Color.White),
                    ) { Icon(Icons.Default.CallEnd, "Hang Up", Modifier.size(30.dp)) }
                }
            }
        }
    }
}

@Composable
private fun Toggle(on: Boolean, label: String, icon: androidx.compose.ui.graphics.vector.ImageVector, onClick: () -> Unit) {
    FilledTonalIconToggleButton(on, { onClick() }, Modifier.size(56.dp)) { Icon(icon, label) }
}

@Composable
private fun BoxScope.Grid(room: Room, tiles: List<Tile>, onFullScreen: (Tile) -> Unit) {
    val columns = ceil(sqrt(tiles.size.toDouble())).toInt().coerceAtLeast(1)
    val rows = tiles.chunked(columns)
    Column(Modifier.fillMaxSize().padding(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        rows.forEach { row ->
            Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { tile ->
                    Box(Modifier.weight(1f).fillMaxSize()) {
                        TileView(room, tile, Modifier.fillMaxSize())
                        if (!tile.local && tile.video != null) {
                            FullScreenButton(tile, Modifier.align(Alignment.TopEnd)) { onFullScreen(tile) }
                        }
                    }
                }
                repeat(columns - row.size) { Box(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun TileView(room: Room, tile: Tile, modifier: Modifier, fit: Boolean = tile.screen, small: Boolean = false) {
    // Identities are "<user>:<device>".
    val picture = LocalTether.current?.let { rememberPicture(it, tile.key.substringBefore(':')) }
    Surface(modifier.semantics { contentDescription = tile.name }, color = TileBackground, shape = RoundedCornerShape(12.dp)) {
        Box(Modifier.fillMaxSize().clip(RoundedCornerShape(12.dp))) {
            val video = tile.video
            if (video != null && !tile.undecryptable) {
                VideoView(room, video, mirror = tile.mirrored, fit = fit, Modifier.fillMaxSize())
            } else {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Avatar(tile.name, if (small) 40.dp else 64.dp, picture)
                }
            }
            Row(
                Modifier.align(Alignment.BottomStart).padding(8.dp)
                    .background(Color.Black.copy(alpha = 0.5f), RoundedCornerShape(6.dp))
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (tile.muted && !tile.screen) Icon(Icons.Default.MicOff, "Muted", Modifier.size(14.dp), tint = Color.White)
                Text(tile.name, Modifier.padding(start = 4.dp), color = Color.White, style = MaterialTheme.typography.labelMedium)
                if (tile.trouble != null && !small) {
                    Text(tile.trouble, Modifier.padding(start = 6.dp), color = Color(0xFFF5C451), style = MaterialTheme.typography.labelMedium)
                }
            }
            if (!small) VolumeButton(room, tile, Modifier.align(Alignment.TopStart).padding(4.dp))
            if (tile.undecryptable) {
                Text(
                    "Can't decrypt",
                    Modifier.align(Alignment.TopCenter).padding(8.dp)
                        .background(Color(0xFFD93F3F), RoundedCornerShape(6.dp)).padding(horizontal = 6.dp, vertical = 2.dp),
                    color = Color.White,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
    }
}

/**
 * How loud someone's voice plays, on their tile; on their shared screen's
 * tile, how loud its sound plays (only when it has its own).
 */
@Composable
private fun VolumeButton(room: Room, tile: Tile, modifier: Modifier) {
    if (tile.local || (tile.screen && !tile.sound)) return
    val identity = tile.key.removeSuffix("/screen")
    val levels by Volumes.levels.collectAsStateWithLifecycle()
    val level = Volumes.get(levels, identity, tile.screen)
    var open by rememberSaveable { mutableStateOf(false) }
    val title = if (tile.screen) "Stream Volume" else "Volume"
    FilledTonalIconButton(
        { open = true },
        modifier.size(36.dp),
        colors = IconButtonDefaults.filledTonalIconButtonColors(
            containerColor = Color.Black.copy(alpha = 0.55f),
            contentColor = Color.White,
        ),
    ) {
        Icon(
            when {
                level <= 0f -> Icons.AutoMirrored.Filled.VolumeOff
                level < 0.5f -> Icons.AutoMirrored.Filled.VolumeMute
                level <= Volumes.NORMAL -> Icons.AutoMirrored.Filled.VolumeDown
                else -> Icons.AutoMirrored.Filled.VolumeUp
            },
            "$title for ${tile.name}",
            Modifier.size(20.dp),
        )
    }
    if (open) {
        AlertDialog(
            onDismissRequest = { open = false },
            title = { Text(title) },
            text = {
                Column {
                    Text(tile.name, style = MaterialTheme.typography.bodyMedium)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Slider(
                            value = level,
                            onValueChange = { Volumes.set(room, identity, tile.screen, (it * 20).roundToInt() / 20f) },
                            valueRange = 0f..Volumes.LOUDEST,
                            modifier = Modifier.weight(1f).semantics { contentDescription = title },
                        )
                        Text(
                            "${(level * 100).roundToInt()}%",
                            Modifier.width(56.dp),
                            textAlign = TextAlign.End,
                            style = MaterialTheme.typography.labelLarge,
                        )
                    }
                }
            },
            confirmButton = { TextButton({ open = false }) { Text("Done") } },
            dismissButton = { TextButton({ Volumes.set(room, identity, tile.screen, Volumes.NORMAL) }) { Text("Reset") } },
        )
    }
}

/**
 * Someone's shared screen: pinch (or double-tap) to zoom in on part of it,
 * drag to look around, tap to show or hide the buttons.
 */
/** Puts someone's camera on the whole display. */
@Composable
private fun FullScreenButton(tile: Tile, modifier: Modifier, onClick: () -> Unit) {
    FilledTonalIconButton(
        onClick,
        modifier.padding(4.dp).size(40.dp),
        colors = IconButtonDefaults.filledTonalIconButtonColors(
            containerColor = Color.Black.copy(alpha = 0.55f),
            contentColor = Color.White,
        ),
    ) { Icon(Icons.Default.Fullscreen, if (tile.screen) "Full Screen" else "Full Screen for ${tile.name}") }
}

@Composable
private fun SharedScreen(
    room: Room,
    tile: Tile,
    modifier: Modifier,
    fullScreen: Boolean,
    showButtons: Boolean,
    onTap: () -> Unit,
    onFullScreen: () -> Unit,
) {
    val shape = if (fullScreen) RectangleShape else RoundedCornerShape(12.dp)
    Box(modifier.clip(shape).background(if (fullScreen) Color.Black else TileBackground).semantics { contentDescription = tile.name }) {
        val video = tile.video
        Zoomable(tile.key, onTap, Modifier.fillMaxSize()) {
            if (video != null && !tile.undecryptable) {
                VideoView(room, video, mirror = false, fit = true, Modifier.fillMaxSize())
            } else {
                Avatar(tile.name, 64.dp)
            }
        }
        if (showButtons) {
            Text(
                tile.name,
                Modifier.align(Alignment.BottomStart).padding(8.dp)
                    .background(Color.Black.copy(alpha = 0.5f), RoundedCornerShape(6.dp))
                    .padding(horizontal = 8.dp, vertical = 2.dp),
                color = Color.White,
                style = MaterialTheme.typography.labelMedium,
            )
            VolumeButton(room, tile, Modifier.align(Alignment.TopStart).safeDrawingPadding().padding(8.dp))
            FilledTonalIconButton(
                onFullScreen,
                Modifier.align(Alignment.TopEnd).safeDrawingPadding().padding(8.dp),
                colors = IconButtonDefaults.filledTonalIconButtonColors(
                    containerColor = Color.Black.copy(alpha = 0.55f),
                    contentColor = Color.White,
                ),
            ) {
                Icon(
                    if (fullScreen) Icons.Default.FullscreenExit else Icons.Default.Fullscreen,
                    if (fullScreen) "Exit Full Screen" else "Full Screen",
                )
            }
        }
        if (tile.undecryptable) {
            Text(
                "Can't decrypt",
                Modifier.align(Alignment.TopCenter).padding(8.dp)
                    .background(Color(0xFFD93F3F), RoundedCornerShape(6.dp)).padding(horizontal = 6.dp, vertical = 2.dp),
                color = Color.White,
                style = MaterialTheme.typography.labelMedium,
            )
        }
    }
}

/** Zooming and panning what's inside, kept within its edges; `key` starts it over. */
@Composable
private fun Zoomable(key: Any, onTap: () -> Unit, modifier: Modifier, content: @Composable () -> Unit) {
    var scale by remember(key) { mutableFloatStateOf(1f) }
    var offset by remember(key) { mutableStateOf(Offset.Zero) }
    var size by remember { mutableStateOf(IntSize.Zero) }
    fun within(offset: Offset, scale: Float): Offset {
        val x = size.width * (scale - 1) / 2
        val y = size.height * (scale - 1) / 2
        return Offset(offset.x.coerceIn(-x, x), offset.y.coerceIn(-y, y))
    }
    // Zoom to `next`, keeping the point under `at` (from the middle) where it is.
    fun zoom(next: Float, at: Offset, pan: Offset = Offset.Zero) {
        val clamped = next.coerceIn(1f, 8f)
        offset = within(at + pan - (at - offset) * (clamped / scale), clamped)
        scale = clamped
    }
    Box(
        modifier
            .clipToBounds()
            .onSizeChanged { size = it }
            .pointerInput(key) {
                detectTapGestures(
                    onTap = { onTap() },
                    onDoubleTap = { point ->
                        val middle = Offset(size.width / 2f, size.height / 2f)
                        if (scale > 1f) zoom(1f, point - middle) else zoom(2.5f, point - middle)
                    },
                )
            }
            .pointerInput(key) {
                detectTransformGestures { centroid, pan, gestureZoom, _ ->
                    val middle = Offset(size.width / 2f, size.height / 2f)
                    zoom(scale * gestureZoom, centroid - middle, pan)
                }
            }
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
                translationX = offset.x
                translationY = offset.y
            },
        contentAlignment = Alignment.Center,
    ) { content() }
}

/** The video's width over its height, once a frame has arrived. */
@Composable
private fun videoShape(track: VideoTrack?): Float? {
    var aspect by remember(track) { mutableStateOf<Float?>(null) }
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

/** Hide the phone's bars and turn the screen to suit what's shown, while `on`. */
@Composable
private fun FullScreenMode(on: Boolean, landscape: Boolean) {
    val activity = LocalContext.current.findActivity() ?: return
    DisposableEffect(on, landscape) {
        val bars = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
        if (on) {
            activity.requestedOrientation = if (landscape) {
                ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            } else {
                ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
            }
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose {
            if (on) {
                activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                bars.show(WindowInsetsCompat.Type.systemBars())
            }
        }
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

@Composable
private fun VideoView(room: Room, track: VideoTrack, mirror: Boolean, fit: Boolean, modifier: Modifier) {
    var renderer by remember { mutableStateOf<TextureViewRenderer?>(null) }
    // Shared screens are shown whole, so the view takes the video's shape.
    val shape = if (fit) videoShape(track) else null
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
        modifier = if (fit && shape != null) Modifier.aspectRatio(shape) else Modifier.fillMaxSize(),
    )
    }
    val view = renderer
    if (view != null) {
        DisposableEffect(track, view) {
            track.addRenderer(view)
            onDispose { track.removeRenderer(view) }
        }
    }
}
