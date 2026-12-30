package xyz.t3500000.tether.ui

import android.app.Activity
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.SubcomposeLayout
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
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
import xyz.t3500000.tether.calls.Away
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.calls.Shown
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

/** Somebody pulls at the line, and you're at its other end. It's on its way out once it isn't [there] any more. `onAnswer` with whether to turn the camera on. */
@Composable
fun IncomingCall(ringing: Ringing, calls: Calls, there: Boolean, onAnswer: (Boolean) -> Unit) = OverEverything(Shade.ground, "Incoming call") {
    BackHandler(there) { calls.decline() }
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
            calls.tether, remember(ringing.callId) { callLine() },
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

/**
 * Everybody on one line that ends with you, with the screen somebody shares
 * over it; or, once a camera is on, their pictures all over the display.
 * Once it isn't [there] any more, it's on its way out, and what's under it gets the display as that needs it.
 */
@Composable
internal fun CallScreen(call: Call, page: CallPage, calls: Calls, there: Boolean, onHide: () -> Unit, onMessage: () -> Unit) {
    val tether = calls.tether
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val status by call.status.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val room = call.room
    val others = tiles.filter { !it.local }
    val screen = others.firstOrNull { it.screen }
    val mates = matesOf(call, calls)
    val now = rememberCameras(call, page.eyes, mates, lost = status != null && others.isNotEmpty())
    val pictures = now.pictures
    // They go as they were.
    val last = remember(call) { arrayOf(now) }
    if (pictures) last[0] = now
    val cameras = last[0]

    // Whose picture is large, or whose screen has the whole display, turned to suit it.
    val fullKey by call.full.collectAsStateWithLifecycle()
    val full = others.firstOrNull { it.key == fullKey && it.screen }?.takeIf { room != null }
    val large = mates.firstOrNull { it.tile?.key == fullKey && !it.you && it.id in now.shapes }
    val fullShape = videoShape(room, full?.video)
    // Whoever it was left, turned their camera off, or stopped sharing.
    val gone = fullKey != null && full == null && large == null
    LaunchedEffect(gone) { if (gone) call.full.value = null }

    var controls by rememberSaveable(call) { mutableStateOf(true) }
    val show = { tile: Tile? ->
        if (full != null || tile?.screen == true) controls = true
        call.full.value = tile?.key
    }
    var choosing by rememberSaveable { mutableStateOf(false) }
    // Those of a group who aren't there: in a row as long as nobody is, and then behind the bell at the top.
    val away = call.others?.away?.collectAsStateWithLifecycle()?.value.orEmpty()
    val rows = others.isEmpty() && away.isNotEmpty() && !sideways() && LocalConfiguration.current.screenHeightDp >= 540
    var belling by rememberSaveable(call) { mutableStateOf(false) }
    var setting by remember(call) { mutableStateOf<Setting?>(null) }
    val volume = { tile: Tile, beside: Rect -> setting = Setting(tile.key, beside) }
    val corner = page.corner
    // With pictures to look at, everything else gets out of the way after a moment; not for someone who has it read out.
    val hides = (full != null || pictures && others.isNotEmpty()) && !choosing && !belling && setting == null && !readAloud()
    val used = listOf(call.microphone, call.camera, call.speaker, call.sharing, Volumes.deafened).map { it.collectAsStateWithLifecycle().value }
    LaunchedEffect(hides, controls, used, fullKey, corner.right, corner.low) {
        if (!hides) {
            controls = true
        } else if (controls) {
            delay(if (full != null) 3000 else 4500)
            controls = false
        }
    }
    val quiet = hides && !controls
    val alone = there && (full != null || quiet)
    HideBars(alone)
    TurnScreen(there && full != null, landscape = (fullShape ?: 1.6f) >= 1f)
    DisposableEffect(call, alone) {
        calls.setFullScreen(call, alone)
        onDispose { calls.setFullScreen(call, false) }
    }
    KeepScreenOn(pictures || others.any { it.video != null })
    // By now there are newer ones, if this isn't the first time that this page is there.
    LaunchedEffect(Unit) {
        delay(2000)
        Shown.forget()
    }

    // Android asks first, and lets people pick one app or the whole screen. That can take longer than the buttons are there.
    val share = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val permission = result.data
        if (result.resultCode == Activity.RESULT_OK && permission != null) calls.startScreenShare(permission)
    }
    val context = LocalContext.current
    val camera by call.camera.collectAsStateWithLifecycle()
    val twoCameras = remember {
        listOf(PackageManager.FEATURE_CAMERA, PackageManager.FEATURE_CAMERA_FRONT).all(context.packageManager::hasSystemFeature)
    }
    val turn = { calls.switchCamera() }.takeIf { camera && twoCameras }
    // Whoever it rings for pulls at the line. In a group, that's only once somebody is rung.
    val waited = mates.firstOrNull { it.away && (call.dm || away.any(Away::rings)) }?.id
    // Back goes to the chat; the call carries on.
    BackHandler(there) { if (full != null || large != null) show(null) else onHide() }
    OverEverything(if (full != null) Color.Black else Shade.ground, "Call") {
        val buttons: @Composable (Boolean) -> Unit = { captions ->
            UpTo(1.35f) {
                Buttons(call, calls, captions, over = pictures, onOutputs = { choosing = true }) {
                    if (sharing) calls.stopScreenShare()
                    else share.launch(context.getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent())
                }
            }
        }
        if (full != null && room != null) {
            FullDisplay(tether, call, room, full, !quiet, { controls = !controls }, volume, { buttons(false) }) { show(null) }
        } else {
            val yours = now.shapes[mates.last().id]
            Around(
                quiet,
                head = {
                    // While there's nothing to see of anybody else, their name is with their face.
                    val waits = pictures && now.shapes.keys.none { it != mates.last().id }
                    // Under a shared screen there's no room for it on your own picture.
                    val turns = turn.takeIf { !pictures && screen != null && yours != null }
                    Head(call, onHide, onMessage, over = pictures, titled = !waits, turns, belling, { belling = true }.takeIf { !rows && away.isNotEmpty() })
                },
                notes = { Notes(call, calls, tiles, pictures) },
                buttons = {
                    Column {
                        val missing = call.others
                        if (rows && missing != null) {
                            UpTo(1.35f) { AwayRow(tether, missing, away, over = pictures, Modifier.padding(bottom = 18.dp), calls::ring) }
                        }
                        buttons(!sideways())
                    }
                },
            ) { above, below ->
                Crossfade(pictures, animationSpec = tween(250), label = "pictures") { pictured ->
                    if (pictured) {
                        val edge = edges().asPaddingValues().calculateBottomPadding()
                        UpTo(1.35f) {
                            CallPictures(
                                tether, room, page.stage, mates, cameras, large?.id, screen, corner, above + if (quiet) 4.dp else 6.dp,
                                if (quiet) (edge - 8.dp).coerceAtLeast(12.dp) else below + 6.dp, quiet, nameless = call.dm, rings = waited != null, call::loudness,
                                PictureActions({ controls = !controls }, show, volume, turn),
                            )
                        }
                    } else {
                        UpTo(1.35f) {
                            Column(
                                Modifier.fillMaxSize().padding(top = above, bottom = below)
                                    .windowInsetsPadding(edges().only(WindowInsetsSides.Horizontal)),
                            ) {
                                val rest = Modifier.weight(1f).fillMaxWidth()
                                val everybody: @Composable (Modifier, Boolean) -> Unit = { modifier, low ->
                                    CallLine(
                                        tether, if (low) page.strip else page.line, mates, modifier, room, yours, low, rings = waited,
                                        loudness = call::loudness, onVolume = volume, onTurn = turn,
                                    )
                                }
                                if (screen != null && room != null) {
                                    // It gets the room. On a phone held sideways there's none left for anything else.
                                    val owner = tiles.firstOrNull { it.key == screen.identity }?.name ?: screen.name
                                    SharedScreen(tether, room, screen, owner, rest, volume) { show(screen) }
                                    if (!sideways()) everybody(Modifier.fillMaxWidth().height(122.dp), true)
                                } else {
                                    everybody(rest, false)
                                }
                            }
                        }
                    }
                }
            }
        }
        setting?.let { now ->
            val tile = tiles.firstOrNull { it.key == now.key }
            // They've left, or don't share their screen any more.
            if (tile == null || room == null) LaunchedEffect(Unit) { setting = null }
            else VolumeCard(calls, tile, now.beside) { setting = null }
        }
        if (choosing && there) OutputSheet(call, calls) { choosing = false }
        call.others?.takeIf { belling && there }?.let { missing -> AwaySheet(tether, missing, calls::ring) { belling = false } }
    }
}

