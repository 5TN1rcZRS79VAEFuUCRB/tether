package xyz.t3500000.tether.ui

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.icu.lang.UCharacter
import android.icu.lang.UProperty
import android.icu.text.BreakIterator
import android.media.ExifInterface
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.os.Build
import android.util.LruCache
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.animation.core.animate
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.net.toUri
import kotlin.math.abs
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.LinkPreview
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.TextBlock
import xyz.t3500000.tether.core.TextSpan
import xyz.t3500000.tether.core.formatText

/** Files up to this size are fetched without asking. */
val INLINE_LIMIT = 20_000_000uL

/** Bigger ones would fill the phone's memory: those are saved instead. */
val PLAY_LIMIT = 60_000_000uL

/** Opened files, still only in memory, so playing one doesn't fetch it again. */
private object Fetched {
    private val files = object : LruCache<String, ByteArray>(40_000_000) {
        override fun sizeOf(key: String, value: ByteArray) = value.size
    }

    suspend fun get(client: TetherClient, attachment: Attachment): ByteArray =
        files.get(attachment.fileId)
            ?: client.downloadAttachment(attachment).also { files.put(attachment.fileId, it) }
}

/** Pictures and videos' first frames as the chat shows them, so scrolling back to one draws it at once. */
private val shown = object : LruCache<String, ImageBitmap>((Runtime.getRuntime().maxMemory() / 6).toInt()) {
    override fun sizeOf(key: String, value: ImageBitmap) = value.asAndroidBitmap().allocationByteCount
}

/** The room a picture or video of this many pixels gets in the chat, the same before it's loaded as after. */
@Composable
private fun Modifier.chatSize(width: Int, height: Int): Modifier {
    val dp = with(LocalDensity.current) { width.toDp() to height.toDp() }
    val scale = minOf(1f, 276.dp / dp.first, 320.dp / dp.second)
    return widthIn(max = dp.first * scale).aspectRatio(width.toFloat() / height)
}

/** What the sender said or this phone measured, or else what was loaded. */
@Composable
private fun Modifier.chatSize(attachment: Attachment, loaded: ImageBitmap?): Modifier? {
    val (width, height) = attachment.width to attachment.height
    return when {
        width != null && height != null -> chatSize(width.toInt(), height.toInt())
        loaded != null -> chatSize(loaded.width, loaded.height)
        else -> null
    }
}

/** No bigger than the chat needs (or the screen, with [longest]), however huge the file says it is, and the right way up. */
fun decode(bytes: ByteArray, longest: Int = 1600): Bitmap? {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
    var sample = 1
    while (maxOf(size.outWidth, size.outHeight) / sample > longest) sample *= 2
    val saved = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
        ?: return null
    // Phones save photos sideways and note which way is up.
    val turn = Matrix().apply {
        when (runCatching { ExifInterface(bytes.inputStream()).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1) }.getOrDefault(1)) {
            ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> setScale(-1f, 1f)
            ExifInterface.ORIENTATION_ROTATE_180 -> setRotate(180f)
            ExifInterface.ORIENTATION_FLIP_VERTICAL -> setScale(1f, -1f)
            ExifInterface.ORIENTATION_TRANSPOSE -> { setRotate(90f); postScale(-1f, 1f) }
            ExifInterface.ORIENTATION_ROTATE_90 -> setRotate(90f)
            ExifInterface.ORIENTATION_TRANSVERSE -> { setRotate(-90f); postScale(-1f, 1f) }
            ExifInterface.ORIENTATION_ROTATE_270 -> setRotate(-90f)
        }
    }
    return if (turn.isIdentity) saved else Bitmap.createBitmap(saved, 0, 0, saved.width, saved.height, turn, true)
}

