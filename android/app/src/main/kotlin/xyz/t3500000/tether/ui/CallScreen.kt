package xyz.t3500000.tether.ui

import android.app.Activity
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateOffsetAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.twilio.audioswitch.AudioDevice
import io.livekit.android.room.Room
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.Volumes
import xyz.t3500000.tether.calls.clock
import xyz.t3500000.tether.calls.isHeadset
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Choice
import xyz.t3500000.tether.look.Ground
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.Slide
import xyz.t3500000.tether.look.fits
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.title

/** A tap beside the buttons isn't one on the chat underneath. And however large the phone's letters are set, there's room for the pictures. */
@Composable
private fun OverEverything(ground: Color, name: String, content: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().background(ground).pointerInput(Unit) {}.semantics { paneTitle = name }) { UpTo(1.6f, content) }
}

/** Letters that much larger than usual at most. */
@Composable
private fun UpTo(most: Float, content: @Composable () -> Unit) {
    val now = LocalDensity.current
    if (now.fontScale <= most) content()
    else CompositionLocalProvider(LocalDensity provides Density(now.density, most), content = content)
}

/** How long the call has been going, in milliseconds, counting along; `null` until someone is there. */
@Composable
fun callLasts(call: Call): Long? {
    val since by call.since.collectAsStateWithLifecycle()
    val start = since ?: return null
    val now by produceState(SystemClock.elapsedRealtime(), start) {
        while (true) {
            value = SystemClock.elapsedRealtime()
            delay(1000 - (value - start) % 1000)
        }
    }
    return (now - start).coerceAtLeast(0)
}

// It rings.

/** Somebody pulls at the line, and you're at its other end. `onAnswer` with whether to turn the camera on. */
@Composable
fun IncomingCall(ringing: Ringing, calls: Calls, onAnswer: (Boolean) -> Unit) = OverEverything(Shade.ground, "Incoming call") {
    BackHandler { calls.decline() }
    KeepScreenOn(true)
    val me by calls.tether.me.collectAsStateWithLifecycle()
    val hue = Hues.of(ringing.name)
    // "Mara in Weekend trip", in a group.
    val group = ringing.caller.removePrefix("${ringing.name} in ").takeIf { it != ringing.caller }
    val what = (if (group != null) "is calling in $group" else "is calling you") + if (ringing.video) " with video" else ""
    val head: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier.semantics(true) { heading() }, Arrangement.spacedBy(3.dp), Alignment.CenterHorizontally) {
            Text(
                ringing.name, color = hue.name, style = title(27.0), textAlign = TextAlign.Center,
                maxLines = if (sideways()) 1 else 2, overflow = TextOverflow.Ellipsis,
            )
            Text(what, color = Shade.dim, style = look(16.0), textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
    val line: @Composable (Modifier) -> Unit = { modifier ->
        CallLine(
            calls.tether, rememberCallLine(ringing.callId),
            listOf(
                CallMate("caller", ringing.name, hue, ringing.callerUserId.ifEmpty { null }),
                CallMate("you", "You", LocalMine.current, me?.userId, me?.username ?: "You", you = true, away = true),
            ),
            modifier, named = false, rings = "caller",
        )
    }
    val buttons: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier, Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            if (ringing.video) QuietButton("Answer Without Camera") { onAnswer(false) }
            Row(Modifier.widthIn(max = 460.dp).fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
                AnswerButton("Decline", Sign.PhoneOff, Shade.leave) { calls.decline() }
                AnswerButton("Answer", if (ringing.video) Sign.Video else Sign.Phone, Shade.good) { onAnswer(ringing.video) }
            }
        }
    }
    val whole = Modifier.fillMaxSize().safeDrawingPadding()
    if (sideways()) {
        Row(whole.padding(horizontal = 24.dp, vertical = 16.dp), Arrangement.spacedBy(24.dp), Alignment.CenterVertically) {
            line(Modifier.weight(1f).fillMaxHeight())
            Column(Modifier.weight(1f), Arrangement.spacedBy(28.dp)) {
                head(Modifier.fillMaxWidth())
                buttons(Modifier.fillMaxWidth())
            }
        }
    } else {
        Column(whole) {
            head(Modifier.fillMaxWidth().padding(start = 28.dp, end = 28.dp, top = 52.dp))
            line(Modifier.weight(1f).fillMaxWidth())
            buttons(Modifier.fillMaxWidth().padding(start = 18.dp, end = 18.dp, bottom = 26.dp))
        }
    }
}

