package xyz.t3500000.tether.ui

import android.app.Activity
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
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
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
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
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.SubcomposeLayout
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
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
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Away
import xyz.t3500000.tether.calls.Call
import xyz.t3500000.tether.calls.Calls
import xyz.t3500000.tether.calls.JOINING
import xyz.t3500000.tether.calls.Ringing
import xyz.t3500000.tether.calls.Shown
import xyz.t3500000.tether.calls.Tile
import xyz.t3500000.tether.calls.Volumes
import xyz.t3500000.tether.calls.clock
import xyz.t3500000.tether.calls.isHeadset
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Choice
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.beside
import xyz.t3500000.tether.look.drawnAt
import xyz.t3500000.tether.look.fits
import xyz.t3500000.tether.look.goesAway
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.passed
import xyz.t3500000.tether.look.pulls
import xyz.t3500000.tether.look.title

/** A tap beside the buttons isn't one on the chat underneath. And however large the phone's letters are set, there's room for the pictures. */
@Composable
private fun OverEverything(name: String, ground: () -> Color = { Shade.ground }, content: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().drawBehind { drawRect(ground()) }.pointerInput(Unit) {}.semantics { paneTitle = name }) { UpTo(1.6f, content) }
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
internal fun IncomingCall(ringing: Ringing, page: CallPage, calls: Calls, there: Boolean, onAnswer: (Boolean) -> Unit) = OverEverything("Incoming call") {
    BackHandler(there) { calls.decline() }
    KeepScreenOn(true)
    SideEffect { page.rang = true }
    val me by calls.tether.me.collectAsStateWithLifecycle()
    val caller = CallMate(ringing.callerUserId.ifEmpty { "caller" }, ringing.name, Hues.of(ringing.name), ringing.callerUserId.ifEmpty { null })
    val you = CallMate("you", "You", LocalMine.current, me?.userId, me?.username ?: "You", you = true, away = true)
    Rings(ringing, { calls.decline() }, onAnswer, Modifier.onPlaced { page.all = it }) { modifier ->
        val shows = Shows(page, Way.LINE, goes = false, emptySet())
        CallLine(calls.tether, page.line, listOf(caller, you), modifier, named = false, rings = caller.id, shows = shows)
    }
}

/** Who's calling and what to do about it, and the [line] to them between that. */
@Composable
private fun Rings(
    ringing: Ringing, onDecline: () -> Unit, onAnswer: (Boolean) -> Unit, modifier: Modifier = Modifier, line: @Composable (Modifier) -> Unit,
) {
    val hue = Hues.of(ringing.name)
    // "Mara in Weekend trip", in a group.
    val group = ringing.caller.removePrefix("${ringing.name} in ").takeIf { it != ringing.caller }
    val what = (if (group != null) "is calling in $group" else "is calling you") + if (ringing.video) " with video" else ""
    val head: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier.semantics(true) { heading() }, Arrangement.spacedBy(3.dp), Alignment.CenterHorizontally) {
            Text(
                ringing.name, style = title(27.0).beside(hue), textAlign = TextAlign.Center,
                maxLines = if (sideways()) 1 else 2, overflow = TextOverflow.Ellipsis,
            )
            Text(what, color = Shade.dim, style = look(16.0), textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
    val buttons: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier, Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            if (ringing.video) QuietButton("Answer Without Camera") { onAnswer(false) }
            Row(Modifier.widthIn(max = 460.dp).fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
                AnswerButton("Decline", Sign.PhoneOff, Shade.leave, onDecline)
                AnswerButton("Answer", if (ringing.video) Sign.Video else Sign.Phone, Shade.good) { onAnswer(ringing.video) }
            }
        }
    }
    val whole = modifier.fillMaxSize().safeDrawingPadding()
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