/**
 * A picture in the chat (or with [square], cut to a square of that size, as
 * in an album). A tap shows it on the whole screen; a long press does [onLongPress].
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Picture(
    client: TetherClient,
    attachment: Attachment,
    onSave: (() -> Unit)? = null,
    onLongPress: (() -> Unit)? = null,
    square: Dp? = null,
    otherwise: @Composable () -> Unit = {},
) {
    var open by remember(attachment.fileId) { mutableStateOf(false) }
    var failed by remember(attachment.fileId) { mutableStateOf(false) }
    val image by produceState(shown.get(attachment.fileId), attachment.fileId) {
        value = shown.get(attachment.fileId) ?: runCatching {
            val bytes = client.downloadAttachment(attachment)
            withContext(Dispatchers.Default) { decode(bytes)?.asImageBitmap() }
        }.getOrNull()?.also { shown.put(attachment.fileId, it) }
        failed = value == null
    }
    val room = (if (square != null) Modifier.size(square) else Modifier.chatSize(attachment, image))
        ?.clip(RoundedCornerShape(12.dp))
    val loaded = image
    if (loaded != null && room != null) {
        Image(
            loaded,
            attachment.caption ?: attachment.name,
            room.combinedClickable(onClickLabel = "Show Larger", onLongClick = onLongPress) { open = true },
            contentScale = if (square != null) ContentScale.Crop else ContentScale.Fit,
        )
        if (open) PictureScreen(client, attachment, loaded, onSave) { open = false }
    } else if (room != null && !failed) {
        // Its room until it's here, so nothing moves when it comes.
        Box(room.background(MaterialTheme.colorScheme.surfaceVariant))
    } else {
        otherwise()
    }
}

/**
 * A picture on the whole screen: pinch or double-tap to zoom, drag to look
 * around. Starts with the chat's copy, then a sharper one.
 */
@Composable
private fun PictureScreen(
    client: TetherClient,
    attachment: Attachment,
    small: ImageBitmap,
    onSave: (() -> Unit)?,
    onClose: () -> Unit,
) {
    val large by produceState<ImageBitmap?>(null, attachment.fileId) {
        value = runCatching {
            val bytes = Fetched.get(client, attachment)
            withContext(Dispatchers.Default) { decode(bytes, 4096)?.asImageBitmap() }
        }.getOrNull()
    }
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        var scale by remember { mutableFloatStateOf(1f) }
        var offset by remember { mutableStateOf(Offset.Zero) }
        /** How far it's been pulled up or down, on its way out. */
        var pull by remember { mutableFloatStateOf(0f) }
        /** A tap hides everything but the picture. */
        var buttons by remember { mutableStateOf(true) }
        val scope = rememberCoroutineScope()
        val gone = with(LocalDensity.current) { (abs(pull) / (PULL_TO_CLOSE.toPx() * 3)).coerceIn(0f, 0.7f) }
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 1f - gone))) {
            Image(
                large ?: small,
                attachment.caption ?: attachment.name,
                Modifier
                    .fillMaxSize()
                    .pointerInput(Unit) {
                        detectTapGestures(
                            onTap = { buttons = !buttons },
                            onDoubleTap = { at ->
                                if (scale > 1f) {
                                    scale = 1f
                                    offset = Offset.Zero
                                } else {
                                    // Into where it was tapped.
                                    scale = 2.5f
                                    offset = Offset(size.width / 2f - at.x, size.height / 2f - at.y) * (scale - 1f)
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
                            var pulling = false
                            do {
                                val event = awaitPointerEvent()
                                val pan = event.calculatePan()
                                val zoom = event.calculateZoom()
                                moved += pan
                                pinched *= zoom
                                val several = event.changes.count { it.pressed } > 1
                                if (!moving && !pulling) {
                                    val far = moved.getDistance() > viewConfiguration.touchSlop
                                    if (several || scale > 1f) moving = far || abs(pinched - 1f) > 0.03f
                                    // Up or down, at its whole size: on its way out.
                                    else pulling = far && abs(moved.y) > abs(moved.x)
                                }
                                if (moving) {
                                    scale = (scale * zoom).coerceIn(1f, 8f)
                                    // Kept within the picture's edges.
                                    val (x, y) = size.width * (scale - 1) / 2 to size.height * (scale - 1) / 2
                                    offset = Offset((offset.x + pan.x).coerceIn(-x, x), (offset.y + pan.y).coerceIn(-y, y))
                                } else if (pulling) {
                                    pull += pan.y
                                }
                                if (moving || pulling) event.changes.forEach { if (it.positionChanged()) it.consume() }
                            } while (event.changes.any { it.pressed })
                            if (pulling) {
                                if (abs(pull) > PULL_TO_CLOSE.toPx()) onClose()
                                else scope.launch { animate(pull, 0f) { at, _ -> pull = at } }
                            }
                        }
                    }
                    .graphicsLayer {
                        scaleX = scale
                        scaleY = scale
                        translationX = offset.x
                        translationY = offset.y + pull
                    },
                contentScale = ContentScale.Fit,
            )
            if (buttons && pull == 0f) Row(
                Modifier.align(Alignment.TopEnd).safeDrawingPadding().padding(8.dp).background(Color.Black.copy(alpha = 0.4f), CircleShape),
            ) {
                onSave?.let { save ->
                    IconButton(save) { Icon(Icons.Default.Download, "Save", tint = Color.White) }
                }
                IconButton(onClose) { Icon(Icons.Default.Close, "Close", tint = Color.White) }
            }
        }
    }
}

