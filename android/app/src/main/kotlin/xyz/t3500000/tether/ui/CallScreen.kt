package xyz.t3500000.tether.ui

import android.app.Activity
import android.app.PictureInPictureParams
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.SystemClock
import android.util.Rational
import android.view.View
import android.view.accessibility.AccessibilityManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateOffsetAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ScreenShare
import androidx.compose.material.icons.automirrored.filled.StopScreenShare
import androidx.compose.material.icons.automirrored.filled.VolumeDown
import androidx.compose.material.icons.automirrored.filled.VolumeMute
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.BluetoothAudio
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.CallEnd
import androidx.compose.material.icons.filled.Cameraswitch
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.FullscreenExit
import androidx.compose.material.icons.filled.Headset
import androidx.compose.material.icons.filled.HeadsetMic
import androidx.compose.material.icons.filled.HeadsetOff
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.MicOff
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.PhoneInTalk
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material.icons.filled.VideocamOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.app.PictureInPictureModeChangedInfo
import androidx.core.util.Consumer
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.twilio.audioswitch.AudioDevice
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.livekit.android.renderer.TextureViewRenderer
import io.livekit.android.room.Room
import io.livekit.android.room.track.VideoTrack
import kotlin.math.ceil
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import livekit.org.webrtc.RendererCommon
import livekit.org.webrtc.VideoSink
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.calls.Shown
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.Volumes
import xyz.t3500000.tether.calls.clock
import xyz.t3500000.tether.calls.isHeadset
import xyz.t3500000.tether.calls.shapeOf

private val CallBackground = Color(0xFF101114)
private val CallGradient = Brush.verticalGradient(listOf(Color(0xFF1D2B45), CallBackground, CallBackground))
private val Speaking = Color(0xFF33D17A)
private val HangUpRed = Color(0xFFD93F3F)
/** Nobody hears you, or you hear nobody: not to be missed. */
private val Off = Color(0xFFF66151)
/** Room for the title above, and for the buttons below. */
private val HeaderHeight = 72.dp
private val ControlsHeight = 116.dp
private val NoteHeight = 40.dp
/** Behind white text over a picture, which may be white too. */
private val Shade = arrayOf(0f to Color.Black.copy(alpha = 0.7f), 0.7f to Color.Black.copy(alpha = 0.55f), 1f to Color.Transparent)

/** For the tiles' pictures. */
private val LocalTether = staticCompositionLocalOf<Tether?> { null }
private val TileBackground = Color(0xFF24262C)

/** Calls are dark whatever the phone is, as pictures look best. */
@Composable
private fun CallTheme(content: @Composable () -> Unit) {
    LightSigns()
    TetherTheme(dark = true) {
        // A tap beside the buttons isn't one on the chat underneath.
        Box(Modifier.fillMaxSize().pointerInput(Unit) {}) { content() }
    }
}

/** `onAnswer` with whether to turn the camera on. */
@Composable
fun IncomingCall(ringing: Ringing, calls: Calls, onAnswer: (Boolean) -> Unit) = CallTheme {
    BackHandler { calls.decline() }
    val caller: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier, verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
            val picture = rememberPicture(calls.tether, ringing.callerUserId.ifEmpty { null })
            Pulsing { Avatar(ringing.caller, if (sideways()) 96.dp else 128.dp, picture) }
            Name(ringing.caller, if (ringing.video) "Incoming video call" else "Incoming call", Modifier.padding(top = if (sideways()) 24.dp else 32.dp))
        }
    }
    val buttons: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
            if (ringing.video) {
                TextButton({ onAnswer(false) }, Modifier.padding(bottom = 24.dp)) { Text("Answer Without Camera", color = Color.White) }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                RoundButton("Decline", Icons.Default.CallEnd, HangUpRed) { calls.decline() }
                RoundButton("Answer", if (ringing.video) Icons.Default.Videocam else Icons.Default.Call, Color(0xFF2E9E5B)) { onAnswer(ringing.video) }
            }
        }
    }
    val whole = Modifier.fillMaxSize().background(CallGradient).safeDrawingPadding()
    if (sideways()) {
        Row(whole.padding(horizontal = 32.dp), verticalAlignment = Alignment.CenterVertically) {
            caller(Modifier.weight(1f))
            buttons(Modifier.weight(1f))
        }
    } else {
        Column(whole.padding(32.dp)) {
            caller(Modifier.weight(1f).fillMaxWidth())
            buttons(Modifier.fillMaxWidth())
        }
    }
}