/** What was said while it rang, and what there was to do, on its way out. A second tap on "Answer" isn't one on "Leave", which is there now. */
@Composable
private fun Rang(ringing: Ringing) {
    var over by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(600)
        over = true
    }
    if (over) return
    val there = remember { MutableTransitionState(true) }.apply { targetState = false }
    Box(Modifier.fillMaxSize().then(passed)) {
        AnimatedVisibility(there, enter = EnterTransition.None, exit = fadeOut(tween(150))) { Rings(ringing, {}, {}) { Box(it) } }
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

/** Whose volume is being set, and what on the screen that's [beside]; [everybody]'s, where they aren't to be seen. */
private class Setting(val key: String, val beside: () -> Rect, val everybody: Boolean)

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
    val cameras = rememberCameras(call, page, mates, lost = status != null && others.isNotEmpty())
    val pictures = cameras.pictures

    // Whose picture is large, or whose screen has the whole display, turned to suit it.
    val fullKey by call.full.collectAsStateWithLifecycle()
    val full = others.firstOrNull { it.key == fullKey && it.screen }?.takeIf { room != null }
    val large = mates.firstOrNull { it.tile?.key == fullKey && !it.you && it.id in cameras.shapes }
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
    // There's nobody but the shared screen then, and everybody is still heard.
    val onlyScreen = full != null || !pictures && screen != null && sideways()
    val volume: OnVolume = { tile, beside -> setting = Setting(tile.key, beside, onlyScreen) }
    val sounds = { tile: Tile -> Volumes.together(tiles, tile, onlyScreen) }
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
    DisposableEffect(page) { onDispose { page.gone() } }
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
    val waited = mates.firstOrNull { it.away && !it.you && (call.dm || away.any(Away::rings)) }?.id
    // Back goes to the chat; the call carries on.
    BackHandler(there) { if (full != null || large != null) show(null) else onHide() }
    val ground by animateColorAsState(if (full != null) Color.Black else Shade.ground, tween(250), label = "ground")
    val still = Looks.still
    LaunchedEffect(page.screen, still) { if (!still) page.screen.move() }
    val rang = remember(page) { page.rang }
    OverEverything("Call", { ground }) {
        val buttons: @Composable (Boolean) -> Unit = { captions ->
            UpTo(1.35f) {
                Buttons(call, calls, captions, over = pictures, onOutputs = { choosing = true }) {
                    if (sharing) calls.stopScreenShare()
                    else share.launch(context.getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent())
                }
            }
        }
        val yours = cameras.shapes[mates.last().id]
        Around(
            // A shared screen on the whole display has its own ones.
            quiet || full != null,
            rang,
            head = {
                // While there's nothing to see of anybody else, their name is with their face.
                val waits = pictures && cameras.shapes.keys.none { it != mates.last().id }
                // Under a shared screen there's no room for it on your own picture.
                val turns = turn.takeIf { !pictures && screen != null && yours != null }
                Head(call, onHide, onMessage, over = pictures, titled = !waits, turns, belling, { belling = true }.takeIf { !rows && away.isNotEmpty() })
            },
            notes = {
                AnimatedVisibility(full == null, enter = fadeIn(tween(200)), exit = fadeOut(tween(120))) { Notes(call, calls, tiles, pictures, yours != null) }
            },
            buttons = {
                Column {
                    // It goes as it was, and whoever has come gets its room at once.
                    val row = lasting(call.others?.takeIf { rows }?.let { Triple(it, away, pictures) })
                    Softly(rows, Modifier.roomy(rows)) {
                        row?.let { (others, away, over) ->
                            UpTo(1.35f) { AwayRow(tether, others, away, over, Modifier.padding(bottom = 18.dp), calls::ring) }
                        }
                    }
                    buttons(!sideways())
                }
            },
        ) { above, below ->
            val way = when {
                full != null -> Way.FULL
                pictures -> Way.PICTURES
                screen != null && room != null -> Way.STRIP
                else -> Way.LINE
            }
            // Who has a place in there.
            val you = mates.last().id
            val others = when {
                way == Way.FULL || way == Way.STRIP && sideways() -> setOf(SCREEN)
                way == Way.PICTURES && cameras.shapes.keys.none { it != you } -> setOf(you)
                else -> (mates.map { it.id } + listOfNotNull(SCREEN.takeIf { screen != null })).toSet()
            }
            val order = remember { intArrayOf(0, 0) }
            val low = sideways()
            // They go on from where they were. Everything else goes, over them: but what was large and isn't there any more, behind them.
            AnimatedContent(
                way, Modifier.fillMaxSize().onPlaced { page.all = it },
                {
                    val behind = when (initialState) {
                        Way.PICTURES -> page.stage.panes.any { it.large && it.id !in others }
                        Way.STRIP -> SCREEN !in others && !low
                        else -> false
                    }
                    val at = if (behind) ++order[1] else --order[0]
                    ContentTransform(EnterTransition.None, fadeOut(tween(150)), targetContentZIndex = at.toFloat(), sizeTransform = null)
                },
                label = "way",
            ) { shown ->
                val shows = Shows(page, shown, goes = transition.targetState == EnterExitState.PostExit, others)
                // Where nothing may move, it isn't there any more. Its last pictures go on in the new one, which is only laid out after that.
                if (shows.goes && still) {
                    val forget = remember { Shown.keep() }
                    DisposableEffect(Unit) { onDispose(forget) }
                    return@AnimatedContent
                }
                // What goes stays as it was.
                val scene = Scene(above, below, quiet, mates, cameras, large?.id, if (shown == Way.FULL) full else screen)
                val last = remember { arrayOf(scene) }
                if (!shows.goes) last[0] = scene
                val (above, below, quiet, mates, cameras, large, shared) = last[0]
                when (shown) {
                    Way.FULL -> shared?.takeIf { room != null }?.let { tile ->
                        FullDisplay(tether, call, room!!, page, shows, tile, sounds(tile), !quiet, { controls = !controls }, volume, { buttons(false) }) { show(null) }
                    }
                    Way.PICTURES -> {
                        val edge = edges().asPaddingValues().calculateBottomPadding()
                        UpTo(1.35f) {
                            CallPictures(
                                tether, room, page, shows, mates, cameras, large, shared, above + if (quiet) 4.dp else 6.dp,
                                if (quiet) (edge - 8.dp).coerceAtLeast(12.dp) else below + 6.dp, quiet, nameless = call.dm, rings = waited != null, call::loudness,
                                PictureActions({ controls = !controls }, show, sounds, volume, turn),
                            )
                        }
                    }
                    Way.LINE, Way.STRIP -> UpTo(1.35f) {
                        Column(
                            Modifier.fillMaxSize().padding(top = above, bottom = below)
                                .windowInsetsPadding(edges().only(WindowInsetsSides.Horizontal)),
                        ) {
                            val rest = Modifier.weight(1f).fillMaxWidth()
                            val everybody: @Composable (Modifier, Boolean) -> Unit = { modifier, low ->
                                CallLine(
                                    tether, if (low) page.strip else page.line, mates, modifier, room, cameras.shapes[mates.last().id], low,
                                    rings = waited, loudness = call::loudness, onVolume = volume, onTurn = turn, shows = shows,
                                )
                            }
                            if (shown == Way.STRIP) {
                                // It gets the room. On a phone held sideways there's none left for anything else.
                                shared?.takeIf { room != null }?.let { tile ->
                                    val owner = tiles.firstOrNull { it.key == tile.identity }?.name ?: tile.name
                                    SharedScreen(tether, room!!, page, shows, tile, owner, sounds(tile), rest, volume) { show(tile) }
                                }
                                if (!sideways()) everybody(Modifier.fillMaxWidth().height(122.dp), true) else NoLine(page, shows)
                            } else {
                                everybody(rest, false)
                            }
                        }
                    }
                }
            }
        }
        if (rang) call.rang?.let { Rang(it) }
        setting?.let { now ->
            val tile = tiles.firstOrNull { it.key == now.key }
            // They've left, or don't share their screen any more.
            if (tile == null || room == null) LaunchedEffect(Unit) { setting = null }
            else VolumeCard(calls, Volumes.together(tiles, tile, now.everybody), now.beside) { setting = null }
        }
        if (choosing && there) OutputSheet(call, calls) { choosing = false }
        call.others?.takeIf { belling && there }?.let { missing -> AwaySheet(tether, missing, calls::ring) { belling = false } }
    }
}