/** Pulled this far and let go, a picture closes. */
private val PULL_TO_CLOSE = 96.dp

/** A video in the chat: its first frame, and a tap plays it. */
@Composable
fun VideoMessage(client: TetherClient, attachment: Attachment) {
    val scope = rememberCoroutineScope()
    var loading by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf<ByteArray?>(null) }
    val poster by produceState(shown.get(attachment.fileId), attachment.fileId) {
        if (attachment.size >= INLINE_LIMIT) return@produceState
        value = shown.get(attachment.fileId) ?: runCatching {
            val bytes = Fetched.get(client, attachment)
            withContext(Dispatchers.IO) {
                val reader = MediaMetadataRetriever()
                try {
                    reader.setDataSource(BytesSource(bytes))
                    val frame = if (Build.VERSION.SDK_INT >= 27) {
                        reader.getScaledFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, 960, 960)
                    } else {
                        reader.getFrameAtTime(0)
                    }
                    frame?.asImageBitmap()
                } finally {
                    reader.release()
                }
            }
        }.getOrNull()?.also { shown.put(attachment.fileId, it) }
    }
    Box(
        Modifier
            .clip(RoundedCornerShape(12.dp))
            .background(Color(0xFF262626))
            .clickable(enabled = !loading, onClickLabel = "Play") {
                scope.launch {
                    loading = true
                    failed = false
                    runCatching { Fetched.get(client, attachment) }.onSuccess { playing = it }.onFailure { failed = true }
                    loading = false
                }
            }
            .semantics { contentDescription = "Video" },
        contentAlignment = Alignment.Center,
    ) {
        val room = Modifier.chatSize(attachment, poster) ?: Modifier.size(240.dp, 135.dp)
        poster?.let { Image(it, null, room, contentScale = ContentScale.Fit) } ?: Box(room)
        Box(Modifier.size(54.dp).background(Color.Black.copy(alpha = 0.6f), CircleShape), contentAlignment = Alignment.Center) {
            if (loading) CircularProgressIndicator(Modifier.size(28.dp), Color.White) else Icon(Icons.Default.PlayArrow, null, tint = Color.White)
        }
    }
    if (failed) Text("Couldn't play it", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.error)
    playing?.let { bytes -> VideoScreen(bytes, onError = { playing = null; failed = true }) { playing = null } }
}