/**
 * The head, the notes and the buttons, and everybody behind them, who are
 * told how far those reach from the upper edge of the display and from the
 * lower one. The head and the buttons are gone while it's [quiet].
 */
@Composable
private fun Around(
    quiet: Boolean,
    head: @Composable () -> Unit,
    notes: @Composable () -> Unit,
    buttons: @Composable () -> Unit,
    content: @Composable (above: Dp, below: Dp) -> Unit,
) {
    val edge = edges()
    val gone by animateFloatAsState(if (quiet) 1f else 0f, tween(300), label = "gone")
    // How high it was when it was last there.
    val before = remember { intArrayOf(0) }
    val comes = fadeIn(tween(250))
    val goes = fadeOut(tween(250))
    SubcomposeLayout(Modifier.fillMaxSize()) { room ->
        val loose = room.copy(minWidth = 0, minHeight = 0)
        fun part(at: Int, what: @Composable () -> Unit) = subcompose(at, what).map { it.measure(loose) }
        fun List<Placeable>.high() = maxOfOrNull { it.height } ?: 0
        val top = part(0) {
            AnimatedVisibility(!quiet, enter = comes + slideInVertically(tween(300)) { -14.dp.roundToPx() }, exit = goes + slideOutVertically(tween(300)) { -14.dp.roundToPx() }) { head() }
        }
        val between = part(1, notes)
        val bottom = part(2) {
            AnimatedVisibility(!quiet, enter = comes + slideInVertically(tween(300)) { 18.dp.roundToPx() }, exit = goes + slideOutVertically(tween(300)) { 18.dp.roundToPx() }) { buttons() }
        }
        if (!quiet) before[0] = top.high()
        val clear = edge.getTop(this)
        val above = (if (quiet) clear else top.high()) + between.high()
        val rest = subcompose(3) { content(above.toDp(), (if (quiet) edge.getBottom(this) else bottom.high()).toDp()) }.map { it.measure(room) }
        layout(room.maxWidth, room.maxHeight) {
            rest.forEach { it.place(0, 0) }
            top.forEach { it.place(0, 0) }
            between.forEach { it.place(0, (before[0] + (clear - before[0]) * gone).roundToInt()) }
            bottom.forEach { it.place(0, room.maxHeight - it.height) }
        }
    }
}

