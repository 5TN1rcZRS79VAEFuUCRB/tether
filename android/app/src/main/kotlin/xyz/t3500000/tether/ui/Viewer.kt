package xyz.t3500000.tether.ui

import android.graphics.SurfaceTexture
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.view.Surface
import android.view.TextureView
import android.view.WindowManager
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionOnScreen
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import xyz.t3500000.tether.CoreSource
import xyz.t3500000.tether.Files
import xyz.t3500000.tether.Outgoing
import xyz.t3500000.tether.StoredSource
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.Flight
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.Inked
import xyz.t3500000.tether.look.LocalOrigins
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.Playhead
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.Slide
import xyz.t3500000.tether.look.drawn
import xyz.t3500000.tether.look.goesAway
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.pulls
import xyz.t3500000.tether.look.saysWhere
import xyz.t3500000.tether.look.shown
import xyz.t3500000.tether.look.written
import xyz.t3500000.tether.toast

/** A picture or video, and the message it came in (none for a link's). */
class Sight(val attachment: Attachment, val message: Message? = null) {
    /** The same for its place in a chat as on the whole screen. */
    internal val id = "${message?.id} ${attachment.fileId}"
}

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
 * pull one up or down to close it, and tap to hide everything else. One grows
 * out of its place on the page it's opened from, and goes back into it.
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
    val under = LocalView.current
    val origins = LocalOrigins.current
    val density = LocalDensity.current
    val zooms = remember { mutableMapOf<Int, Zoom>() }
    /** Between the whole screen and this one's place, if both are to be seen. */
    fun Flight.aim(sight: Sight) {
        val picture = atHand(sight.attachment)
        origin = if (picture != null) origins.find(sight.id) else null
        wide = if (picture != null) picture.width / picture.height.toFloat() else 1f
    }
    val flight = remember { Flight(Looks.still, density.density).apply { aim(sights[first]) } }
    DisposableEffect(Unit) { onDispose { origins.away = null } }
    fun close(thrown: Velocity = Velocity.Zero) {
        if (flight.leaving) return
        if (Looks.still) return onClose()
        flight.aim(sights[pager.currentPage])
        val zoom = zooms[pager.currentPage]
        scope.launch {
            val from = zoom?.scale ?: 1f
            val at = zoom?.offset ?: Offset.Zero
            zoom?.reset()
            flight.leave(thrown, from, at)
            // It's to be seen in its place again before this goes.
            origins.away = null
            under.shown()
            onClose()
        }
    }
    WholeScreen(::close) {
        var bars by remember { mutableStateOf(true) }
        var zoomed by remember { mutableStateOf(false) }
        var at by remember { mutableStateOf(Offset.Zero) }
        val far = with(density) { PULL_TO_CLOSE.toPx() }
        /** Nothing has it out of the middle. */
        val rests by remember { derivedStateOf { flight.pulled == Offset.Zero && !flight.leaving } }
        SystemBars(bars)
        OverPage(flight)
        val window = LocalWindowInfo.current
        LaunchedEffect(Unit) {
            if (flight.arrived) return@LaunchedEffect
            // Its window gets the focus once that's on the screen. Until then only its place shows it.
            withTimeoutOrNull(300) { snapshotFlow { window.isWindowFocused }.first { it } }
            drawn()
            origins.away = sights[first].id
            flight.arrive()
        }
        // With another one, another place is empty.
        LaunchedEffect(pager.currentPage) { if (flight.arrived && !Looks.still) origins.away = sights[pager.currentPage].id }
        Box(
            Modifier.fillMaxSize().onPlaced { at = it.positionOnScreen() }.drawBehind { drawRect(Color.Black, alpha = flight.dark) }
                .pulls(!zoomed, flight::pull) { thrown ->
                    if (goesAway(flight.pulled.y, thrown.y, far)) close(thrown) else scope.launch { flight.letGo(thrown) }
                },
        ) {
            HorizontalPager(
                pager,
                Modifier.fillMaxSize().graphicsLayer { with(flight) { fly(at) } },
                pageSpacing = 16.dp,
                userScrollEnabled = !zoomed,
            ) { page ->
                val attachment = sights[page].attachment
                if (attachment.mime.startsWith("video/")) {
                    VideoPage(client, attachment, page == pager.settledPage, atOnce = page == first, flight, bars && rests) { bars = it }
                } else {
                    val zoom = remember { Zoom() }
                    DisposableEffect(zoom) {
                        zooms[page] = zoom
                        onDispose { zooms -= page }
                    }
                    PicturePage(client, attachment, page == pager.settledPage, zoom, flight, onZoomed = { zoomed = it }) { bars = !bars }
                }
            }
            val sight = sights.getOrNull(pager.currentPage) ?: return@Box
            val message = sight.message
            // They come with the dark.
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = flight.out; compositingStrategy = CompositingStrategy.ModulateAlpha }) {
                Over(
                    bars && rests,
                    message?.let { if (it.outgoing) "You" else it.senderUsername },
                    message?.let { "${dayName(context, it.sentAt)}, ${clockTime(it.sentAt)}" },
                    ::close,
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
                var said by remember { mutableStateOf(caption) }
                // A video has its own things down there.
                val says = caption != null && !sight.attachment.mime.startsWith("video/")
                if (says) said = caption
                Under(bars && rests && says) {
                    val scroll = remember(said) { ScrollState(0) }
                    Text(
                        said.orEmpty(), Modifier.melts(said).fillMaxWidth().heightIn(max = 160.dp).verticalScroll(scroll),
                        Shade.ink, style = captionWords,
                    )
                }
            }
        }
    }
}