/** A phone held sideways, or half a display: too low for a picture above a name above the buttons. */
@Composable
private fun sideways(): Boolean = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() } < 480.dp

/** Someone's name, and how it's going. */
@Composable
private fun Name(name: String, detail: String?, modifier: Modifier, align: TextAlign = TextAlign.Center) {
    Column(modifier, horizontalAlignment = if (align == TextAlign.Center) Alignment.CenterHorizontally else Alignment.Start) {
        Text(
            name, color = Color.White, style = MaterialTheme.typography.headlineMedium, textAlign = align,
            maxLines = if (sideways()) 1 else 3, overflow = TextOverflow.Ellipsis,
        )
        if (detail != null) Text(detail, Modifier.padding(top = 8.dp), color = Color.White.copy(alpha = 0.7f), textAlign = align)
    }
}

/** The one person (or group) there is to look at: a picture and a name, side by side where it's low. */
@Composable
private fun Portrait(name: String, detail: String?, modifier: Modifier, picture: @Composable (Dp) -> Unit) {
    if (sideways()) {
        Row(modifier.padding(horizontal = 32.dp), verticalAlignment = Alignment.CenterVertically) {
            picture(88.dp)
            Name(name, detail, Modifier.padding(start = 28.dp).weight(1f, fill = false), TextAlign.Start)
        }
    } else {
        Column(modifier.padding(horizontal = 32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            picture(136.dp)
            Name(name, detail, Modifier.padding(top = 28.dp))
        }
    }
}

/** Rings going out from what's inside: it's ringing. */
@Composable
private fun Pulsing(content: @Composable () -> Unit) {
    val part by rememberInfiniteTransition(label = "ringing").animateFloat(
        0f, 1f, infiniteRepeatable(tween(2000, easing = LinearEasing)), label = "ringing",
    )
    Box(
        Modifier.drawBehind {
            for (ring in listOf(part, (part + 0.5f) % 1f)) {
                drawCircle(Speaking.copy(alpha = 0.35f * (1 - ring)), size.minDimension / 2 * (1 + 0.55f * ring))
            }
        },
    ) { content() }
}

/** How long the call has been going, counting along; `null` until someone is there. */
@Composable
fun callClock(call: Call): String? {
    val since by call.since.collectAsStateWithLifecycle()
    val start = since ?: return null
    val now by produceState(SystemClock.elapsedRealtime(), start) {
        while (true) {
            value = SystemClock.elapsedRealtime()
            delay(1000 - (value - start) % 1000)
        }
    }
    return clock((now - start).coerceAtLeast(0))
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
    CallTheme { CompositionLocalProvider(LocalTether provides calls.tether) { CallContent(call, calls, onHide) } }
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
    val everything by call.tiles.collectAsStateWithLifecycle()
    // Your own screen is what you're looking at already.
    val tiles = everything.filter { !it.local || !it.screen }
    val status by call.status.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    var controls by rememberSaveable { mutableStateOf(true) }
    var more by rememberSaveable { mutableStateOf(false) }
    var choosingOutput by rememberSaveable { mutableStateOf(false) }
    // In a call of two with both cameras on: you large, them in the corner.
    var swapped by rememberSaveable { mutableStateOf(false) }
    // The corner of the small picture. Kept here, as it comes and goes.
    val right = rememberSaveable { mutableStateOf(true) }
    val low = rememberSaveable { mutableStateOf(false) }
    val room = call.room
    val others = tiles.filter { !it.local }
    val screen = others.firstOrNull { it.screen }
    val me = tiles.firstOrNull { it.local && !it.screen }
    // Watching a shared screen (or someone's camera) on the whole phone,
    // turned to suit it.
    var fullKey by rememberSaveable { mutableStateOf<String?>(null) }
    val full = tiles.firstOrNull { it.key == fullKey }
    val fullScreen = full != null
    val fullShape = videoShape(room, full?.video)
    // Leaving for another app shrinks what's being watched into a corner of the display.
    val watched = full ?: screen ?: others.firstOrNull { it.video != null && it.speaking } ?: others.firstOrNull { it.video != null }
    val shrunk = pictureInPicture(room, watched?.takeIf { !sharing }?.video)
    // Whoever was on the whole display left, or stopped sharing.
    LaunchedEffect(fullKey != null && full == null) { if (fullKey != null && full == null) fullKey = null }
    FullScreenMode(fullScreen && !shrunk, landscape = (fullShape ?: if (full?.screen != false) 1.6f else 0.75f) >= 1f)
    DisposableEffect(call, fullScreen && !shrunk) {
        calls.setFullScreen(call, fullScreen && !shrunk)
        onDispose { calls.setFullScreen(call, false) }
    }
    BackHandler(fullScreen) { fullKey = null }
    // Back goes to the chat; the call carries on.
    BackHandler(!fullScreen) { onHide() }
    KeepScreenOn(tiles.any { !it.local && it.video != null })
    val duo = others.singleOrNull()
    val duoVideo = duo?.video != null
    // With a picture to look at, the buttons get out of the way after a
    // moment; not for someone who has them read out.
    val hideable = (fullScreen || duoVideo) && !more && !choosingOutput && !readAloud()
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val camera by call.camera.collectAsStateWithLifecycle()
    val speaker by call.speaker.collectAsStateWithLifecycle()
    // Using one of them starts the moment over.
    LaunchedEffect(hideable, controls, microphone, camera, speaker) {
        if (hideable && controls) {
            delay(if (fullScreen) 3000 else 5000)
            controls = false
        }
    }
    val shown = controls || !hideable

    if (shrunk) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            if (room != null && watched != null) TileView(room, watched, Modifier.fillMaxSize(), fit = watched.screen, bare = true)
        }
        return
    }
    if (full != null && room != null) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            SharedScreen(
                room, full, Modifier.fillMaxSize(),
                fullScreen = true,
                showButtons = shown,
                onTap = { controls = !controls },
                onFullScreen = { fullKey = null },
            )
            AnimatedVisibility(shown, Modifier.align(Alignment.BottomCenter), enter = fadeIn(), exit = fadeOut()) {
                Controls(call, calls, labels = false, shade = true, onOutputs = { choosingOutput = true }, onMore = { more = true })
            }
        }
        if (more) MoreSheet(call, calls, others) { more = false }
        if (choosingOutput) OutputSheet(call, calls) { choosingOutput = false }
        return
    }
    val showFull = { tile: Tile -> fullKey = tile.key; controls = true }

    // Grows with the notes under the title.
    var headerHeight by remember { mutableStateOf(HeaderHeight) }
    val density = LocalDensity.current
    Box(Modifier.fillMaxSize().background(CallGradient)) {
        // Clear of the title and the buttons, where the whole display leaves no room for both.
        val between = if (sideways()) Modifier.safeDrawingPadding().padding(top = headerHeight, bottom = ControlsHeight) else Modifier
        when {
            duo == null && others.isEmpty() -> Alone(call, status, between.align(Alignment.Center))
            duo != null && !duo.screen -> {
                val large = if (swapped && duoVideo && me?.video != null) me else duo
                if (large.video != null && room != null) {
                    TileView(
                        room, large,
                        Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { controls = !controls } },
                        fit = true, bare = true,
                    )
                } else {
                    OnePerson(duo, between.align(Alignment.Center))
                }
            }
            room != null -> Column(
                Modifier.fillMaxSize().safeDrawingPadding().padding(top = headerHeight, bottom = ControlsHeight).padding(horizontal = 8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (screen != null) {
                    // Someone's sharing their screen: it gets the room.
                    SharedScreen(
                        room, screen, Modifier.weight(1f).fillMaxWidth(),
                        fullScreen = false,
                        showButtons = true,
                        onTap = {},
                        onFullScreen = { showFull(screen) },
                    )
                    LazyRow(Modifier.fillMaxWidth().height(104.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(tiles.filter { it.key != screen.key }, key = { it.key }) { tile ->
                            Box(Modifier.width(140.dp).fillMaxSize()) {
                                TileView(room, tile, Modifier.fillMaxSize())
                                // Someone's camera can have the whole display too.
                                if (!tile.local && tile.video != null) {
                                    FullScreenButton(tile, Modifier.align(Alignment.TopEnd)) { showFull(tile) }
                                }
                            }
                        }
                    }
                } else {
                    Grid(room, tiles, showFull)
                }
            }
        }
        // You, in a corner, once there's a picture of you.
        val alone = others.isEmpty()
        val small = if (swapped && duoVideo && me?.video != null) duo else me
        if (room != null && small?.video != null && (alone || (duo != null && !duo.screen))) {
            Floating(
                right, low,
                top = if (shown) headerHeight else 0.dp,
                bottom = if (shown) ControlsHeight else 0.dp,
                label = if (duoVideo) "Swap Pictures" else null,
                onTap = { swapped = !swapped },
            ) { TileView(room, small, Modifier.fillMaxSize(), small = true) }
        }
        AnimatedVisibility(shown, Modifier.align(Alignment.TopCenter), enter = fadeIn(), exit = fadeOut()) {
            Header(call, calls, status.takeIf { others.isNotEmpty() }, duo, shade = duoVideo, onHeight = { headerHeight = with(density) { it.toDp() } }, onHide)
        }
        AnimatedVisibility(shown, Modifier.align(Alignment.BottomCenter), enter = fadeIn(), exit = fadeOut()) {
            Controls(call, calls, labels = true, shade = duoVideo, onOutputs = { choosingOutput = true }, onMore = { more = true })
        }
    }
    if (more) MoreSheet(call, calls, others) { more = false }
    if (choosingOutput) OutputSheet(call, calls) { choosingOutput = false }
}

