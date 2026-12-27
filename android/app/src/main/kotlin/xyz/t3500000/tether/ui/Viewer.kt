package xyz.t3500000.tether.ui

import android.graphics.SurfaceTexture
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.view.Surface
import android.view.TextureView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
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
import xyz.t3500000.tether.Outgoing
import xyz.t3500000.tether.StoredSource
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.Inked
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.Slide
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.saysWhere
import xyz.t3500000.tether.look.written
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
    WholeScreen(onClose) {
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
                    VideoPage(client, attachment, page == pager.settledPage, atOnce = page == first, bars && pull == 0f) { bars = it }
                } else {
                    PicturePage(client, attachment, page == pager.settledPage, onZoomed = { zoomed = it }) { bars = !bars }
                }
            }
            val sight = sights.getOrNull(pager.currentPage) ?: return@Box
            val message = sight.message
            Over(
                bars && pull == 0f,
                message?.let { if (it.outgoing) "You" else it.senderUsername },
                message?.let { "${dayName(context, it.sentAt)}, ${clockTime(it.sentAt)}" },
                onClose,
            ) {
                SignButton("Save", Sign.Download) { onSave(listOf(sight.attachment)) }
                SignButton("Share", Sign.Share2, enabled = !sharing) {
                    scope.launch {
                        sharing = true
                        runCatching { Files.share(context, client, listOf(sight.attachment)) }.onFailure { toast(context, "Couldn't share it.") }
                        sharing = false
                    }
                }
                if (onForward != null && message != null) SignButton("Forward", Sign.Forward) { onForward(message) }
            }
            val caption = sight.attachment.caption
            // A video has its own things down there.
            Under(bars && pull == 0f && caption != null && !sight.attachment.mime.startsWith("video/")) {
                Text(caption.orEmpty(), Modifier.fillMaxWidth().heightIn(max = 160.dp).verticalScroll(rememberScrollState()), Shade.ink, style = captionWords)
            }
        }
    }
}

/** Pulled this far and let go, it closes. */
private val PULL_TO_CLOSE = 96.dp

private val nameWords = look(16.0, FontWeight.Bold)
private val dateWords = look(12.5)
private val captionWords = look(15.0).written
private val clockWords = look(12.5, FontWeight.Medium).copy(fontFeatureSettings = "tnum")
private val problemWords = look(15.0)

// Behind words on a picture. It's still dark enough where the words end.
private val dark = Color.Black.copy(alpha = 0.75f)
private val half = Color.Black.copy(alpha = 0.55f)

