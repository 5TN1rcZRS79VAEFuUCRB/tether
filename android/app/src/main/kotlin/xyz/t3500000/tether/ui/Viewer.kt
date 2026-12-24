package xyz.t3500000.tether.ui

import android.graphics.SurfaceTexture
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.view.Surface
import android.view.TextureView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animate
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Forward
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlin.math.abs
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.CoreSource
import xyz.t3500000.tether.Files
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.toast

/** A picture or video, and the message it came in (none for a link's). */
class Sight(val attachment: Attachment, val message: Message? = null)

/** Shows one on the whole screen, from anywhere in a chat. */
val LocalViewer = staticCompositionLocalOf<(Sight) -> Unit> { {} }

/** Small enough to be shown here, rather than only saved. */
internal val Attachment.viewable: Boolean
    get() = mime.startsWith("image/") && size < INLINE_LIMIT || mime.startsWith("video/")

/** What screen readers call a picture or video: its own name is seldom one. */
internal val Attachment.spoken: String
    get() = caption ?: if (mime.startsWith("video/")) "Video" else "Photo"

/** What there is to look at in these messages, in their order. */
internal fun sightsIn(messages: List<Message>): List<Sight> = messages.mapNotNull { message ->
    (message.body as? xyz.t3500000.tether.core.MessageBody.Attachment)?.attachment?.takeIf { it.viewable }?.let { Sight(it, message) }
}

/**
 * Pictures and videos on the whole screen: swipe sideways for the others,
 * pull one up or down to close it, and tap to hide everything else.
 */
@Composable
fun Viewer(
    client: TetherClient,
    sights: List<Sight>,
    start: Sight,
    onSave: (List<Attachment>) -> Unit,
    /** Send it on to another chat. */
    onForward: ((Message) -> Unit)? = null,
    onClose: () -> Unit,
) {
    val first = remember { sights.indexOfFirst { it.message?.id == start.message?.id && it.attachment.blobId == start.attachment.blobId }.coerceAtLeast(0) }
    val pager = rememberPagerState(first) { sights.size }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var sharing by remember { mutableStateOf(false) }
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        var bars by remember { mutableStateOf(true) }
        var zoomed by remember { mutableStateOf(false) }
        /** How far it's been pulled up or down, on its way out. */
        var pull by remember { mutableFloatStateOf(0f) }
        val far = with(LocalDensity.current) { PULL_TO_CLOSE.toPx() }
        SystemBars(bars)
        Box(
            Modifier.fillMaxSize().background(Color.Black.copy(alpha = 1f - (abs(pull) / (far * 3)).coerceIn(0f, 0.7f)))
                .draggable(
                    rememberDraggableState { pull += it },
                    Orientation.Vertical,
                    enabled = !zoomed,
                    onDragStopped = {
                        if (abs(pull) > far) onClose() else animate(pull, 0f) { at, _ -> pull = at }
                    },
                ),
        ) {
            HorizontalPager(
                pager,
                Modifier.fillMaxSize().graphicsLayer { translationY = pull },
                pageSpacing = 16.dp,
                userScrollEnabled = !zoomed,
            ) { page ->
                val attachment = sights[page].attachment
                if (attachment.mime.startsWith("video/")) {
                    VideoPage(client, attachment, page == pager.settledPage, atOnce = page == first, bars) { bars = !bars }
                } else {
                    PicturePage(client, attachment, page == pager.settledPage, onZoomed = { zoomed = it }) { bars = !bars }
                }
            }
            val sight = sights.getOrNull(pager.currentPage) ?: return@Box
            AnimatedVisibility(bars && pull == 0f, Modifier.align(Alignment.TopCenter), enter = fadeIn(), exit = fadeOut()) {
                Row(
                    Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.7f), Color.Transparent)))
                        .safeDrawingPadding().padding(start = 4.dp, end = 4.dp, top = 4.dp, bottom = 24.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClose) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Close", tint = Color.White) }
                    Column(Modifier.weight(1f).padding(horizontal = 4.dp)) {
                        sight.message?.let { message ->
                            Text(
                                if (message.outgoing) "You" else message.senderUsername,
                                color = Color.White,
                                style = MaterialTheme.typography.titleSmall,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                "${dayName(context, message.sentAt)}, ${clockTime(message.sentAt)}",
                                color = Color.White.copy(alpha = 0.8f),
                                style = MaterialTheme.typography.bodySmall,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    IconButton({ onSave(listOf(sight.attachment)) }) { Icon(Icons.Outlined.FileDownload, "Save", tint = Color.White) }
                    IconButton({
                        if (!sharing) scope.launch {
                            sharing = true
                            runCatching { Files.share(context, client, listOf(sight.attachment)) }.onFailure { toast(context, "Couldn't share it.") }
                            sharing = false
                        }
                    }) { Icon(Icons.Outlined.Share, "Share", tint = Color.White) }
                    if (onForward != null && sight.message != null) {
                        IconButton({ onForward(sight.message) }) { Icon(Icons.AutoMirrored.Outlined.Forward, "Forward", tint = Color.White) }
                    }
                }
            }
            val caption = sight.attachment.caption
            // A video has its own things down there.
            val video = sight.attachment.mime.startsWith("video/")
            AnimatedVisibility(bars && pull == 0f && caption != null && !video, Modifier.align(Alignment.BottomCenter), enter = fadeIn(), exit = fadeOut()) {
                Text(
                    caption.orEmpty(),
                    Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.7f))))
                        .safeDrawingPadding().heightIn(max = 160.dp).verticalScroll(rememberScrollState())
                        .padding(start = 20.dp, end = 20.dp, top = 24.dp, bottom = 16.dp),
                    color = Color.White,
                )
            }
        }
    }
}