/** Nobody else is there yet: who's being called, and how that's going. */
@Composable
private fun Alone(call: Call, status: String?, modifier: Modifier) {
    val tether = LocalTether.current
    val picture = tether?.let { rememberPicture(it, remember(call) { it.calls.pictureId(call) }) }
    Portrait(call.title, status ?: "", modifier) { size -> Pulsing { Avatar(call.title, size, picture) } }
}

/** The other person, without a picture from their camera. */
@Composable
private fun OnePerson(tile: Tile, modifier: Modifier) {
    val picture = LocalTether.current?.let { rememberPicture(it, tile.key.substringBefore(':')) }
    val ring by animateColorAsState(if (tile.speaking) Speaking else Color.Transparent, label = "speaking")
    Portrait(tile.name, null, modifier) { size ->
        Box(Modifier.border(4.dp, ring, CircleShape).padding(10.dp)) { Avatar(tile.name, size, picture) }
    }
}

@Composable
private fun Header(call: Call, calls: Calls, status: String?, duo: Tile?, shade: Boolean, onHeight: (Int) -> Unit, onHide: () -> Unit) {
    val camera by call.camera.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val deafened by Volumes.deafened.collectAsStateWithLifecycle()
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val silenced by call.silenced.collectAsStateWithLifecycle()
    val tooSlow by call.tooSlow.collectAsStateWithLifecycle()
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val twoCameras = remember {
        listOf(PackageManager.FEATURE_CAMERA, PackageManager.FEATURE_CAMERA_FRONT).all(context.packageManager::hasSystemFeature)
    }
    Column(
        Modifier.fillMaxWidth()
            .background(if (shade) Brush.verticalGradient(*Shade) else SolidColor(Color.Transparent))
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .padding(bottom = if (shade) 32.dp else 0.dp)
            .onSizeChanged { onHeight(it.height) }
            .padding(bottom = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box(Modifier.fillMaxWidth().heightIn(min = HeaderHeight).padding(horizontal = 8.dp)) {
            IconButton(onHide, Modifier.align(Alignment.CenterStart)) {
                Icon(Icons.Default.KeyboardArrowDown, "Back to Chat", Modifier.size(32.dp), tint = Color.White)
            }
            Column(
                Modifier.align(Alignment.Center).padding(horizontal = 56.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(call.title, color = Color.White, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Default.Lock, "End-to-end encrypted", Modifier.size(12.dp), tint = Color.White.copy(alpha = 0.7f))
                    val people = tiles.count { !it.screen }.takeIf { it > 2 }?.let { "$it people" }
                    Text(
                        listOfNotNull(callClock(call), people).joinToString(" · ").ifEmpty { "Encrypted" },
                        Modifier.padding(start = 4.dp),
                        color = Color.White.copy(alpha = 0.7f),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
            if (camera && twoCameras) {
                IconButton({ calls.switchCamera() }, Modifier.align(Alignment.CenterEnd)) {
                    Icon(Icons.Default.Cameraswitch, "Switch Camera", tint = Color.White)
                }
            }
        }
        // What's worth knowing right now.
        status?.let { Note(it, Color(0xFFF5C451)) }
        if (microphone && silenced) Note("Your microphone is switched off, or another app uses it", Off)
        when {
            status != null -> {}
            tooSlow -> Note("Your connection is too slow for video right now", Color(0xFFF5C451))
            tiles.any { it.local && it.trouble != null } -> Note("Your connection is weak", Color(0xFFF5C451))
        }
        if (duo?.undecryptable == true) Note("Can't decrypt ${duo.name}", Off)
        duo?.trouble?.let { Note("${duo.name}: $it", Color(0xFFF5C451)) }
        if (duo?.muted == true) Note("${duo.name} is muted", Color.White)
        if (sharing) Note("You're sharing your screen", Color.White, "Stop") { calls.stopScreenShare() }
        if (deafened) Note("You can't hear anyone", Off, "Undeafen") { calls.setDeafened(false) }
    }
}

@Composable
private fun Note(text: String, color: Color, action: String? = null, onAction: () -> Unit = {}) {
    Surface(color = Color(0xF0343842), shape = CircleShape) {
        Row(Modifier.heightIn(min = NoteHeight).padding(horizontal = 14.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(text, Modifier.weight(1f, fill = false), color = color, style = MaterialTheme.typography.labelLarge)
            if (action != null) TextButton(onAction) { Text(action) }
        }
    }
}

@Composable
private fun Controls(call: Call, calls: Calls, labels: Boolean, shade: Boolean, onOutputs: () -> Unit, onMore: () -> Unit) {
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val camera by call.camera.collectAsStateWithLifecycle()
    val speaker by call.speaker.collectAsStateWithLifecycle()
    val outputs by call.outputs.collectAsStateWithLifecycle()
    val output by call.output.collectAsStateWithLifecycle()
    Box(
        Modifier.fillMaxWidth()
            .background(if (shade) Brush.verticalGradient(*Shade.map { (at, color) -> 1 - at to color }.reversed().toTypedArray()) else SolidColor(Color.Transparent))
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
            .padding(top = if (shade) 32.dp else 0.dp),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier.widthIn(max = 480.dp).fillMaxWidth().padding(horizontal = 12.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.SpaceEvenly,
        ) {
            Control(
                if (microphone) "Mute" else "Unmute", if (microphone) Icons.Default.Mic else Icons.Default.MicOff,
                if (microphone) null else Off, labels,
            ) { calls.setMicrophone(!microphone) }
            Control(
                "Camera", if (camera) Icons.Default.Videocam else Icons.Default.VideocamOff, if (camera) Color.White else null, labels,
                description = if (camera) "Turn Camera Off" else "Turn Camera On",
            ) { calls.setCamera(!camera) }
            val now = output
            if (now != null && outputs.any { it.isHeadset }) {
                Control(
                    "Sound", iconOf(now), if (now is AudioDevice.Speakerphone) Color.White else null, labels,
                    description = "Sound on: ${nameOf(now)}", onClick = onOutputs,
                )
            } else if (outputs.size != 1) { // A tablet has nothing but its speakers.
                Control(
                    "Speaker", if (speaker) Icons.AutoMirrored.Filled.VolumeUp else Icons.Default.PhoneInTalk, if (speaker) Color.White else null, labels,
                    description = if (speaker) "Use Earpiece" else "Use Speaker",
                ) { calls.setSpeaker(!speaker) }
            }
            Control("More", Icons.Default.MoreHoriz, null, labels, onClick = onMore)
            Control("Hang Up", Icons.Default.CallEnd, HangUpRed, labels) { calls.hangUp() }
        }
    }
}

/** A round button with a word under it; `color` when it stands out. */
@Composable
private fun Control(
    label: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    color: Color?,
    labels: Boolean,
    description: String = label,
    onClick: () -> Unit,
) {
    val touch = LocalHapticFeedback.current
    val fill by animateColorAsState(color ?: Color(0xFF3A3D46), label = "control")
    // However large the phone's letters are set, the word fits under it.
    val size = with(LocalDensity.current) { minOf(MaterialTheme.typography.labelMedium.fontSize.toPx(), 14.dp.toPx()).toSp() }
    Column(Modifier.width(64.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        FilledIconButton(
            {
                touch.performHapticFeedback(HapticFeedbackType.ContextClick)
                onClick()
            },
            Modifier.size(58.dp),
            colors = IconButtonDefaults.filledIconButtonColors(
                containerColor = fill,
                contentColor = if (color == null || color == HangUpRed) Color.White else Color(0xFF17181B),
            ),
        ) { Icon(icon, description, Modifier.size(26.dp)) }
        if (labels) {
            Text(
                label,
                // The button says it already.
                Modifier.padding(top = 6.dp).clearAndSetSemantics {},
                color = Color.White.copy(alpha = 0.8f),
                style = MaterialTheme.typography.labelMedium,
                fontSize = size,
                maxLines = 1,
            )
        }
    }
}

private fun iconOf(output: AudioDevice) = when (output) {
    is AudioDevice.BluetoothHeadset -> Icons.Default.BluetoothAudio
    is AudioDevice.WiredHeadset -> Icons.Default.HeadsetMic
    is AudioDevice.Speakerphone -> Icons.AutoMirrored.Filled.VolumeUp
    is AudioDevice.Earpiece -> Icons.Default.PhoneInTalk
}

private fun nameOf(output: AudioDevice) = when (output) {
    // Its own name.
    is AudioDevice.BluetoothHeadset -> output.name
    is AudioDevice.WiredHeadset -> "Headset"
    is AudioDevice.Speakerphone -> "Speaker"
    is AudioDevice.Earpiece -> "Phone"
}

/** Where the sound comes from, when there's a headset to choose as well. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun OutputSheet(call: Call, calls: Calls, onClose: () -> Unit) {
    val outputs by call.outputs.collectAsStateWithLifecycle()
    val output by call.output.collectAsStateWithLifecycle()
    ModalBottomSheet(onClose, containerColor = TileBackground, contentColor = Color.White) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp).selectableGroup()) {
            for (one in outputs) {
                ListItem(
                    headlineContent = { Text(nameOf(one)) },
                    leadingContent = { Icon(iconOf(one), null) },
                    trailingContent = if (one == output) ({ Icon(Icons.Default.Check, null, tint = MaterialTheme.colorScheme.primary) }) else null,
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.selectable(one == output, role = Role.RadioButton) {
                        calls.setOutput(one)
                        onClose()
                    },
                )
            }
        }
    }
}

/** What's needed less often: sharing the screen, deafening, and how loud each person is. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MoreSheet(call: Call, calls: Calls, others: List<Tile>, onClose: () -> Unit) {
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val deafened by Volumes.deafened.collectAsStateWithLifecycle()
    val levels by Volumes.levels.collectAsStateWithLifecycle()
    val context = LocalContext.current
    // Android asks the person first (and lets them pick one app or the whole screen).
    val askToShare = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val permission = result.data
        if (result.resultCode == Activity.RESULT_OK && permission != null) calls.startScreenShare(permission)
        onClose()
    }
    ModalBottomSheet(onClose, containerColor = TileBackground, contentColor = Color.White) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            CallSheetRow(
                if (sharing) "Stop Sharing Your Screen" else "Share Your Screen",
                if (sharing) Icons.AutoMirrored.Filled.StopScreenShare else Icons.AutoMirrored.Filled.ScreenShare,
            ) {
                if (sharing) {
                    calls.stopScreenShare()
                    onClose()
                } else {
                    askToShare.launch(context.getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent())
                }
            }
            CallSheetRow(
                if (deafened) "Undeafen" else "Deafen",
                if (deafened) Icons.Default.HeadsetOff else Icons.Default.Headset,
                "Hear nobody, and be muted too".takeIf { !deafened },
            ) {
                calls.setDeafened(!deafened)
                onClose()
            }
            val room = call.room ?: return@Column
            for (tile in others.filter { !it.screen || it.sound }) {
                val identity = tile.key.removeSuffix("/screen")
                Text(
                    tile.name,
                    Modifier.padding(start = 24.dp, top = 16.dp),
                    style = MaterialTheme.typography.labelLarge,
                    color = Color.White.copy(alpha = 0.7f),
                )
                VolumeSlider(room, identity, tile, Volumes.get(levels, identity, tile.screen), Modifier.padding(horizontal = 24.dp))
            }
        }
    }
}

@Composable
private fun CallSheetRow(text: String, icon: androidx.compose.ui.graphics.vector.ImageVector, detail: String? = null, onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(text) },
        supportingContent = detail?.let { { Text(it) } },
        leadingContent = { Icon(icon, null) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable(onClick = onClick),
    )
}

/** A small tile over the rest, which can be dragged to any corner. */
@Composable
private fun Floating(
    right: MutableState<Boolean>,
    low: MutableState<Boolean>,
    top: Dp,
    bottom: Dp,
    label: String?,
    onTap: () -> Unit,
    content: @Composable () -> Unit,
) {
    var right by right
    var low by low
    var drag by remember { mutableStateOf<Offset?>(null) }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
        val (width, height) = if (maxWidth > maxHeight) 160.dp to 108.dp else 108.dp to 156.dp
        val density = LocalDensity.current
        val home = with(density) {
            Offset(
                if (right) (maxWidth - width).toPx() else 0f,
                if (low) (maxHeight - height - bottom).toPx() else top.toPx(),
            )
        }
        val middle = with(density) { Offset((maxWidth - width).toPx() / 2, (maxHeight - height).toPx() / 2) }
        val from by rememberUpdatedState(home)
        val centre by rememberUpdatedState(middle)
        val at by animateOffsetAsState(home + (drag ?: Offset.Zero), if (drag != null) snap() else spring(stiffness = 500f), label = "corner")
        Box(
            Modifier.offset { IntOffset(at.x.roundToInt(), at.y.roundToInt()) }
                .size(width, height)
                .shadow(8.dp, RoundedCornerShape(16.dp))
                .pointerInput(Unit) {
                    fun drop() {
                        val place = from + (drag ?: return)
                        right = place.x > centre.x
                        low = place.y > centre.y
                        drag = null
                    }
                    detectDragGestures(
                        onDragStart = { drag = Offset.Zero },
                        onDragEnd = ::drop,
                        onDragCancel = ::drop,
                    ) { change, amount ->
                        change.consume()
                        drag = (drag ?: Offset.Zero) + amount
                    }
                }
                .clickable(enabled = label != null, onClickLabel = label, onClick = onTap),
        ) { content() }
    }
}

/** Someone has the screen read out, and can't find buttons that hide. */
@Composable
private fun readAloud(): Boolean {
    val context = LocalContext.current
    return remember { context.getSystemService(AccessibilityManager::class.java)?.isTouchExplorationEnabled == true }
}

/**
 * Lets Android shrink the call into a small window when the person goes to
 * another app while `video` is there to watch. True while it's shrunk.
 */
@Composable
private fun pictureInPicture(room: Room?, video: VideoTrack?): Boolean {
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

/** Everyone the same size, in as many columns as make them largest; a short last row fills up. */
@Composable
private fun Grid(room: Room, tiles: List<Tile>, onFullScreen: (Tile) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val count = tiles.size.coerceAtLeast(1)
        val columns = (1..count).maxBy { columns -> minOf(maxWidth / columns, maxHeight / ceil(count / columns.toFloat())) }
        Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            tiles.chunked(columns).forEach { row ->
                Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    row.forEach { tile ->
                        key(tile.key) {
                            Box(Modifier.weight(1f).fillMaxSize()) {
                                TileView(room, tile, Modifier.fillMaxSize())
                                if (!tile.local && tile.video != null) {
                                    FullScreenButton(tile, Modifier.align(Alignment.TopEnd)) { onFullScreen(tile) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/** `bare`: only the picture, edge to edge; what else there is to say is said elsewhere. */
@Composable
private fun TileView(room: Room, tile: Tile, modifier: Modifier, fit: Boolean = tile.screen, small: Boolean = false, bare: Boolean = false) {
    // Identities are "<user>:<device>".
    val picture = LocalTether.current?.let { rememberPicture(it, tile.key.substringBefore(':')) }
    val shape = if (bare) RectangleShape else RoundedCornerShape(16.dp)
    val ring by animateColorAsState(if (tile.speaking && !bare) Speaking else Color.Transparent, label = "speaking")
    Surface(
        modifier.semantics { contentDescription = tile.name },
        color = if (bare) Color.Black else TileBackground,
        shape = shape,
        border = BorderStroke(3.dp, ring).takeIf { !bare },
    ) {
        Box(Modifier.fillMaxSize().clip(shape)) {
            val video = tile.video
            if (video != null && !tile.undecryptable) {
                VideoView(room, video, mirror = tile.mirrored, fit = fit, Modifier.fillMaxSize())
            } else {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Avatar(tile.name, if (small) 40.dp else 64.dp, picture)
                }
            }
            if (bare) return@Box
            Row(
                Modifier.align(Alignment.BottomStart).padding(8.dp)
                    .background(Color.Black.copy(alpha = 0.5f), RoundedCornerShape(6.dp))
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (tile.muted && !tile.screen) Icon(Icons.Default.MicOff, "Muted", Modifier.size(14.dp), tint = Color.White)
                Text(
                    tile.name, Modifier.padding(start = 4.dp).weight(1f, fill = false), color = Color.White,
                    style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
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
                    VolumeSlider(room, identity, tile, level)
                }
            },
            confirmButton = { TextButton({ open = false }) { Text("Done") } },
            dismissButton = { TextButton({ Volumes.set(room, identity, tile.screen, Volumes.NORMAL) }) { Text("Reset") } },
        )
    }
}

@Composable
private fun VolumeSlider(room: Room, identity: String, tile: Tile, level: Float, modifier: Modifier = Modifier) {
    val title = if (tile.screen) "Stream Volume" else "Volume"
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Slider(
            value = level,
            onValueChange = { Volumes.set(room, identity, tile.screen, (it * 20).roundToInt() / 20f) },
            valueRange = 0f..Volumes.LOUDEST,
            modifier = Modifier.weight(1f).semantics { contentDescription = "$title for ${tile.name}" },
        )
        Text(
            "${(level * 100).roundToInt()}%",
            Modifier.width(56.dp),
            textAlign = TextAlign.End,
            style = MaterialTheme.typography.labelLarge,
        )
    }
}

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

/**
 * Someone's shared screen: pinch (or double-tap) to zoom in on part of it,
 * drag to look around, tap to show or hide the buttons.
 */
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
        Zoomable(tile.key, onTap, Modifier.fillMaxSize()) { zoom ->
            if (video != null && !tile.undecryptable) {
                VideoView(room, video, mirror = false, fit = true, Modifier.fillMaxSize(), zoom)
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
private fun Zoomable(key: Any, onTap: () -> Unit, modifier: Modifier, content: @Composable (zoom: () -> Float) -> Unit) {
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
    ) { content { scale } }
}

/** The video's width over its height, once that's known. */
@Composable
private fun videoShape(room: Room?, track: VideoTrack?): Float? {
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

/** Hide the phone's bars and turn the screen to suit what's shown, while `on`. */
@Composable
private fun FullScreenMode(on: Boolean, landscape: Boolean) {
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

/** Over something dark whatever the theme: the phone's clock and signs are light. */
@Composable
@Suppress("DEPRECATION")
internal fun LightSigns(navigation: Boolean = true) {
    val activity = LocalContext.current.findActivity() ?: return
    val light = !isSystemInDarkTheme()
    // Turning the phone sets them back.
    DisposableEffect(light, navigation, LocalConfiguration.current) {
        val bars = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
        bars.isAppearanceLightStatusBars = false
        if (navigation) bars.isAppearanceLightNavigationBars = false
        // Before Android 10, the phone's buttons lie on a colour of their own.
        val behind = activity.window.navigationBarColor
        if (navigation && Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) activity.window.navigationBarColor = Color.Transparent.toArgb()
        onDispose {
            bars.isAppearanceLightStatusBars = light
            bars.isAppearanceLightNavigationBars = light
            if (navigation && Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) activity.window.navigationBarColor = behind
        }
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/** `zoom`: how much what's shown in here is enlarged. */
@Composable
private fun VideoView(room: Room, track: VideoTrack, mirror: Boolean, fit: Boolean, modifier: Modifier, zoom: () -> Float = { 1f }) {
    var renderer by remember { mutableStateOf<TextureViewRenderer?>(null) }
    val shape = videoShape(room, track)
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