/** The edges of the screen, also while the phone's own bars are hidden: what goes with them doesn't jump. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun edges() = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout)

/** Over it: the way back, what it is, and what can be done with it. */
@Composable
private fun BoxScope.Over(shown: Boolean, name: String?, detail: String?, onClose: () -> Unit, actions: @Composable RowScope.() -> Unit = {}) {
    AnimatedVisibility(shown, Modifier.align(Alignment.TopCenter), enter = fadeIn(tween(150)), exit = fadeOut(tween(150))) {
        Inked(Shade.ink) {
            Row(
                Modifier.fillMaxWidth().background(Brush.verticalGradient(0f to dark, 0.6f to half, 1f to Color.Transparent))
                    .windowInsetsPadding(edges().only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                    .padding(start = 6.dp, end = 6.dp, top = 6.dp, bottom = 24.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SignButton("Close", Sign.ArrowLeft, across = 23.dp, onClick = onClose)
                Column(Modifier.weight(1f).padding(horizontal = 6.dp).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(1.dp)) {
                    name?.let { Text(it, style = nameWords, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    detail?.let { Text(it, color = Shade.dim, style = dateWords, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                }
                actions()
            }
        }
    }
}

/** Under it, on the same dark as what's over it. */
@Composable
private fun BoxScope.Under(shown: Boolean, content: @Composable ColumnScope.() -> Unit) {
    AnimatedVisibility(shown, Modifier.align(Alignment.BottomCenter), enter = fadeIn(tween(150)), exit = fadeOut(tween(150))) {
        Column(
            Modifier.fillMaxWidth().background(Brush.verticalGradient(0f to Color.Transparent, 0.4f to half, 1f to dark))
                .windowInsetsPadding(edges().only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
                .padding(start = 20.dp, end = 20.dp, top = 28.dp, bottom = 14.dp),
            Arrangement.spacedBy(6.dp),
            content = content,
        )
    }
}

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

/** One picture. Starts with the chat's copy, then a sharper one. */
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
    val zoom = remember { Zoom() }
    // Swiped away from: back to its whole size.
    LaunchedEffect(current) { if (!current) zoom.reset() }
    LaunchedEffect(zoom.zoomed, current) { if (current) onZoomed(zoom.zoomed) }
    val picture = large ?: small
    if (picture == null) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            if (failed) Text("Couldn't load this picture.", color = Shade.dim, style = problemWords)
            else FetchRing(rememberFetched(client, attachment), color = Shade.ink)
        }
        return
    }
    val moving = if (current) rememberMoving(client, attachment, 4096) else null
    Image(
        moving ?: remember(picture) { BitmapPainter(picture) }, attachment.spoken, Modifier.fillMaxSize().zooms(zoom, picture.width / picture.height.toFloat(), onTap),
        contentScale = ContentScale.Fit,
    )
}

/** One video: its first frame until it plays, which the one that was tapped does at once. */
@Composable
private fun VideoPage(
    client: TetherClient, attachment: Attachment, current: Boolean, atOnce: Boolean, bars: Boolean, onBars: (Boolean) -> Unit,
) {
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
        VideoPlayer(ready, bars, attachment.caption, onBars) { film = null; wanted = false; failed = true }
        return
    }
    val watched = Modifier.semantics { onClick("play") { wanted = true; true } }
    Box(
        Modifier.fillMaxSize().then(watched).clickable(interactionSource = null, indication = null) { onBars(!bars) },
        contentAlignment = Alignment.Center,
    ) {
        poster?.let { Image(it, attachment.caption ?: "Video", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
        when {
            failed -> Column(
                Modifier.background(Color.Black.copy(alpha = 0.55f), RoundedCornerShape(14.dp)).padding(horizontal = 18.dp, vertical = 14.dp),
                Arrangement.spacedBy(10.dp),
                Alignment.CenterHorizontally,
            ) {
                Text("Couldn't play this video.", color = Shade.ink, style = problemWords)
                QuietButton("Try Again", small = true) { wanted = true }
            }
            wanted -> FetchRing(rememberFetched(client, attachment), color = Shade.ink)
            else -> PlayButton(false) { wanted = true }
        }
    }
}

/** In the middle of a video: plays it, or stops it for a while. */
@Composable
private fun PlayButton(playing: Boolean, onClick: () -> Unit) {
    Box(
        Modifier.size(72.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.55f)).clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        // The middle of the sign for it isn't where it looks to be.
        Icon(if (playing) Sign.Pause else Sign.Play, if (playing) "Pause" else "Play", if (playing) Modifier else Modifier.offset(x = 2.dp), Shade.ink, 30.dp)
    }
}

/** One picked thing, big, before it's sent. A video plays, as it will once sent; one that won't shows its first frame. */
@Composable
fun PickedPreview(item: Outgoing, onDone: () -> Unit) {
    var unplayable by remember(item) { mutableStateOf(false) }
    val video = item.mime.startsWith("video/")
    WholeScreen(onDone) {
        var bars by remember { mutableStateOf(true) }
        SystemBars(bars)
        Box(Modifier.fillMaxSize().background(Color.Black), Alignment.Center) {
            val preview = item.preview
            when {
                video && !unplayable -> VideoPlayer(remember(item) { StoredSource(item.file) }, bars, null, { bars = it }) { unplayable = true }
                preview != null -> {
                    val zooms = Modifier.zooms(remember(item) { Zoom() }, preview.width / preview.height.toFloat()) { bars = !bars }
                    Image(preview, item.name, Modifier.fillMaxSize().then(zooms), contentScale = ContentScale.Fit)
                    if (video) PlayMark()
                }
                else -> Text(item.name, Modifier.padding(24.dp), Shade.dim, style = problemWords)
            }
            Over(bars, item.name, null, onDone)
        }
    }
}

/** Plays [film] and closes it after, with what it needs over it. */
@Composable
private fun VideoPlayer(film: MediaDataSource, bars: Boolean, caption: String?, onBars: (Boolean) -> Unit, onError: () -> Unit) {
    val player = remember { MediaPlayer() }
    var ready by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf(false) }
    var shape by remember { mutableFloatStateOf(16f / 9f) }
    var position by remember { mutableIntStateOf(0) }
    var view by remember { mutableStateOf<TextureView?>(null) }
    val failed by rememberUpdatedState(onError)
    val setBars by rememberUpdatedState(onBars)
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
            // To watch it again, or go.
            setBars(true)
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
    var touched by remember { mutableIntStateOf(0) }
    val aloud = readAloud()
    // Out of its way, unless something there was just touched.
    LaunchedEffect(playing, bars, touched) {
        if (!playing || !bars || aloud) return@LaunchedEffect
        delay(BARS_STAY)
        setBars(false)
    }
    val watched = Modifier.semantics {
        contentDescription = caption ?: "Video"
        onClick(if (playing) "pause" else "play") { setPlaying(!playing); true }
    }
    Box(Modifier.fillMaxSize().then(watched).clickable(interactionSource = null, indication = null) { onBars(!bars) }, Alignment.Center) {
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
        AnimatedVisibility(bars && ready, enter = fadeIn(tween(150)), exit = fadeOut(tween(150))) {
            PlayButton(playing) { setPlaying(!playing) }
        }
        Under(bars) {
            caption?.let { Text(it, color = Shade.ink, style = captionWords, maxLines = 3, overflow = TextOverflow.Ellipsis) }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                val length = if (ready) player.duration.coerceAtLeast(1) else 1
                val whole = formatDuration(length.toLong())
                val at = position.toFloat().coerceIn(0f, length.toFloat())
                fun move(to: Float) {
                    if (!ready) return
                    touched++
                    position = to.toInt()
                    // To the very spot: the plain seek goes to the whole picture before it, and
                    // screen recordings can have one at the start only.
                    player.seekTo(position.toLong(), MediaPlayer.SEEK_CLOSEST)
                }
                Text(formatDuration(position.toLong()), Modifier.clearAndSetSemantics {}, Shade.ink, style = clockWords)
                Slide(
                    at, remember(length) { 0f..length.toFloat() }, "Where it's at",
                    Modifier.weight(1f)
                        .saysWhere(at / length, playing, { "${formatDuration((it * length).toLong())} of $whole" }) { move(it * length) },
                    Shade.ink,
                ) { move(it) }
                Text(whole, Modifier.clearAndSetSemantics {}, Shade.ink, style = clockWords)
            }
        }
    }
}

/** How long a video leaves what's over it there. */
private const val BARS_STAY = 2500L