/** Pulled this far and let go, it closes. */
private val PULL_TO_CLOSE = 96.dp

/** The phone's own bars: light on the dark, and gone with everything else. */
@Composable
private fun SystemBars(shown: Boolean) {
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window ?: return
    LaunchedEffect(shown) {
        val bars = WindowCompat.getInsetsController(window, window.decorView)
        bars.isAppearanceLightStatusBars = false
        bars.isAppearanceLightNavigationBars = false
        bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (shown) bars.show(WindowInsetsCompat.Type.systemBars()) else bars.hide(WindowInsetsCompat.Type.systemBars())
    }
}

/**
 * One picture: pinch or double-tap to zoom, drag to look around. Starts with
 * the chat's copy, then a sharper one.
 */
@Composable
private fun PicturePage(client: TetherClient, attachment: Attachment, current: Boolean, onZoomed: (Boolean) -> Unit, onTap: () -> Unit) {
    val small = rememberSmall(client, attachment)
    var failed by remember(attachment.fileId) { mutableStateOf(false) }
    val large by produceState<ImageBitmap?>(null, attachment.fileId) {
        value = keepTrying {
            val bytes = Fetched.get(client, attachment)
            withContext(Dispatchers.Default) { decode(bytes, 4096)?.asImageBitmap() }
        }
        failed = value == null
    }
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(current) {
        // Swiped away from: back to its whole size.
        if (!current) { scale = 1f; offset = Offset.Zero }
    }
    LaunchedEffect(scale > 1f, current) { if (current) onZoomed(scale > 1f) }
    val picture = large ?: small
    if (picture == null) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            if (failed) Text("Couldn't load this picture.", color = Color.White)
            else FetchRing(rememberFetched(client, attachment))
        }
        return
    }
    val moving = if (current) rememberMoving(client, attachment, 4096) else null
    Image(
        moving ?: remember(picture) { BitmapPainter(picture) },
        attachment.spoken,
        Modifier
            .fillMaxSize()
            .pointerInput(Unit) {
                detectTapGestures(
                    onTap = { onTap() },
                    onDoubleTap = { at ->
                        val (from, wasAt) = scale to offset
                        val to = if (from > 1f) 1f else 2.5f
                        // Into where it was tapped.
                        val goal = if (from > 1f) Offset.Zero else Offset(size.width / 2f - at.x, size.height / 2f - at.y) * (to - 1f)
                        scope.launch {
                            animate(0f, 1f) { part, _ ->
                                scale = from + (to - from) * part
                                offset = wasAt + (goal - wasAt) * part
                            }
                        }
                    },
                )
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    // A finger is never quite still: only past this does it move anything.
                    var moved = Offset.Zero
                    var pinched = 1f
                    var moving = false
                    do {
                        val event = awaitPointerEvent()
                        val pan = event.calculatePan()
                        val zoom = event.calculateZoom()
                        moved += pan
                        pinched *= zoom
                        val several = event.changes.count { it.pressed } > 1
                        if (!moving && (several || scale > 1f)) {
                            moving = moved.getDistance() > viewConfiguration.touchSlop || abs(pinched - 1f) > 0.03f
                        }
                        if (moving) {
                            scale = (scale * zoom).coerceIn(1f, 8f)
                            // Kept within the picture's edges.
                            val (x, y) = size.width * (scale - 1) / 2 to size.height * (scale - 1) / 2
                            offset = Offset((offset.x + pan.x).coerceIn(-x, x), (offset.y + pan.y).coerceIn(-y, y))
                        }
                        // Two fingers never turn the page or close it.
                        if (moving || several) event.changes.forEach { if (it.positionChanged()) it.consume() }
                    } while (event.changes.any { it.pressed })
                }
            }
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
                translationX = offset.x
                translationY = offset.y
            },
        contentScale = ContentScale.Fit,
    )
}