/** A video on the whole screen, with the way out always in reach. Plays from memory. */
@Composable
private fun VideoScreen(bytes: ByteArray, onError: () -> Unit, onClose: () -> Unit) {
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val player = remember { MediaPlayer() }
        var ready by remember { mutableStateOf(false) }
        var playing by remember { mutableStateOf(false) }
        var shape by remember { mutableFloatStateOf(16f / 9f) }
        var position by remember { mutableIntStateOf(0) }
        fun setPlaying(on: Boolean) {
            if (!ready) return
            if (on) player.start() else player.pause()
            playing = on
        }
        DisposableEffect(Unit) {
            // Stops a voice message that's playing, and gives way to the next one.
            Playback.claim(player) { onClose() }
            player.setOnVideoSizeChangedListener { _, width, height -> if (width > 0 && height > 0) shape = width.toFloat() / height }
            player.setOnPreparedListener { ready = true; setPlaying(true) }
            player.setOnCompletionListener { playing = false }
            player.setOnErrorListener { _, _, _ -> onError(); true }
            runCatching { player.setDataSource(BytesSource(bytes)); player.prepareAsync() }.onFailure { onError() }
            onDispose {
                ready = false
                Playback.release(player)
                player.release()
            }
        }
        LaunchedEffect(playing) {
            while (playing && ready) {
                position = player.currentPosition
                delay(250)
            }
        }
        Column(Modifier.fillMaxSize().background(Color.Black).safeDrawingPadding()) {
            IconButton(onClose, Modifier.padding(4.dp)) { Icon(Icons.Default.Close, "Close", tint = Color.White) }
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                AndroidView(
                    { context ->
                        SurfaceView(context).apply {
                            holder.addCallback(object : SurfaceHolder.Callback {
                                override fun surfaceCreated(holder: SurfaceHolder) {
                                    runCatching { player.setDisplay(holder) }
                                }

                                override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {}

                                // The phone locked, or another app came up.
                                override fun surfaceDestroyed(holder: SurfaceHolder) {
                                    runCatching { setPlaying(false); player.setDisplay(null) }
                                }
                            })
                        }
                    },
                    Modifier.aspectRatio(shape),
                )
            }
            Row(Modifier.padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton({ setPlaying(!playing) }) {
                    Icon(if (playing) Icons.Default.Pause else Icons.Default.PlayArrow, if (playing) "Pause" else "Play", tint = Color.White)
                }
                val length = if (ready) player.duration.coerceAtLeast(1) else 1
                Slider(
                    position.toFloat().coerceIn(0f, length.toFloat()),
                    {
                        if (ready) {
                            position = it.toInt()
                            // To the very spot: the plain seek goes to the whole picture before it, and
                            // screen recordings can have one at the start only.
                            if (Build.VERSION.SDK_INT >= 26) player.seekTo(position.toLong(), MediaPlayer.SEEK_CLOSEST) else player.seekTo(position)
                        }
                    },
                    Modifier.weight(1f).padding(horizontal = 8.dp),
                    valueRange = 0f..length.toFloat(),
                )
                Text("${formatDuration(position.toLong())} / ${formatDuration(length.toLong())}", color = Color.White)
            }
        }
    }
}

/** Nothing but one to three emoji, which are shown big. */
private fun fewEmoji(text: String): Boolean {
    val said = text.trim()
    // Android knows which characters are emoji from version 9 on.
    if (Build.VERSION.SDK_INT < 28 || said.isEmpty() || said.length > 48) return false
    val breaks = BreakIterator.getCharacterInstance().apply { setText(said) }
    var start = breaks.first()
    var count = 0
    while (true) {
        val end = breaks.next()
        if (end == BreakIterator.DONE) return count in 1..3
        val one = said.substring(start, end)
        start = end
        if (one.isBlank()) continue
        val first = one.codePointAt(0)
        // Like ❤, some are only emoji when followed by a mark that says so.
        val emoji = UCharacter.hasBinaryProperty(first, UProperty.EMOJI_PRESENTATION) || '\uFE0F' in one
        if (!emoji) return false
        count++
    }
}