@Composable
private fun RowScope.AnswerButton(title: String, sign: Sign, ground: Color, onClick: () -> Unit) {
    Row(
        Modifier.weight(1f).clip(RoundedCornerShape(15.dp)).background(ground).clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 56.dp).padding(horizontal = 12.dp),
        Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
        Alignment.CenterVertically,
    ) {
        Icon(sign, null, tint = Color.White, across = 22.dp)
        Text(title, color = Color.White, style = look(16.5, FontWeight.SemiBold), maxLines = 1)
    }
}

// The call.

/** Whose volume is being set, and where they are on the screen. */
private class Setting(val key: String, val beside: Rect)

/** Everybody on one line that ends with you, or the screen somebody shares with the line under it. */
@Composable
fun CallScreen(call: Call, calls: Calls, onHide: () -> Unit, onMessage: () -> Unit) {
    val tether = calls.tether
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val room = call.room
    val others = tiles.filter { !it.local }
    val screen = others.firstOrNull { it.screen }
    // Whose picture or screen has the whole display, turned to suit it.
    var fullKey by rememberSaveable(call) { mutableStateOf<String?>(null) }
    val full = others.firstOrNull { it.key == fullKey }?.takeIf { room != null }
    val fullShape = videoShape(room, full?.video)
    var controls by rememberSaveable(call) { mutableStateOf(true) }
    val show = { tile: Tile? ->
        fullKey = tile?.key
        controls = true
    }
    // Whoever was on the whole display left, or stopped sharing.
    LaunchedEffect(fullKey != null && full == null) { if (full == null) fullKey = null }
    // Leaving for another app shrinks what's being watched into a corner of the display.
    val watched = full ?: screen ?: others.firstOrNull { it.video != null && it.speaking } ?: others.firstOrNull { it.video != null }
    val shrunk = pictureInPicture(room, watched?.takeIf { !sharing }?.video)
    FullScreenMode(full != null && !shrunk, landscape = (fullShape ?: if (full?.screen != false) 1.6f else 0.75f) >= 1f)
    DisposableEffect(call, full != null && !shrunk) {
        calls.setFullScreen(call, full != null && !shrunk)
        onDispose { calls.setFullScreen(call, false) }
    }
    KeepScreenOn(others.any { it.video != null })
    if (shrunk) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            if (room != null && watched != null) TileView(tether, room, watched, Modifier.fillMaxSize(), fit = watched.screen, face = 44.dp)
        }
        return
    }

    var choosing by rememberSaveable { mutableStateOf(false) }
    var setting by remember(call) { mutableStateOf<Setting?>(null) }
    val volume = { tile: Tile, beside: Rect -> setting = Setting(tile.key, beside) }
    // Where everybody is, also once there's something else to see for a while.
    val large = rememberCallLine(call)
    val small = rememberCallLine(call, thick = 3.2f)
    // Back goes to the chat; the call carries on.
    BackHandler { if (full != null) show(null) else onHide() }
    OverEverything(if (full != null) Color.Black else Shade.ground, "Call") {
        val buttons: @Composable (Boolean) -> Unit = { captions -> UpTo(1.35f) { Buttons(call, calls, captions) { choosing = true } } }
        if (full != null && room != null) {
            // With a picture to look at, the buttons get out of the way after a moment; not for someone who has them read out.
            val hides = !choosing && setting == null && !readAloud()
            val used = listOf(call.microphone, call.camera, call.speaker, call.sharing, Volumes.deafened).map { it.collectAsStateWithLifecycle().value }
            LaunchedEffect(hides, controls, used) {
                if (hides && controls) {
                    delay(3000)
                    controls = false
                }
            }
            FullDisplay(tether, call, room, full, tiles, controls || !hides, { controls = !controls }, volume, { buttons(false) }) { show(null) }
        } else {
            val mates = matesOf(call, calls)
            Column(Modifier.fillMaxSize().safeDrawingPadding()) {
                Head(call, calls, onHide, onMessage)
                Notes(call, calls, tiles)
                val rest = Modifier.weight(1f).fillMaxWidth()
                val line: @Composable (Modifier, Boolean) -> Unit = { modifier, strip ->
                    UpTo(1.35f) {
                        CallLine(
                            tether, if (strip) small else large, mates, modifier, room, strip,
                            loudness = call::loudness, onVolume = volume, onFull = show,
                        )
                    }
                }
                if (screen != null && room != null) {
                    // It gets the room. On a phone held sideways there's none left for anything else.
                    val owner = tiles.firstOrNull { it.key == screen.identity }?.name ?: screen.name
                    UpTo(1.35f) { SharedScreen(tether, room, screen, owner, rest, volume) { show(screen) } }
                    if (!sideways()) line(Modifier.fillMaxWidth().height(122.dp), true)
                } else {
                    line(rest, false)
                }
                buttons(!sideways())
            }
        }
        setting?.let { now ->
            val tile = tiles.firstOrNull { it.key == now.key }
            // They've left, or don't share their screen any more.
            if (tile == null || room == null) LaunchedEffect(Unit) { setting = null }
            else VolumeCard(room, tile, now.beside) { setting = null }
        }
        if (choosing) OutputSheet(call, calls) { choosing = false }
    }
}

