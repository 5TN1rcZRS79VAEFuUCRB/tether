package xyz.t3500000.tether.ui

import android.app.Activity
import android.media.projection.MediaProjectionManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.material.icons.automirrored.filled.ScreenShare
import androidx.compose.material.icons.automirrored.filled.StopScreenShare
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.CallEnd
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.MicOff
import androidx.compose.material.icons.filled.PhoneInTalk
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material.icons.filled.VideocamOff
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconToggleButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.livekit.android.renderer.TextureViewRenderer
import io.livekit.android.room.Room
import io.livekit.android.room.track.VideoTrack
import kotlin.math.ceil
import kotlin.math.sqrt
import livekit.org.webrtc.RendererCommon
import livekit.org.webrtc.VideoSink
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.calls.Tile

private val CallBackground = Color(0xFF101114)
private val TileBackground = Color(0xFF24262C)

@Composable
fun IncomingCall(ringing: Ringing, calls: Calls, onAnswer: () -> Unit) {
    BackHandler { calls.decline() }
    Column(
        Modifier.fillMaxSize().background(CallBackground).safeDrawingPadding().padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
            Avatar(ringing.caller, 112.dp)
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
fun CallScreen(call: Call, calls: Calls) {
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val status by call.status.collectAsStateWithLifecycle()
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val camera by call.camera.collectAsStateWithLifecycle()
    val speaker by call.speaker.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val context = LocalContext.current
    // Android asks the person first (and lets them pick one app or the whole screen).
    val askToShare = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val permission = result.data
        if (result.resultCode == Activity.RESULT_OK && permission != null) calls.startScreenShare(permission)
    }
    var controls by rememberSaveable { mutableStateOf(true) }
    val room = call.room
    val screen = tiles.firstOrNull { it.screen && !it.local }

    Box(Modifier.fillMaxSize().background(CallBackground)) {
        Column(Modifier.fillMaxSize().safeDrawingPadding()) {
            if (controls) {
                Column(Modifier.fillMaxWidth().padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(call.title, color = Color.White, style = MaterialTheme.typography.titleLarge)
                    status?.let { Text(it, color = Color.White.copy(alpha = 0.7f)) }
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                if (room != null && screen != null) {
                    // Someone's sharing their screen: it gets the room.
                    Column(Modifier.fillMaxSize()) {
                        Box(Modifier.weight(1f).fillMaxWidth().clickable { controls = !controls }) {
                            TileView(room, screen, Modifier.fillMaxSize())
                        }
                        if (controls) {
                            LazyRow(
                                Modifier.fillMaxWidth().height(120.dp).padding(8.dp),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                items(tiles.filter { it.key != screen.key }, key = { it.key }) { tile ->
                                    TileView(room, tile, Modifier.width(160.dp).fillMaxSize())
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
                        TileView(
                            room,
                            me,
                            Modifier.align(Alignment.TopEnd).padding(20.dp).width(108.dp).height(160.dp),
                            small = true,
                        )
                    } else {
                        Grid(room, tiles)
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
private fun BoxScope.Grid(room: Room, tiles: List<Tile>) {
    val columns = ceil(sqrt(tiles.size.toDouble())).toInt().coerceAtLeast(1)
    val rows = tiles.chunked(columns)
    Column(Modifier.fillMaxSize().padding(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        rows.forEach { row ->
            Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { tile -> TileView(room, tile, Modifier.weight(1f).fillMaxSize()) }
                repeat(columns - row.size) { Box(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun TileView(room: Room, tile: Tile, modifier: Modifier, fit: Boolean = tile.screen, small: Boolean = false) {
    Surface(modifier.semantics { contentDescription = tile.name }, color = TileBackground, shape = RoundedCornerShape(12.dp)) {
        Box(Modifier.fillMaxSize().clip(RoundedCornerShape(12.dp))) {
            val video = tile.video
            if (video != null && !tile.undecryptable) {
                VideoView(room, video, mirror = tile.local && !tile.screen, fit = fit, Modifier.fillMaxSize())
            } else {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Avatar(tile.name, if (small) 40.dp else 64.dp) }
            }
            Row(
                Modifier.align(Alignment.BottomStart).padding(8.dp)
                    .background(Color.Black.copy(alpha = 0.5f), RoundedCornerShape(6.dp))
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (tile.muted && !tile.screen) Icon(Icons.Default.MicOff, "Muted", Modifier.size(14.dp), tint = Color.White)
                Text(tile.name, Modifier.padding(start = 4.dp), color = Color.White, style = MaterialTheme.typography.labelMedium)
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
}

@Composable
private fun VideoView(room: Room, track: VideoTrack, mirror: Boolean, fit: Boolean, modifier: Modifier) {
    var renderer by remember { mutableStateOf<TextureViewRenderer?>(null) }
    // Shared screens are shown whole, so the view takes the video's shape.
    var aspect by remember { mutableStateOf<Float?>(null) }
    if (fit) {
        DisposableEffect(track) {
            val sink = VideoSink { frame ->
                val shape = frame.rotatedWidth.toFloat() / frame.rotatedHeight.coerceAtLeast(1)
                if (shape != aspect) aspect = shape
            }
            track.addRenderer(sink)
            onDispose { track.removeRenderer(sink) }
        }
    }
    val shape = aspect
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