/** A message's text, formatted (see `formatText`), with its links tappable. */
@Composable
fun FormattedText(text: String) {
    if (remember(text) { fewEmoji(text) }) {
        Text(text.trim(), fontSize = 40.sp, lineHeight = 48.sp)
        return
    }
    val blocks = remember(text) { formatText(text) }
    val uris = LocalUriHandler.current
    val colors = MaterialTheme.colorScheme
    val linkStyle = TextLinkStyles(SpanStyle(colors.primary, textDecoration = TextDecoration.Underline))
    val codeStyle = SpanStyle(fontFamily = FontFamily.Monospace, background = colors.surfaceVariant)
    val body = MaterialTheme.typography.bodyLarge
    fun styled(spans: List<TextSpan>) = buildAnnotatedString {
        spans.forEach { span ->
            val decorations = listOfNotNull(
                TextDecoration.LineThrough.takeIf { span.strike },
            )
            val style = SpanStyle(
                fontWeight = if (span.bold) FontWeight.Bold else null,
                fontStyle = if (span.italic) FontStyle.Italic else null,
                textDecoration = if (decorations.isEmpty()) null else TextDecoration.combine(decorations),
            ).merge(if (span.code) codeStyle else null)
            withStyle(style) {
                val link = span.link
                if (link != null) {
                    withLink(LinkAnnotation.Url(link, linkStyle) { runCatching { uris.openUri(link) } }) { append(span.text) }
                } else {
                    append(span.text)
                }
            }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        blocks.forEach { block ->
            when (block) {
                is TextBlock.Paragraph -> Text(styled(block.spans), style = body)
                is TextBlock.Code -> Surface(color = colors.surfaceVariant, shape = RoundedCornerShape(6.dp)) {
                    Text(
                        block.text,
                        style = body.copy(fontFamily = FontFamily.Monospace, fontSize = body.fontSize * 0.9f),
                        modifier = Modifier.horizontalScroll(rememberScrollState()).padding(8.dp),
                        softWrap = false,
                    )
                }
                is TextBlock.Quote -> Row(Modifier.height(IntrinsicSize.Min)) {
                    Box(Modifier.width(3.dp).fillMaxHeight().background(colors.outline, RoundedCornerShape(2.dp)))
                    Text(styled(block.spans), style = body, color = colors.onSurfaceVariant, modifier = Modifier.padding(start = 8.dp))
                }
                is TextBlock.Item -> Row(Modifier.padding(start = (block.indent.toInt() * 16).dp)) {
                    Text(block.marker, style = body, color = colors.onSurfaceVariant, modifier = Modifier.padding(end = 6.dp))
                    Text(styled(block.spans), style = body)
                }
            }
        }
    }
}

/** What a link leads to. The sender's device looked; this one doesn't. */
@Composable
fun LinkCard(client: TetherClient, link: LinkPreview) {
    val uris = LocalUriHandler.current
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.padding(vertical = 4.dp).widthIn(max = 300.dp)) {
        link.title?.let { title ->
            // The address is the message's own; the rest is what the sender said it is.
            val host = link.url.toUri().host.orEmpty().removePrefix("www.")
            val site = link.site?.takeIf { !it.equals(host, ignoreCase = true) }
            Surface(
                onClick = { runCatching { uris.openUri(link.url) } },
                shape = RoundedCornerShape(12.dp),
                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                modifier = Modifier.padding(bottom = 4.dp),
            ) {
                Column(Modifier.padding(12.dp)) {
                    Text(listOfNotNull(site, host).joinToString(" · "), style = MaterialTheme.typography.labelSmall, color = dim, maxLines = 1)
                    Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    link.description?.let {
                        Text(it, style = MaterialTheme.typography.bodySmall, color = dim, maxLines = 3, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
        link.media?.takeIf { it.size < INLINE_LIMIT }?.let {
            if (it.mime.startsWith("video/")) VideoMessage(client, it) else Picture(client, it)
        }
    }
}

/** Something picked to send, read and ready, with what the check before sending shows of it. */
class Outgoing(val name: String, val mime: String, val bytes: ByteArray, val preview: ImageBitmap?)

/** A small picture of a picture or a video's first frame, for the check before sending. */
fun previewOf(mime: String, bytes: ByteArray): ImageBitmap? = runCatching {
    when {
        mime.startsWith("image/") -> decode(bytes, 1200)?.asImageBitmap()
        mime.startsWith("video/") -> {
            val reader = MediaMetadataRetriever()
            try {
                reader.setDataSource(BytesSource(bytes))
                val frame = if (Build.VERSION.SDK_INT >= 27) {
                    reader.getScaledFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, 1200, 1200)
                } else {
                    reader.getFrameAtTime(0)
                }
                frame?.asImageBitmap()
            } finally {
                reader.release()
            }
        }
        else -> null
    }
}.getOrNull()

/** What's picked to send, waiting above the box: tap one to see it, or × to take it out. */
@Composable
fun PickedRow(picked: List<Outgoing>, onLook: (Outgoing) -> Unit, onRemove: (Outgoing) -> Unit) {
    LazyRow(
        Modifier.fillMaxWidth().padding(top = 8.dp),
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(picked) { item ->
            Box(Modifier.size(72.dp).clip(RoundedCornerShape(10.dp)).clickable { onLook(item) }) {
                val preview = item.preview
                if (preview != null) {
                    Image(preview, item.name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                    if (item.mime.startsWith("video/")) {
                        Icon(Icons.Default.PlayArrow, "Video", Modifier.align(Alignment.Center), tint = Color.White)
                    }
                } else {
                    Surface(color = MaterialTheme.colorScheme.surfaceVariant, modifier = Modifier.fillMaxSize()) {
                        Text(
                            item.name,
                            Modifier.padding(4.dp),
                            style = MaterialTheme.typography.labelSmall,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Box(
                    Modifier.align(Alignment.TopEnd).padding(2.dp).size(24.dp)
                        .background(Color.Black.copy(alpha = 0.6f), CircleShape)
                        .clickable { onRemove(item) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Default.Close, "Remove ${item.name}", Modifier.size(16.dp), tint = Color.White)
                }
            }
        }
    }
}

/** One picked thing, big, before it's sent. */
@Composable
fun PickedPreview(item: Outgoing, onDone: () -> Unit) {
    // A video plays, as it will once sent; one that won't shows its first frame.
    var unplayable by remember(item) { mutableStateOf(false) }
    if (item.mime.startsWith("video/") && !unplayable) {
        VideoScreen(item.bytes, onError = { unplayable = true }, onClose = onDone)
        return
    }
    Dialog(onDone, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Column(Modifier.fillMaxSize().background(Color.Black).safeDrawingPadding()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onDone) { Icon(Icons.Default.Close, "Close", tint = Color.White) }
                Text(item.name, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                val preview = item.preview
                if (preview != null) {
                    Image(preview, item.name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
                    if (item.mime.startsWith("video/")) {
                        Box(Modifier.size(54.dp).background(Color.Black.copy(alpha = 0.6f), CircleShape), contentAlignment = Alignment.Center) {
                            Icon(Icons.Default.PlayArrow, "Video", tint = Color.White)
                        }
                    }
                } else {
                    Text(item.name, color = Color.White, modifier = Modifier.padding(24.dp))
                }
            }
        }
    }
}

/** Names the file on this phone: the same before and after it's uploaded, unlike its blobId. */
internal val Attachment.fileId: String get() = sha256.joinToString("") { "%02x".format(it) }