/** What there's to show of a call. */
private data class Scene(
    /** How much is free for it, from the upper edge of the display and from the lower one; and whether that's all there is. */
    val above: Dp,
    val below: Dp,
    val quiet: Boolean,
    val mates: List<CallMate>,
    val cameras: Cameras,
    /** Whose picture has the display, by their id. */
    val large: String?,
    /** What somebody shares. */
    val screen: Tile?,
)

/**
 * The head, the notes and the buttons, and everybody behind them, who are
 * told how far those reach from the upper edge of the display and from the
 * lower one. The head and the buttons are gone while it's [quiet]. At first
 * they're just there, unless they're to [come].
 */
@Composable
private fun Around(
    quiet: Boolean,
    come: Boolean,
    head: @Composable () -> Unit,
    notes: @Composable () -> Unit,
    buttons: @Composable () -> Unit,
    content: @Composable (above: Dp, below: Dp) -> Unit,
) {
    val edge = edges()
    val gone by animateFloatAsState(if (quiet) 1f else 0f, tween(300), label = "gone")
    // How high it was when it was last there.
    val before = remember { intArrayOf(0) }
    SubcomposeLayout(Modifier.fillMaxSize()) { room ->
        val loose = room.copy(minWidth = 0, minHeight = 0)
        fun part(at: Int, what: @Composable () -> Unit) = subcompose(at, what).map { it.measure(loose) }
        fun List<Placeable>.high() = maxOfOrNull { it.height } ?: 0
        val top = part(0) { Gliding(!quiet, come, (-14).dp, head) }
        val between = part(1, notes)
        val bottom = part(2) { Gliding(!quiet, come, 18.dp, buttons) }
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

/** It fades on the way from that far beside its place, and back there. At first it's just there, unless it's to [come]. */
@Composable
private fun Gliding(there: Boolean, come: Boolean, beside: Dp, what: @Composable () -> Unit) {
    val shown = remember { MutableTransitionState(there && !come) }.apply { targetState = there }
    val far = with(LocalDensity.current) { beside.roundToPx() }
    val enter = fadeIn(tween(250)) + slideInVertically(tween(300)) { far }
    AnimatedVisibility(shown, enter = enter, exit = fadeOut(tween(250)) + slideOutVertically(tween(300)) { far }) { what() }
}

/** It takes room only as long as it's [there]. While it still goes, it's above whatever is there now. */
private fun Modifier.roomy(there: Boolean) = layout { measurable, room ->
    val what = measurable.measure(room)
    layout(what.width, if (there) what.height else 0) { what.place(0, if (there) 0 else -what.height) }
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
        Box(Modifier.weight(1f)) { Softly(titled) { Title(call, tiles, dim) } }
        Softly(onTurn) { HeadButton("Switch Camera", Sign.SwitchCamera, over, onClick = it) }
        Softly(onBell) { HeadButton("Ring Somebody", Sign.Bell, over, Hues.of(call.title).middle.takeIf { belling }, it) }
        HeadButton("Message ${call.title}", Sign.MessageSquare, over, onClick = onMessage)
    }
}

@Composable
private fun Title(call: Call, tiles: List<Tile>, dim: Color) {
    val lasts = callLasts(call)
    val people = tiles.count { !it.screen }.takeIf { it > 2 }?.let { "$it people" }
    val says = listOfNotNull(lasts?.let(::minutesSoFar)?.let { "$it so far" }, people, "End-to-end encrypted").joinToString()
    Column {
        Text(
            call.title, Modifier.semantics { heading() }, style = look(16.5, FontWeight.Bold), maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Row(
            Modifier.clearAndSetSemantics { contentDescription = says }, Arrangement.spacedBy(5.dp), Alignment.CenterVertically,
        ) {
            Icon(Sign.LockKeyhole, null, tint = dim, across = 13.dp)
            AnimatedContent(lasts != null, transitionSpec = { fadesIn togetherWith fadesOut using null }, label = "lasts") { runs ->
                val time = lasting(lasts)?.takeIf { runs }?.let(::clock)
                Text(
                    listOfNotNull(time ?: if (call.dm) "Encrypted" else "End-to-end encrypted", people).joinToString(" · "), color = dim,
                    style = look(13.0).copy(fontFeatureSettings = "tnum"), maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** A button that's there as long as there's something for it to do. Before and after that there's no gap for it either. */
@Composable
private fun RowScope.Softly(onClick: (() -> Unit)?, button: @Composable (() -> Unit) -> Unit) {
    val there = remember { MutableTransitionState(onClick != null) }.apply { targetState = onClick != null }
    val last = lasting(onClick)
    if (last != null && (there.currentState || there.targetState)) AnimatedVisibility(there, enter = fadesIn, exit = fadesOut) { button(last) }
}

/** It comes and goes where it is. */
@Composable
internal fun Softly(there: Boolean, modifier: Modifier = Modifier, what: @Composable () -> Unit) {
    AnimatedVisibility(there, modifier, enter = fadesIn, exit = fadesOut) { what() }
}

internal val fadesIn = fadeIn(tween(200))
internal val fadesOut = fadeOut(tween(200))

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
private fun Notes(
    call: Call, calls: Calls, tiles: List<Tile>, pictures: Boolean,
    /** You see yourself: your name isn't there. */
    yours: Boolean,
) {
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
        val line = when {
            // Beside whom it's about: you, on your way there, and then whoever isn't there yet.
            status == JOINING -> JOINING.takeIf { yours }
            status != null -> status.takeIf { tiles.any { !it.local } }
            tooSlow -> "Your connection is too slow for video right now"
            tiles.any { it.local && it.trouble != null } -> "Your connection is weak"
            else -> null
        }
        Told(line, Shade.warned)
        // Among pictures there's only room for a sign beside them.
        for (tile in tiles) if (!tile.local && !tile.screen) key(tile.key) {
            Told("Can't decrypt ${tile.name}".takeIf { pictures && tile.undecryptable }, Shade.bad)
        }
        Told("Your microphone is switched off, or another app uses it".takeIf { microphone && silenced }, Shade.bad)
        Told("You can't hear anyone".takeIf { deafened }, Shade.bad)
        Told("You're sharing your screen".takeIf { sharing }, Shade.ink, "Stop") { calls.stopScreenShare() }
    }
}

/** A note, if there's something to tell. It goes as it was. */
@Composable
private fun ColumnScope.Told(text: String?, colour: Color, action: String? = null, onAction: () -> Unit = {}) {
    val last = remember { arrayOf("") }
    if (text != null) last[0] = text
    val there = remember { MutableTransitionState(false) }.apply { targetState = text != null }
    AnimatedVisibility(there, enter = fadeIn(tween(200)), exit = fadeOut(tween(120))) { Note(last[0], colour, action, onAction) }
}

@Composable
private fun Note(text: String, colour: Color, action: String?, onAction: () -> Unit) {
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
            } else if (outputs.size > 1 || outputs.isEmpty() && calls.earpiece) { // A tablet has nothing but its speakers.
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

/** Under a shared screen there's nobody to be seen. */
@Composable
private fun NoLine(page: CallPage, shows: Shows) = DisposableEffect(shows.goes) {
    if (!shows.goes) {
        shows.takesOver()
        page.strip.line.clear()
    }
    onDispose {}
}

/** Somebody's shared screen by itself, and what's [over] it. */
@Composable
private fun SoloScreen(
    tether: Tether, room: Room, page: CallPage, shows: Shows, tile: Tile, zoom: Zoom, shape: Float?, corner: Float, modifier: Modifier,
    onTap: () -> Unit, over: @Composable BoxScope.() -> Unit = {},
) {
    // Its first picture takes a moment. Until then it would only be black, and maybe of another shape.
    var come by remember(tile.video) { mutableStateOf(tile.video?.let(Shown::has) == true) }
    val late by produceState(false, tile.video) {
        delay(1500)
        value = true
    }
    val there = come || late || tile.undecryptable
    val seen by animateFloatAsState(if (there) 1f else 0f, tween(250), label = "seen")
    zoom.LetsGo(shows.goes) { page.screen.lies(it(page.screen.place)) }
    Box(
        modifier.drawnAt(page.screen, corner, seen = there, Looks.still, { page.all.takeIf { !shows.goes } }, shape) {
            alpha = if (shows.taken(SCREEN)) 0f else seen
        }.background(Color.Black),
    ) {
        TileView(tether, room, tile, Modifier.fillMaxSize().zooms(zoom, shape, onTap), zoom = { zoom.scale }) { come = true }
        over()
    }
}

/** Somebody's shared screen, as large as there's room, and whose it is. */
@Composable
private fun SharedScreen(
    tether: Tether, room: Room, page: CallPage, shows: Shows, tile: Tile, owner: String, sounds: List<Tile>, modifier: Modifier,
    onVolume: OnVolume, onFull: () -> Unit,
) {
    val low = sideways()
    val zoom = remember(tile.key) { Zoom() }
    val shape = videoShape(room, tile.video) ?: (16 / 9f)
    Column(modifier.padding(horizontal = 8.dp), Arrangement.spacedBy(9.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        SoloScreen(tether, room, page, shows, tile, zoom, shape, 14f, Modifier.weight(1f, fill = false).aspectRatio(shape), onFull) {
            if (low) {
                Row(Modifier.align(Alignment.BottomEnd).padding(8.dp), Arrangement.spacedBy(8.dp)) {
                    VolumeButton(sounds, onVolume)
                    FullButton(onClick = onFull)
                }
            }
        }
        if (!low) {
            val down = remember { floatArrayOf(0f) }
            Row(
                // It goes along with the lower edge of what's over it, as long as that's this one.
                Modifier.graphicsLayer {
                    if (!shows.goes) down[0] = page.screen.below
                    alpha = page.strip.line.come
                    translationY = down[0] * density
                }.fillMaxWidth().padding(horizontal = 4.dp),
                Arrangement.spacedBy(9.dp), Alignment.CenterVertically,
            ) {
                Avatar(owner, 24.dp, rememberPicture(tether, tile.userId))
                Text(
                    "$owner is sharing", Modifier.weight(1f), style = look(14.0, FontWeight.SemiBold), maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                VolumeButton(sounds, onVolume)
                FullButton(onClick = onFull)
            }
        }
    }
}

@Composable
internal fun FullButton(modifier: Modifier = Modifier, onClick: () -> Unit) =
    Chip(Sign.Maximize2, modifier.clickable(role = Role.Button, onClick = onClick), "Full Screen")

/** Somebody's screen on the whole display. It can be pulled away, as a picture from a chat can. */
@Composable
private fun AnimatedVisibilityScope.FullDisplay(
    tether: Tether,
    call: Call,
    room: Room,
    page: CallPage,
    shows: Shows,
    tile: Tile,
    sounds: List<Tile>,
    shown: Boolean,
    onTap: () -> Unit,
    onVolume: OnVolume,
    buttons: @Composable () -> Unit,
    onDone: () -> Unit,
) {
    val microphone by call.microphone.collectAsStateWithLifecycle()
    val zoom = remember(tile.key) { Zoom() }
    val solo = page.screen
    val density = LocalDensity.current.density
    val done by rememberUpdatedState(onDone)
    DisposableEffect(shows.goes) {
        if (!shows.goes) {
            shows.takesOver()
            // Nobody else's camera is watched meanwhile. Afterwards it takes a moment until the next picture comes.
            Shown.keep()
        }
        onDispose { if (shows.goes) Shown.forget() }
    }
    Box(
        Modifier.fillMaxSize().pulls(!zoom.zoomed && !shows.goes, { solo.pull(it / density) }) { thrown ->
            val speed = Offset(thrown.x, thrown.y) / density
            val goes = goesAway(solo.pulled.y, speed.y, 96f)
            solo.letGo(speed)
            if (goes) done()
        },
    ) {
        SoloScreen(tether, room, page, shows, tile, zoom, videoShape(room, tile.video), 0f, Modifier.fillMaxSize(), onTap)
        // Those from before go first.
        Box(Modifier.fillMaxSize().animateEnterExit(fadeIn(tween(200, 120)), ExitTransition.None)) {
            UpTo(1.35f) {
                Row(
                    Modifier.fillMaxWidth().safeDrawingPadding().padding(start = 16.dp, end = 16.dp, top = 12.dp), Arrangement.spacedBy(8.dp),
                    Alignment.CenterVertically,
                ) {
                    Box(Modifier.weight(1f)) { Appearing(shown) { VolumeButton(sounds, onVolume) } }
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
}

@Composable
private fun Appearing(shown: Boolean, modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    AnimatedVisibility(shown, modifier, enter = fadeIn(), exit = fadeOut()) { content() }