/** Whom it's with, and how long it's been. */
@Composable
private fun Head(call: Call, calls: Calls, onHide: () -> Unit, onMessage: () -> Unit) {
    val camera by call.camera.collectAsStateWithLifecycle()
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val twoCameras = remember {
        listOf(PackageManager.FEATURE_CAMERA, PackageManager.FEATURE_CAMERA_FRONT).all(context.packageManager::hasSystemFeature)
    }
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 6.dp, end = 10.dp), Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        SignButton("Back to Chat", Sign.ArrowLeft, tint = Shade.dim, onClick = onHide)
        Column(Modifier.weight(1f)) {
            Text(
                call.title, Modifier.semantics { heading() }, style = look(16.5, FontWeight.Bold), maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val lasts = callLasts(call)
            val people = tiles.count { !it.screen }.takeIf { it > 2 }?.let { "$it people" }
            val says = listOfNotNull(lasts?.let(::minutesSoFar)?.let { "$it so far" }, people, "End-to-end encrypted").joinToString()
            Row(
                Modifier.clearAndSetSemantics { contentDescription = says }, Arrangement.spacedBy(5.dp), Alignment.CenterVertically,
            ) {
                Icon(Sign.LockKeyhole, null, tint = Shade.dim, across = 13.dp)
                Text(
                    listOfNotNull(lasts?.let(::clock) ?: "Encrypted", people).joinToString(" · "), color = Shade.dim,
                    style = look(13.0).copy(fontFeatureSettings = "tnum"), maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (camera && twoCameras) HeadButton("Switch Camera", Sign.SwitchCamera) { calls.switchCamera() }
        HeadButton("Message ${call.title}", Sign.MessageSquare, onMessage)
    }
}

@Composable
private fun HeadButton(title: String, sign: Sign, onClick: () -> Unit) {
    Box(
        Modifier.size(44.dp, 40.dp).clip(RoundedCornerShape(11.dp)).background(Shade.up).clickable(role = Role.Button, onClick = onClick),
        Alignment.Center,
    ) { Icon(sign, title) }
}

/** What's worth knowing right now, and isn't said beside anybody's name. */
@Composable
private fun Notes(call: Call, calls: Calls, tiles: List<Tile>) {
    val status by call.status.collectAsStateWithLifecycle()
    val tooSlow by call.tooSlow.collectAsStateWithLifecycle()
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val silenced by call.silenced.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val deafened by Volumes.deafened.collectAsStateWithLifecycle()
    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
        when {
            // Beside whom it's about, while nobody else is there.
            status != null -> if (tiles.any { !it.local }) Told(status!!, Shade.warned)
            tooSlow -> Told("Your connection is too slow for video right now", Shade.warned)
            tiles.any { it.local && it.trouble != null } -> Told("Your connection is weak", Shade.warned)
        }
        if (microphone && silenced) Told("Your microphone is switched off, or another app uses it", Shade.bad)
        if (deafened) Told("You can't hear anyone", Shade.bad)
        if (sharing) Told("You're sharing your screen", Shade.ink, "Stop") { calls.stopScreenShare() }
    }
}

@Composable
private fun Told(text: String, colour: Color, action: String? = null, onAction: () -> Unit = {}) {
    Row(
        Modifier.clip(RoundedCornerShape(11.dp)).background(Shade.up).heightIn(min = 32.dp)
            .padding(start = 14.dp, end = if (action == null) 14.dp else 5.dp, top = 5.dp, bottom = 5.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Text(
            text, Modifier.weight(1f, fill = false).semantics { liveRegion = LiveRegionMode.Polite }, colour,
            style = look(13.5, FontWeight.SemiBold), textAlign = TextAlign.Center,
        )
        if (action != null) QuietButton(action, small = true, onClick = onAction)
    }
}

// Buttons.

@Composable
private fun Buttons(call: Call, calls: Calls, captions: Boolean, onOutputs: () -> Unit) {
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val deafened by Volumes.deafened.collectAsStateWithLifecycle()
    val camera by call.camera.collectAsStateWithLifecycle()
    val speaker by call.speaker.collectAsStateWithLifecycle()
    val outputs by call.outputs.collectAsStateWithLifecycle()
    val output by call.output.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val context = LocalContext.current
    // Android asks first, and lets people pick one app or the whole screen.
    val share = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val permission = result.data
        if (result.resultCode == Activity.RESULT_OK && permission != null) calls.startScreenShare(permission)
    }
    Box(Modifier.fillMaxWidth(), Alignment.Center) {
        Row(Modifier.widthIn(max = 500.dp).padding(start = 8.dp, end = 8.dp, top = 6.dp, bottom = if (captions) 14.dp else 10.dp)) {
            CallButton(if (microphone) "Mute" else "Unmute", if (microphone) Sign.Mic else Sign.MicOff, captions, on = !microphone) {
                calls.setMicrophone(!microphone)
            }
            CallButton(if (deafened) "Undeafen" else "Deafen", if (deafened) Sign.HeadphoneOff else Sign.Headphones, captions, on = deafened) {
                calls.setDeafened(!deafened)
            }
            CallButton(
                if (camera) "Turn Camera Off" else "Turn Camera On", if (camera) Sign.Video else Sign.VideoOff, captions, "Camera", camera,
            ) { calls.setCamera(!camera) }
            val now = output
            if (now != null && outputs.any { it.isHeadset }) {
                CallButton("Sound on: ${now.called}", now.sign, captions, "Audio", onClick = onOutputs)
            } else if (outputs.size != 1) { // A tablet has nothing but its speakers.
                CallButton(
                    if (speaker) "Use Earpiece" else "Use Speaker", if (speaker) Sign.Volume2 else Sign.Volume1, captions, "Speaker", speaker,
                ) { calls.setSpeaker(!speaker) }
            }
            CallButton(if (sharing) "Stop Sharing Your Screen" else "Share Your Screen", Sign.MonitorUp, captions, "Share", sharing) {
                if (sharing) calls.stopScreenShare()
                else share.launch(context.getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent())
            }
            CallButton("Leave", Sign.PhoneOff, captions, ground = Shade.leave) { calls.hangUp() }
        }
    }
}

/** [on] when it isn't as usual. */
@Composable
private fun RowScope.CallButton(
    title: String,
    sign: Sign,
    captions: Boolean,
    /** What stands under it, whatever it does just now. */
    caption: String = title,
    on: Boolean = false,
    ground: Color = if (on) Shade.ink else Shade.higher,
    onClick: () -> Unit,
) {
    val touch = LocalHapticFeedback.current
    val source = remember { MutableInteractionSource() }
    Column(
        Modifier.weight(1f).clickable(source, null, role = Role.Button) {
            touch.performHapticFeedback(HapticFeedbackType.ContextClick)
            onClick()
        }.padding(horizontal = 2.dp),
        Arrangement.spacedBy(5.dp),
        Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.widthIn(max = 54.dp).fillMaxWidth().height(46.dp).clip(RoundedCornerShape(13.dp)).background(ground)
                .indication(source, LocalIndication.current),
            Alignment.Center,
        ) { Icon(sign, title, tint = if (on) Shade.ground else if (ground == Shade.leave) Color.White else Shade.ink, across = 22.dp) }
        if (captions) {
            // The button says it already.
            Text(
                caption, Modifier.clearAndSetSemantics {}, Shade.dim, autoSize = fits(9.0, 12.5),
                style = look(12.5), maxLines = 1, softWrap = false,
            )
        }
    }
}