/** Whom it's with, and how long it's been. */
@Composable
private fun Head(
    call: Call, onHide: () -> Unit, onMessage: () -> Unit,
    /** Over pictures. */
    over: Boolean,
    /** Otherwise it's said elsewhere. */
    titled: Boolean,
    onTurn: (() -> Unit)?,
    /** The list of who isn't there is open. */
    belling: Boolean,
    onBell: (() -> Unit)?,
) {
    val tiles by call.tiles.collectAsStateWithLifecycle()
    val dim = if (over) soft else Shade.dim
    Row(
        Modifier.fillMaxWidth().windowInsetsPadding(edges().only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)).heightIn(min = 60.dp)
            .padding(start = 6.dp, end = 10.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        SignButton("Back to Chat", Sign.ArrowLeft, tint = if (over) Shade.ink else Shade.dim, onClick = onHide)
        Column(Modifier.weight(1f)) {
            if (!titled) return@Column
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
                Icon(Sign.LockKeyhole, null, tint = dim, across = 13.dp)
                Text(
                    listOfNotNull(lasts?.let(::clock) ?: if (call.dm) "Encrypted" else "End-to-end encrypted", people).joinToString(" · "), color = dim,
                    style = look(13.0).copy(fontFeatureSettings = "tnum"), maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (onTurn != null) HeadButton("Switch Camera", Sign.SwitchCamera, over, onClick = onTurn)
        if (onBell != null) HeadButton("Ring Somebody", Sign.Bell, over, Hues.of(call.title).middle.takeIf { belling }, onBell)
        HeadButton("Message ${call.title}", Sign.MessageSquare, over, onClick = onMessage)
    }
}

/** Less important words over a picture. */
private val soft = Color(0xFFE2DBCF)

/** How much of a button there's to see over a picture. */
private const val THERE = 0.85f

@Composable
private fun HeadButton(title: String, sign: Sign, over: Boolean, lit: Color? = null, onClick: () -> Unit) {
    Box(
        Modifier.size(44.dp, 40.dp).clip(RoundedCornerShape(11.dp)).background(lit ?: Shade.up.copy(alpha = if (over) THERE else 1f))
            .clickable(role = Role.Button, onClick = onClick),
        Alignment.Center,
    ) { Icon(sign, title) }
}

/** What's worth knowing right now, and isn't said beside anybody's name. */
@Composable
private fun Notes(call: Call, calls: Calls, tiles: List<Tile>, pictures: Boolean) {
    val status by call.status.collectAsStateWithLifecycle()
    val tooSlow by call.tooSlow.collectAsStateWithLifecycle()
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val silenced by call.silenced.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    val deafened by Volumes.deafened.collectAsStateWithLifecycle()
    Column(
        Modifier.fillMaxWidth().windowInsetsPadding(edges().only(WindowInsetsSides.Horizontal)).padding(horizontal = 12.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterHorizontally,
    ) {
        when {
            // Beside whom it's about, while nobody else is there.
            status != null -> if (tiles.any { !it.local }) Told(status!!, Shade.warned)
            tooSlow -> Told("Your connection is too slow for video right now", Shade.warned)
            tiles.any { it.local && it.trouble != null } -> Told("Your connection is weak", Shade.warned)
        }
        // Among pictures there's only room for a sign beside them.
        if (pictures) tiles.filter { !it.local && !it.screen && it.undecryptable }.forEach { Told("Can't decrypt ${it.name}", Shade.bad) }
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
private fun Buttons(call: Call, calls: Calls, captions: Boolean, over: Boolean, onOutputs: () -> Unit, onShare: () -> Unit) {
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val deafened by Volumes.deafened.collectAsStateWithLifecycle()
    val camera by call.camera.collectAsStateWithLifecycle()
    val speaker by call.speaker.collectAsStateWithLifecycle()
    val outputs by call.outputs.collectAsStateWithLifecycle()
    val output by call.output.collectAsStateWithLifecycle()
    val sharing by call.sharing.collectAsStateWithLifecycle()
    Box(Modifier.fillMaxWidth().windowInsetsPadding(edges().only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal)), Alignment.Center) {
        Row(Modifier.widthIn(max = 500.dp).padding(start = 8.dp, end = 8.dp, top = 6.dp, bottom = if (captions) 14.dp else 10.dp)) {
            CallButton(if (microphone) "Mute" else "Unmute", if (microphone) Sign.Mic else Sign.MicOff, captions, over, on = !microphone) {
                calls.setMicrophone(!microphone)
            }
            CallButton(if (deafened) "Undeafen" else "Deafen", if (deafened) Sign.HeadphoneOff else Sign.Headphones, captions, over, on = deafened) {
                calls.setDeafened(!deafened)
            }
            CallButton(
                if (camera) "Turn Camera Off" else "Turn Camera On", if (camera) Sign.Video else Sign.VideoOff, captions, over, "Camera", camera,
            ) { calls.setCamera(!camera) }
            val now = output
            if (now != null && outputs.any { it.isHeadset }) {
                CallButton("Sound on: ${now.called}", now.sign, captions, over, "Audio", onClick = onOutputs)
            } else if (outputs.size != 1) { // A tablet has nothing but its speakers.
                CallButton(
                    if (speaker) "Use Earpiece" else "Use Speaker", if (speaker) Sign.Volume2 else Sign.Volume1, captions, over, "Speaker", speaker,
                ) { calls.setSpeaker(!speaker) }
            }
            CallButton(if (sharing) "Stop Sharing Your Screen" else "Share Your Screen", Sign.MonitorUp, captions, over, "Share", sharing, onClick = onShare)
            CallButton("Leave", Sign.PhoneOff, captions, over, ground = Shade.leave) { calls.hangUp() }
        }
    }
}

/** [on] when it isn't as usual; [over] pictures. */
@Composable
private fun RowScope.CallButton(
    title: String,
    sign: Sign,
    captions: Boolean,
    over: Boolean,
    /** What stands under it, whatever it does just now. */
    caption: String = title,
    on: Boolean = false,
    ground: Color = if (on) Shade.ink else Shade.higher.copy(alpha = if (over) THERE else 1f),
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
                caption, Modifier.clearAndSetSemantics {}, if (over) soft else Shade.dim, autoSize = fits(9.0, 12.5),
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
internal fun FullButton(modifier: Modifier = Modifier, onClick: () -> Unit) =
    Chip(Sign.Maximize2, modifier.clickable(role = Role.Button, onClick = onClick), "Full Screen")

/** How loud somebody's voice plays, or their shared screen, if it has a sound of its own. */
@Composable
internal fun VolumeButton(tile: Tile, onVolume: (Tile, Rect) -> Unit) {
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

/** Somebody's screen on the whole display. */
@Composable
private fun FullDisplay(
    tether: Tether,
    call: Call,
    room: Room,
    tile: Tile,
    shown: Boolean,
    onTap: () -> Unit,
    onVolume: (Tile, Rect) -> Unit,
    buttons: @Composable () -> Unit,
    onDone: () -> Unit,
) {
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val zoom = remember(tile.key) { Zoom() }
    /** How far it's been pulled up or down, on its way out. */
    var pull by remember { mutableFloatStateOf(0f) }
    val far = with(LocalDensity.current) { 96.dp.toPx() }
    Box(
        Modifier.fillMaxSize().draggable(
            rememberDraggableState { pull += it }, Orientation.Vertical, enabled = !zoom.zoomed,
            onDragStopped = { if (abs(pull) > far) onDone() else animate(pull, 0f) { at, _ -> pull = at } },
        ),
    ) {
        TileView(
            tether, room, tile,
            Modifier.fillMaxSize().graphicsLayer {
                translationY = pull
                alpha = 1 - (abs(pull) / (far * 4)).coerceIn(0f, 0.6f)
            }.zooms(zoom, videoShape(room, tile.video), onTap),
            zoom = { zoom.scale },
        )
        UpTo(1.35f) {
            Row(
                Modifier.fillMaxWidth().safeDrawingPadding().padding(start = 16.dp, end = 16.dp, top = 12.dp), Arrangement.spacedBy(8.dp),
                Alignment.CenterVertically,
            ) {
                Box(Modifier.weight(1f)) { Appearing(shown) { VolumeButton(tile, onVolume) } }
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
        Appearing(shown, Modifier.align(Alignment.BottomCenter)) { buttons() }
        // With the buttons out of the way, nothing else says so.
        Appearing(!shown && !microphone, Modifier.align(Alignment.BottomStart)) {
            Chip(Sign.MicOff, Modifier.safeDrawingPadding().padding(16.dp), "You're muted")
        }
    }
}

@Composable
private fun Appearing(shown: Boolean, modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    AnimatedVisibility(shown, modifier, enter = fadeIn(), exit = fadeOut()) { content() }

// How loud somebody is.

/** Beside who it's about; a tap anywhere else puts it away. */
@Composable
private fun VolumeCard(calls: Calls, tile: Tile, beside: Rect, onDone: () -> Unit) {
    BackHandler(onBack = onDone)
    val levels by Volumes.levels.collectAsStateWithLifecycle()
    val level = Volumes.get(levels, tile.identity, tile.screen)
    fun set(to: Float) = calls.setVolume(tile, to)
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