/** Pulled this far and let go, it closes. */
private val PULL_TO_CLOSE = 96.dp

/** This window neither comes nor goes in a way of its own while a picture does, and what's under it is to be seen meanwhile. */
@Composable
private fun OverPage(flight: Flight) {
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window ?: return
    val usual = remember { window.attributes.windowAnimations }
    val flies = !flight.arrived
    DisposableEffect(flies) {
        if (!Looks.still) window.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
        window.setWindowAnimations(if (flies) 0 else usual)
        // On its way back, a finger already reaches the page.
        if (flight.leaving) window.addFlags(WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE)
        onDispose {}
    }
}

private val nameWords = look(16.0, FontWeight.Bold)
private val dateWords = look(12.5)
private val captionWords = look(15.0).written
private val clockWords = look(12.5, FontWeight.Medium).copy(fontFeatureSettings = "tnum")
private val problemWords = look(15.0)

// Behind words on a picture. It's still dark enough where the words end.
private val dark = Color.Black.copy(alpha = 0.75f)
private val half = Color.Black.copy(alpha = 0.55f)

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
                Column(
                    Modifier.weight(1f).melts(name to detail).padding(horizontal = 6.dp).semantics(mergeDescendants = true) {},
                    Arrangement.spacedBy(1.dp),
                ) {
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

/** One picture. Starts with the chat's copy, then a sharper one, once nothing moves. */
@Composable
private fun PicturePage(
    client: TetherClient, attachment: Attachment, current: Boolean, zoom: Zoom, flight: Flight, onZoomed: (Boolean) -> Unit, onTap: () -> Unit,
) {
    val small = remember(attachment.fileId) { atHand(attachment) } ?: rememberSmall(client, attachment)
    var failed by remember(attachment.fileId) { mutableStateOf(false) }
    val large by produceState<ImageBitmap?>(null, attachment.fileId, flight.arrived) {
        if (!flight.arrived || value != null) return@produceState
        value = keepTrying {
            val bytes = Fetched.get(client, attachment)
            withContext(Dispatchers.Default) { decode(bytes, 4096)?.asImageBitmap()?.also { it.prepareToDraw() } }
        }
        failed = value == null
    }
    // Swiped away from: back to its whole size.
    LaunchedEffect(current) { if (!current) zoom.reset() }
    LaunchedEffect(zoom.zoomed, current) { if (current) onZoomed(zoom.zoomed) }
    val picture = large ?: small
    var arrived by remember { mutableStateOf(flight.arrived) }
    if (flight.arrived) arrived = true
    val moving = if (current && arrived) rememberMoving(client, attachment, 4096) else null
    Box(Modifier.fillMaxSize().melts((picture == null) to failed), Alignment.Center) {
        if (picture != null) {
            Image(
                moving ?: remember(picture) { BitmapPainter(picture) }, attachment.spoken,
                Modifier.fillMaxSize().zooms(zoom, picture.width / picture.height.toFloat(), onTap), contentScale = ContentScale.Fit,
            )
        } else if (failed) {
            Text("Couldn't load this picture.", color = Shade.dim, style = problemWords)
        } else {
            FetchRing(rememberFetched(client, attachment), color = Shade.ink)
        }
    }
}

/** One video: its first frame until it plays, which the one that was tapped does at once. */
@Composable
private fun VideoPage(
    client: TetherClient, attachment: Attachment, current: Boolean, atOnce: Boolean, flight: Flight, bars: Boolean, onBars: (Boolean) -> Unit,
) {
    var wanted by remember { mutableStateOf(atOnce) }
    var failed by remember { mutableStateOf(false) }
    var film by remember { mutableStateOf<MediaDataSource?>(null) }
    val poster = rememberPoster(client, attachment)
    LaunchedEffect(current, wanted, flight.arrived) {
        if (!flight.arrived) return@LaunchedEffect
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
    /** The film shows something itself, so its first picture isn't needed under it any more. */
    var rolling by remember { mutableStateOf(false) }
    val ready = film
    if (ready == null) rolling = false
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        val still = @Composable { modifier: Modifier -> poster?.let { Image(it, null, modifier.fillMaxSize(), contentScale = ContentScale.Fit) } }
        if (!rolling) still(Modifier)
        if (ready != null) {
            VideoPlayer(ready, bars, attachment.caption, onBars, { rolling = true }) { film = null; wanted = false; failed = true }
            // That's what it is in its place, too.
            if (flight.leaving) still(Modifier.graphicsLayer { alpha = 1 - flight.out })
        } else {
            val watched = Modifier.semantics { contentDescription = attachment.spoken; onClick("play") { wanted = true; true } }
            Box(Modifier.fillMaxSize().then(watched).clickable(interactionSource = null, indication = null) { onBars(!bars) })
        }
        Box(Modifier.melts(listOf(failed, flight.arrived, ready == null, wanted)), Alignment.Center) {
            when {
                failed -> Column(
                    Modifier.background(Color.Black.copy(alpha = 0.55f), RoundedCornerShape(14.dp)).padding(horizontal = 18.dp, vertical = 14.dp),
                    Arrangement.spacedBy(10.dp),
                    Alignment.CenterHorizontally,
                ) {
                    Text("Couldn't play this video.", color = Shade.ink, style = problemWords)
                    QuietButton("Try Again", small = true) { wanted = true }
                }
                // The sign on it goes while it grows.
                !flight.arrived -> Box(Modifier.fillMaxSize().graphicsLayer { with(flight) { goes() } }, Alignment.Center) { PlayMark() }
                ready != null -> Unit
                wanted -> FetchRing(rememberFetched(client, attachment), color = Shade.ink)
                else -> PlayButton(false) { wanted = true }
            }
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
private fun VideoPlayer(
    film: MediaDataSource, bars: Boolean, caption: String?, onBars: (Boolean) -> Unit, onRolling: () -> Unit = {}, onError: () -> Unit,
) {
    val player = remember { MediaPlayer() }
    var ready by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf(false) }
    var shape by remember { mutableFloatStateOf(16f / 9f) }
    /** Where it's at, in milliseconds, for the next picture of its slider. */
    var place by remember { mutableFloatStateOf(0f) }
    val head = remember { Playhead() }
    var ended by remember { mutableStateOf(false) }
    var view by remember { mutableStateOf<TextureView?>(null) }
    val failed by rememberUpdatedState(onError)
    val rolls by rememberUpdatedState(onRolling)
    val setBars by rememberUpdatedState(onBars)
    val context = LocalContext.current
    fun goTo(to: Int) {
        ended = false
        head.goesTo(to)
        place = to.toFloat()
    }
    val along = remember { TakenAlong(player, { playing }, ::goTo) }
    fun setPlaying(on: Boolean) {
        if (!ready || on == playing) return
        if (on) {
            if (ended) goTo(0)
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
            goTo(player.duration.coerceAtLeast(0))
            ended = true
            // To watch it again, or go.
            setBars(true)
        }
        player.setOnInfoListener { _, what, _ -> (what == MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START).also { if (it) rolls() } }
        player.setOnSeekCompleteListener { if (ready) along.there() }
        player.setOnErrorListener { _, _, _ -> failed(); true }
        runCatching { player.setDataSource(film); player.prepareAsync() }.onFailure { failed() }
        onDispose {
            setPlaying(false)
            ready = false
            Playback.release(player)
            player.release()
        }
    }
    LaunchedEffect(playing) { view?.keepScreenOn = playing }
    val seen = playing && ready && bars && along.goal == null
    LaunchedEffect(seen) {
        while (seen) {
            if (Looks.still) delay(250)
            withFrameNanos { place = head.next(it, 1f, player::getCurrentPosition) }
        }
    }
    var touched by remember { mutableIntStateOf(0) }
    val aloud = readAloud()
    // Out of its way, unless something there is touched, or was just now.
    LaunchedEffect(playing, bars, touched, along.held) {
        if (!playing || !bars || aloud || along.held) return@LaunchedEffect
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
        Under(bars && ready) {
            caption?.let { Text(it, color = Shade.ink, style = captionWords, maxLines = 3, overflow = TextOverflow.Ellipsis) }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                val length = if (ready) player.duration.coerceAtLeast(1) else 1
                val whole = formatDuration(length.toLong())
                val at = { (along.goal?.toFloat() ?: place).coerceIn(0f, length.toFloat()) }
                fun move(to: Float) {
                    if (!ready) return
                    touched++
                    ended = false
                    along.take(to.toInt())
                }
                val gone by remember(length) { derivedStateOf { formatDuration(at().toLong()) } }
                Text(gone, Modifier.clearAndSetSemantics {}, Shade.ink, style = clockWords)
                Slide(
                    at, remember(length) { 0f..length.toFloat() },
                    Modifier.weight(1f)
                        .saysWhere({ at() / length }, playing, { "${formatDuration((it * length).toLong())} of $whole" }) { move(it * length) },
                    Shade.ink, onHold = { if (ready) along.hold(it) },
                ) { move(it) }
                Text(whole, Modifier.clearAndSetSemantics {}, Shade.ink, style = clockWords)
            }
        }
    }
}

/** Takes a video along with its slider, as fast as it can, and lets it play on from where that's let go. */
private class TakenAlong(private val player: MediaPlayer, private val plays: () -> Boolean, private val onThere: (Int) -> Unit) {
    /** Where it's to be, in milliseconds, until it's there. */
    var goal by mutableStateOf<Int?>(null)
        private set

    /** A finger is on the slider. */
    var held by mutableStateOf(false)
        private set
    private var seeking: Int? = null

    fun hold(on: Boolean) {
        held = on
        if (on && plays()) player.pause()
        if (!on) goesOn()
    }

    fun take(to: Int) {
        goal = to
        seek()
    }

    private fun seek() {
        val to = goal ?: return
        if (seeking != null) return
        seeking = to
        // To the very spot: the plain seek goes to the whole picture before it, and
        // screen recordings can have one at the start only.
        player.seekTo(to.toLong(), MediaPlayer.SEEK_CLOSEST)
    }

    /** The player is where it was last sent. */
    fun there() {
        val at = seeking
        seeking = null
        if (goal != at) seek() else goesOn()
    }

    private fun goesOn() {
        if (held || seeking != null) return
        goal?.let(onThere)
        goal = null
        if (plays()) player.start()
    }
}

/** How long a video leaves what's over it there. */
private const val BARS_STAY = 2500L