private val AudioDevice.sign
    get() = when (this) {
        is AudioDevice.BluetoothHeadset -> Sign.Bluetooth
        is AudioDevice.WiredHeadset -> Sign.Headset
        is AudioDevice.Speakerphone -> Sign.Volume2
        is AudioDevice.Earpiece -> Sign.Smartphone
    }

private val AudioDevice.called
    get() = when (this) {
        // Its own name.
        is AudioDevice.BluetoothHeadset -> name
        is AudioDevice.WiredHeadset -> "Headset"
        is AudioDevice.Speakerphone -> "Speaker"
        is AudioDevice.Earpiece -> "Phone"
    }

/** Where the sound comes from, when there's a headset to choose as well. */
@Composable
private fun OutputSheet(call: Call, calls: Calls, onDone: () -> Unit) {
    val outputs by call.outputs.collectAsStateWithLifecycle()
    val output by call.output.collectAsStateWithLifecycle()
    Sheet(onDone) { close ->
        Column(Modifier.selectableGroup()) {
            Bunch("Sound") { for (one in outputs) Choice(one.called, one == output, sign = one.sign) { close { calls.setOutput(one) } } }
        }
    }
}

// Pictures.

/** Somebody's shared screen, as large as there's room, and whose it is. */
@Composable
private fun SharedScreen(
    tether: Tether, room: Room, tile: Tile, owner: String, modifier: Modifier, onVolume: (Tile, Rect) -> Unit, onFull: () -> Unit,
) {
    val low = sideways()
    val zoom = remember(tile.key) { Zoom() }
    val shape = videoShape(room, tile.video) ?: (16 / 9f)
    Column(modifier.padding(horizontal = 8.dp), Arrangement.spacedBy(9.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Box(Modifier.weight(1f, fill = false).aspectRatio(shape).clip(RoundedCornerShape(14.dp)).background(Color.Black)) {
            TileView(tether, room, tile, Modifier.fillMaxSize().zooms(zoom, shape, onFull), zoom = { zoom.scale })
            if (low) FullButton(Modifier.align(Alignment.BottomEnd).padding(8.dp), onFull)
        }
        if (!low) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), Arrangement.spacedBy(9.dp), Alignment.CenterVertically) {
                Avatar(owner, 24.dp, rememberPicture(tether, tile.userId))
                Text(
                    "$owner is sharing", Modifier.weight(1f), style = look(14.0, FontWeight.SemiBold), maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                VolumeButton(tile, onVolume)
                FullButton(onClick = onFull)
            }
        }
    }
}