/** One video: its first frame until it plays, which the one that was tapped does at once. */
@Composable
private fun VideoPage(client: TetherClient, attachment: Attachment, current: Boolean, atOnce: Boolean, bars: Boolean, onTap: () -> Unit) {
    var wanted by remember { mutableStateOf(atOnce) }
    var failed by remember { mutableStateOf(false) }
    var film by remember { mutableStateOf<MediaDataSource?>(null) }
    val poster = rememberPoster(client, attachment)
    LaunchedEffect(current, wanted) {
        if (!current) {
            film = null
            if (!atOnce) wanted = false
        } else if (wanted && film == null) {
            failed = false
            try {
                film = CoreSource(client.openAttachment(attachment))
            } catch (cancelled: CancellationException) {
                // Swiped on before it was here.
                throw cancelled
            } catch (_: Throwable) {
                failed = true
                wanted = false
            }
        }
    }
    // Come back to later, it waits for a tap.
    DisposableEffect(current) { onDispose { if (current) wanted = false } }
    val ready = film
    if (ready != null) {
        VideoPlayer(ready, bars, attachment.caption, onTap) { film = null; wanted = false; failed = true }
        return
    }
    Box(
        Modifier.fillMaxSize().clickable(interactionSource = null, indication = null, onClick = onTap),
        contentAlignment = Alignment.Center,
    ) {
        poster?.let { Image(it, attachment.caption ?: "Video", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
        when {
            failed -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text("Couldn't play this video.", color = Color.White)
                TextButton({ wanted = true }) { Text("Try Again") }
            }
            wanted -> FetchRing(rememberFetched(client, attachment))
            else -> Box(Modifier.clickable(onClickLabel = "play it") { wanted = true }.semantics { contentDescription = "Play" }) { PlayMark(72.dp) }
        }
    }
}

/** A video on the whole screen, by itself: one that's about to be sent. */
@Composable
internal fun VideoScreen(film: MediaDataSource, onError: () -> Unit, onClose: () -> Unit) {
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        var bars by remember { mutableStateOf(true) }
        SystemBars(bars)
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            VideoPlayer(film, bars, null, { bars = !bars }, onError)
            if (bars) IconButton(onClose, Modifier.safeDrawingPadding().padding(4.dp)) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, "Close", tint = Color.White)
            }
        }
    }
}

/** Plays [film] and closes it after, with what it needs at the bottom. */
@Composable
private fun VideoPlayer(film: MediaDataSource, bars: Boolean, caption: String?, onTap: () -> Unit, onError: () -> Unit) {
    val player = remember { MediaPlayer() }
    var ready by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf(false) }
    var shape by remember { mutableFloatStateOf(16f / 9f) }
    var position by remember { mutableIntStateOf(0) }
    var view by remember { mutableStateOf<TextureView?>(null) }
    val failed by rememberUpdatedState(onError)
    val context = LocalContext.current
    fun setPlaying(on: Boolean) {
        if (!ready || on == playing) return
        if (on) {
            Playback.claim(player) { setPlaying(false) }
            // One without sound leaves the music alone.
            if (player.trackInfo.any { it.trackType == MediaPlayer.TrackInfo.MEDIA_TRACK_TYPE_AUDIO }) {
                Sound.take(context) { setPlaying(false) }
            }
            player.start()
        } else {
            player.pause()
            Sound.giveBack()
        }
        playing = on
    }
    DisposableEffect(Unit) {
        // Stops a voice message that's playing, and gives way to the next one.
        Playback.claim(player) { setPlaying(false) }
        player.setOnVideoSizeChangedListener { _, width, height -> if (width > 0 && height > 0) shape = width.toFloat() / height }
        player.setOnPreparedListener { ready = true; setPlaying(true) }
        player.setOnCompletionListener {
            Sound.giveBack()
            playing = false
            position = player.duration.coerceAtLeast(0)
        }
        player.setOnErrorListener { _, _, _ -> failed(); true }
        runCatching { player.setDataSource(film); player.prepareAsync() }.onFailure { failed() }
        onDispose {
            setPlaying(false)
            ready = false
            Playback.release(player)
            player.release()
        }
    }
    LaunchedEffect(playing) {
        view?.keepScreenOn = playing
        while (playing && ready) {
            position = player.currentPosition
            delay(250)
        }
    }
    Box(Modifier.fillMaxSize().clickable(interactionSource = null, indication = null, onClick = onTap), contentAlignment = Alignment.Center) {
        AndroidView(
            { context ->
                TextureView(context).apply {
                    view = this
                    surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                        private var surface: Surface? = null

                        override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
                            surface = Surface(texture).also { runCatching { player.setSurface(it) } }
                        }

                        override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) {}
                        override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {}

                        // The phone locked, or another app came up.
                        override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
                            runCatching { setPlaying(false); player.setSurface(null) }
                            surface?.release()
                            return true
                        }
                    }
                }
            },
            Modifier.aspectRatio(shape),
        )
        AnimatedVisibility(bars, Modifier.align(Alignment.BottomCenter), enter = fadeIn(), exit = fadeOut()) {
            Column(
                Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.7f))))
                    .safeDrawingPadding().padding(start = 12.dp, end = 20.dp, top = 24.dp, bottom = 8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                caption?.let { Text(it, Modifier.padding(start = 8.dp), color = Color.White, maxLines = 3, overflow = TextOverflow.Ellipsis) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton({ setPlaying(!playing) }) {
                        Icon(
                            if (playing) Icons.Default.Pause else Icons.Default.PlayArrow,
                            if (playing) "Pause" else "Play",
                            Modifier.size(32.dp),
                            tint = Color.White,
                        )
                    }
                    val length = if (ready) player.duration.coerceAtLeast(1) else 1
                    Slider(
                        position.toFloat().coerceIn(0f, length.toFloat()),
                        {
                            if (ready) {
                                position = it.toInt()
                                // To the very spot: the plain seek goes to the whole picture before it, and
                                // screen recordings can have one at the start only.
                                player.seekTo(position.toLong(), MediaPlayer.SEEK_CLOSEST)
                            }
                        },
                        Modifier.weight(1f).padding(horizontal = 8.dp),
                        valueRange = 0f..length.toFloat(),
                        colors = SliderDefaults.colors(
                            thumbColor = Color.White, activeTrackColor = Color.White, inactiveTrackColor = Color.White.copy(alpha = 0.3f),
                        ),
                    )
                    Text(
                        "${formatDuration(position.toLong())} / ${formatDuration(length.toLong())}",
                        color = Color.White,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
            }
        }
    }
}