@Composable
private fun FullButton(modifier: Modifier = Modifier, onClick: () -> Unit) =
    Chip(Sign.Maximize2, modifier.clickable(role = Role.Button, onClick = onClick), "Full Screen")

/** How loud somebody's voice plays, or their shared screen, if it has a sound of its own. */
@Composable
private fun VolumeButton(tile: Tile, onVolume: (Tile, Rect) -> Unit) {
    if (tile.screen && !tile.sound) return
    val levels by Volumes.levels.collectAsStateWithLifecycle()
    var place by remember { mutableStateOf(Rect.Zero) }
    Chip(
        loudSign(Volumes.get(levels, tile.identity, tile.screen)),
        Modifier.onGloballyPositioned { place = it.boundsInRoot() }.clickable(role = Role.Button) { onVolume(tile, place) },
        "${if (tile.screen) "Stream Volume" else "Volume"} for ${tile.name}",
    )
}

private fun loudSign(level: Float) = if (level == 0f) Sign.VolumeX else if (level <= Volumes.NORMAL) Sign.Volume1 else Sign.Volume2

/** Somebody's screen or camera on the whole display. */
@Composable
private fun FullDisplay(
    tether: Tether,
    call: Call,
    room: Room,
    tile: Tile,
    tiles: List<Tile>,
    shown: Boolean,
    onTap: () -> Unit,
    onVolume: (Tile, Rect) -> Unit,
    buttons: @Composable () -> Unit,
    onDone: () -> Unit,
) {
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val density = LocalDensity.current
    // Just the two of you: you're there as well, and can change places.
    var swapped by rememberSaveable(tile.key) { mutableStateOf(false) }
    val you = tiles.firstOrNull { it.local && !it.screen && it.video != null }?.takeIf { !tile.screen && tiles.count { one -> !one.local } == 1 }
    val large = if (swapped && you != null) you else tile
    // The corner of the small one.
    val right = rememberSaveable { mutableStateOf(true) }
    val low = rememberSaveable { mutableStateOf(false) }
    var above by remember { mutableStateOf(0.dp) }
    var below by remember { mutableStateOf(0.dp) }
    val zoom = remember(large.key) { Zoom() }
    /** How far it's been pulled up or down, on its way out. */
    var pull by remember { mutableFloatStateOf(0f) }
    val far = with(density) { 96.dp.toPx() }
    Box(
        Modifier.fillMaxSize().draggable(
            rememberDraggableState { pull += it }, Orientation.Vertical, enabled = !zoom.zoomed,
            onDragStopped = { if (abs(pull) > far) onDone() else animate(pull, 0f) { at, _ -> pull = at } },
        ),
    ) {
        TileView(
            tether, room, large,
            Modifier.fillMaxSize().graphicsLayer {
                translationY = pull
                alpha = 1 - (abs(pull) / (far * 4)).coerceIn(0f, 0.6f)
            }.zooms(zoom, videoShape(room, large.video), onTap),
            zoom = { zoom.scale },
        )
        if (you != null) {
            // Never under the way out.
            Floating(right, low, if (shown || right.value) above else 0.dp, if (shown) below else 0.dp, "Swap Pictures", { swapped = !swapped }) {
                Small(tether, room, if (swapped) tile else you)
            }
        }
        UpTo(1.35f) {
            Row(
                Modifier.fillMaxWidth().onSizeChanged { above = with(density) { it.height.toDp() } }.safeDrawingPadding()
                    .padding(start = 16.dp, end = 16.dp, top = 12.dp),
                Arrangement.spacedBy(8.dp),
                Alignment.CenterVertically,
            ) {
                Box(Modifier.weight(1f)) {
                    Appearing(shown) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            VolumeButton(tile, onVolume)
                            if (!tile.screen) {
                                Box(Modifier.onPicture().heightIn(min = 34.dp).padding(horizontal = 12.dp, vertical = 5.dp), Alignment.Center) {
                                    Text(
                                        tile.name, color = Hues.of(tile.name).name, style = look(14.0, FontWeight.SemiBold), maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }
                }
                // The way out is always there; it only gets out of the way a little.
                Row(
                    Modifier.alpha(if (shown) 1f else 0.5f).onPicture(12).clickable(role = Role.Button, onClick = onDone)
                        .heightIn(min = 46.dp).padding(horizontal = 14.dp),
                    Arrangement.spacedBy(8.dp),
                    Alignment.CenterVertically,
                ) {
                    Icon(Sign.Minimize2, null, across = 18.dp)
                    Text("Exit Full Screen", style = look(14.5, FontWeight.SemiBold), maxLines = 1)
                }
            }
        }
        Appearing(shown, Modifier.align(Alignment.BottomCenter)) {
            Box(Modifier.onSizeChanged { below = with(density) { it.height.toDp() } }.safeDrawingPadding()) { buttons() }
        }
        // With the buttons out of the way, nothing else says so.
        Appearing(!shown && !microphone, Modifier.align(Alignment.BottomStart)) {
            Chip(Sign.MicOff, Modifier.safeDrawingPadding().padding(16.dp), "You're muted")
        }
    }
}

@Composable
private fun Appearing(shown: Boolean, modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    AnimatedVisibility(shown, modifier, enter = fadeIn(), exit = fadeOut()) { content() }

/** Somebody over somebody else's picture, with an edge in their colour. */
@Composable
private fun Small(tether: Tether, room: Room, tile: Tile) {
    val hue = if (tile.local) LocalMine.current else Hues.of(tile.name)
    val shape = RoundedCornerShape(14.dp)
    TileView(tether, room, tile, Modifier.fillMaxSize().clip(shape).background(Shade.up).border(2.5.dp, hue.line, shape), fit = false, face = 40.dp)
}

/** A small picture over the rest, which can be dragged to any corner. */
@Composable
private fun Floating(
    right: MutableState<Boolean>,
    low: MutableState<Boolean>,
    /** Room for what's up there, and down there. */
    top: Dp,
    bottom: Dp,
    label: String,
    onTap: () -> Unit,
    content: @Composable () -> Unit,
) {
    var right by right
    var low by low
    var drag by remember { mutableStateOf<Offset?>(null) }
    BoxWithConstraints(Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 12.dp)) {
        val (width, height) = if (maxWidth > maxHeight) 160.dp to 108.dp else 108.dp to 156.dp
        val home = with(LocalDensity.current) {
            Offset(
                if (right) (maxWidth - width).toPx() else 0f,
                if (low) (maxHeight - height - bottom).toPx() else top.toPx(),
            )
        }
        val middle = with(LocalDensity.current) { Offset((maxWidth - width).toPx() / 2, (maxHeight - height).toPx() / 2) }
        val from by rememberUpdatedState(home)
        val centre by rememberUpdatedState(middle)
        val at by animateOffsetAsState(home + (drag ?: Offset.Zero), if (drag != null) snap() else spring(stiffness = 500f), label = "corner")
        Box(
            Modifier.offset { IntOffset(at.x.roundToInt(), at.y.roundToInt()) }.size(width, height)
                .shadow(8.dp, RoundedCornerShape(14.dp))
                .pointerInput(Unit) {
                    fun drop() {
                        val place = from + (drag ?: return)
                        right = place.x > centre.x
                        low = place.y > centre.y
                        drag = null
                    }
                    detectDragGestures(onDragStart = { drag = Offset.Zero }, onDragEnd = ::drop, onDragCancel = ::drop) { change, amount ->
                        change.consume()
                        drag = (drag ?: Offset.Zero) + amount
                    }
                }
                .clickable(null, null, role = Role.Button, onClickLabel = label, onClick = onTap),
        ) { content() }
    }
}

// How loud somebody is.

/** Beside who it's about; a tap anywhere else puts it away. */
@Composable
private fun VolumeCard(room: Room, tile: Tile, beside: Rect, onDone: () -> Unit) {
    BackHandler(onBack = onDone)
    val levels by Volumes.levels.collectAsStateWithLifecycle()
    val level = Volumes.get(levels, tile.identity, tile.screen)
    fun set(to: Float) = Volumes.set(room, tile.identity, tile.screen, to)
    // Whose it is, where it's about their screen.
    val hue = Hues.of(if (tile.screen) tile.name.removeSuffix("'s screen") else tile.name)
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
                Modifier.layout { measurable, room ->
                    val card = measurable.measure(room.copy(minWidth = 0, minHeight = 0))
                    val edge = 12.dp.roundToPx()
                    val gap = 8.dp.roundToPx()
                    val left = clear.getLeft(this, direction) + edge
                    val most = room.maxWidth - clear.getRight(this, direction) - edge - card.width
                    val highest = clear.getTop(this) + edge
                    val lowest = room.maxHeight - clear.getBottom(this) - edge - card.height
                    val under = beside.bottom.roundToInt() + gap
                    val over = beside.top.roundToInt() - gap - card.height
                    layout(room.maxWidth, room.maxHeight) {
                        card.place(
                            min((beside.center.x - card.width / 2).roundToInt(), most).coerceAtLeast(left),
                            if (under <= lowest) under else if (over >= highest) over else max(lowest, highest),
                        )
                    }
                }.shadow(12.dp, RoundedCornerShape(16.dp)).width(268.dp).background(Shade.up, RoundedCornerShape(16.dp))
                    .pointerInput(Unit) { detectTapGestures {} }.semantics { paneTitle = "Volume" }.padding(16.dp),
                Arrangement.spacedBy(6.dp),
            ) {
                // What there is to slide says it all.
                Row(Modifier.clearAndSetSemantics {}, Arrangement.spacedBy(12.dp)) {
                    val words = look(15.5, FontWeight.SemiBold)
                    Text(tile.name, Modifier.weight(1f), hue.line, style = words, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("${(level * 100).roundToInt()}%", color = Shade.dim, style = words.copy(fontFeatureSettings = "tnum"))
                }
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(loudSign(level), null, tint = Shade.dim, across = 20.dp)
                    Slide(
                        level, 0f..Volumes.LOUDEST, "${if (tile.screen) "Stream Volume" else "Volume"} for ${tile.name}", Modifier.weight(1f), hue.line,
                        "${(level * 100).roundToInt()}%",
                    ) { set((it * 20).roundToInt() / 20f) }
                }
                if (level != Volumes.NORMAL) QuietButton("Reset", Modifier.fillMaxWidth(), small = true) { set(Volumes.NORMAL) }
            }
        }
    }
}
