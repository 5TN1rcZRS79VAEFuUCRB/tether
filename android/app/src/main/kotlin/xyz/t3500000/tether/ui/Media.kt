package xyz.t3500000.tether.ui

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.icu.lang.UCharacter
import android.icu.lang.UProperty
import android.icu.text.BreakIterator
import android.media.ExifInterface
import android.os.Build
import android.util.LruCache
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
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
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.net.toUri
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.CoreSource
import xyz.t3500000.tether.Outgoing
import xyz.t3500000.tether.Picks
import xyz.t3500000.tether.StoredSource
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.LinkPreview
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.TetherException
import xyz.t3500000.tether.core.TextBlock
import xyz.t3500000.tether.core.TextSpan
import xyz.t3500000.tether.core.formatText
import xyz.t3500000.tether.firstFrame

/** Files up to this size are fetched without asking. */
val INLINE_LIMIT = 20_000_000uL

/**
 * Get something for as long as it's wanted: when there's no connection, it's
 * tried again after a while. Null if it can't be had at all.
 */
internal suspend fun <T : Any> keepTrying(get: suspend () -> T?): T? {
    var wait = 2_000L
    while (true) {
        try {
            return get()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: TetherException.Network) {
        } catch (_: Throwable) {
            return null
        }
        delay(wait)
        wait = (wait * 2).coerceAtMost(30_000)
    }
}

/** How much of a file is here, of 1, while it's being fetched: once that takes a moment. */
@Composable
internal fun rememberFetched(client: TetherClient, attachment: Attachment): Float? {
    val part by produceState<Float?>(null, attachment.fileId) {
        delay(600)
        while (true) {
            value = client.downloaded(attachment)?.let { it.toInt() / 100f }
            delay(200)
        }
    }
    return part
}

/** Turns until something of the file is here, then fills up. */
@Composable
internal fun FetchRing(part: Float?, modifier: Modifier = Modifier, color: Color = Color.White) {
    val smooth by animateFloatAsState(part ?: 0f)
    if (part == null || part == 0f) CircularProgressIndicator(modifier, color)
    else CircularProgressIndicator({ smooth }, modifier, color, trackColor = color.copy(alpha = 0.25f))
}

/** Opened pictures, still only in memory. */
internal object Fetched {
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
    // Small ones, as most GIFs are, would be tiny in the phone's own pixels.
    val scale = minOf(1f, 276f / width, 320f / height)
    return widthIn(max = (width * scale).dp).aspectRatio(width.toFloat() / height)
}

/**
 * How big an album's pages are: room for each of its pictures whole, as big as
 * it would be alone. Sizes not known yet don't count.
 */
internal fun albumPage(pictures: List<Attachment>): DpSize {
    val fitted = pictures.mapNotNull {
        val width = it.width?.toFloat() ?: return@mapNotNull null
        val height = it.height?.toFloat() ?: return@mapNotNull null
        if (width < 1 || height < 1) return@mapNotNull null
        val scale = minOf(1f, 276f / width, 320f / height)
        width * scale to height * scale
    }
    if (fitted.isEmpty()) return DpSize(260.dp, 260.dp)
    // Never too small for the number over it.
    return DpSize(maxOf(160f, fitted.maxOf { it.first }).dp, maxOf(120f, fitted.maxOf { it.second }).dp)
}

/** Whole on its album's page, except that it fills one it almost fits: no thin stripes beside it. */
private fun Attachment.scaleIn(page: DpSize?): ContentScale {
    val shape = (width?.toFloat() ?: return ContentScale.Fit) / (height?.toFloat() ?: return ContentScale.Fit)
    return if (page != null && shape / (page.width / page.height) in 0.95f..1.05f) ContentScale.Crop else ContentScale.Fit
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
 * A picture in the chat (or with [page], in the middle of that much room, as
 * in an album). A tap shows it on the whole screen; a long press does [onLongPress].
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Picture(
    client: TetherClient,
    attachment: Attachment,
    onOpen: () -> Unit,
    onLongPress: (() -> Unit)? = null,
    page: DpSize? = null,
    otherwise: @Composable () -> Unit = {},
) {
    var failed by remember(attachment.fileId) { mutableStateOf(false) }
    val image by produceState(shown.get(attachment.fileId), attachment.fileId) {
        value = shown.get(attachment.fileId) ?: keepTrying {
            val bytes = client.downloadAttachment(attachment)
            withContext(Dispatchers.Default) { decode(bytes)?.asImageBitmap() }
        }?.also { shown.put(attachment.fileId, it) }
        failed = value == null
    }
    val room = (if (page != null) Modifier.size(page) else Modifier.chatSize(attachment, image))
        ?.clip(RoundedCornerShape(12.dp))
    val loaded = image
    if (loaded != null && room != null) {
        Image(
            rememberMoving(client, attachment) ?: remember(loaded) { BitmapPainter(loaded) },
            attachment.spoken,
            room.combinedClickable(onClickLabel = "show it larger", onLongClickLabel = "open its menu", onLongClick = onLongPress, onClick = onOpen),
            contentScale = attachment.scaleIn(page),
        )
    } else if (room != null && !failed) {
        // Its room until it's here, so nothing moves when it comes.
        Box(room.background(MaterialTheme.colorScheme.surfaceVariant), contentAlignment = Alignment.Center) {
            rememberFetched(client, attachment)?.let { FetchRing(it, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    } else {
        otherwise()
    }
}

/** A picture as small as a grid or a strip shows it, once it's here. */
@Composable
internal fun rememberSmall(client: TetherClient, attachment: Attachment): ImageBitmap? {
    if (attachment.mime.startsWith("video/")) return rememberPoster(client, attachment)
    val image by produceState(small.get(attachment.fileId) ?: shown.get(attachment.fileId), attachment.fileId) {
        if (value != null) return@produceState
        value = keepTrying {
            val bytes = client.downloadAttachment(attachment)
            withContext(Dispatchers.Default) { decode(bytes, 480)?.asImageBitmap() }
        }?.also { small.put(attachment.fileId, it) }
    }
    return image
}

/** A picture as a small square, beside what answers it. */
@Composable
internal fun QuotedPicture(client: TetherClient, attachment: Attachment) {
    val square = Modifier.padding(end = 8.dp).size(36.dp).clip(RoundedCornerShape(6.dp))
        .background(MaterialTheme.colorScheme.surfaceVariant)
    Box(square) {
        rememberSmall(client, attachment)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
    }
}

/** Small copies of pictures, for grids of them. */
private val small = object : LruCache<String, ImageBitmap>(24_000_000) {
    override fun sizeOf(key: String, value: ImageBitmap) = value.asAndroidBitmap().allocationByteCount
}

/** A video's first frame, once it's here. */
@Composable
internal fun rememberPoster(client: TetherClient, attachment: Attachment): ImageBitmap? {
    val poster by produceState(shown.get(attachment.fileId), attachment.fileId) {
        if (value != null || attachment.size >= INLINE_LIMIT && !client.isHere(attachment)) return@produceState
        value = keepTrying {
            client.openAttachment(attachment).use { withContext(Dispatchers.IO) { firstFrame(CoreSource(it), 960) } }
        }?.also { shown.put(attachment.fileId, it) }
    }
    return poster
}

/** A video in the chat: its first frame, and a tap plays it on the whole screen. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun VideoMessage(client: TetherClient, attachment: Attachment, onOpen: () -> Unit, onLongPress: (() -> Unit)? = null, page: DpSize? = null) {
    val poster = rememberPoster(client, attachment)
    val room = if (page != null) Modifier.size(page) else Modifier.chatSize(attachment, poster) ?: Modifier.size(240.dp, 135.dp)
    Box(
        Modifier
            .clip(RoundedCornerShape(12.dp))
            .background(Color(0xFF262626))
            .combinedClickable(onClickLabel = "play it", onLongClickLabel = "open its menu", onLongClick = onLongPress, onClick = onOpen)
            .semantics { contentDescription = attachment.spoken },
        contentAlignment = Alignment.Center,
    ) {
        poster?.let { Image(it, null, room, contentScale = attachment.scaleIn(page)) } ?: Box(room)
        PlayMark()
        if (poster == null) rememberFetched(client, attachment)?.let { FetchRing(it, Modifier.size(54.dp)) }
        // One that waits for a tap says how much there is to fetch.
        val note = attachment.durationMs?.let { formatDuration(it.toLong()) }
            ?: if (attachment.size >= INLINE_LIMIT && poster == null) size(attachment.size) else null
        note?.let {
            Text(
                it,
                Modifier.align(Alignment.BottomStart).padding(8.dp)
                    .background(Color.Black.copy(alpha = 0.6f), CircleShape).padding(horizontal = 8.dp, vertical = 2.dp),
                color = Color.White,
                style = MaterialTheme.typography.labelSmall,
            )
        }
    }
}

/** What says a picture is a video. */
@Composable
internal fun PlayMark(size: Dp = 54.dp) {
    Box(Modifier.size(size).background(Color.Black.copy(alpha = 0.6f), CircleShape), contentAlignment = Alignment.Center) {
        Icon(Icons.Default.PlayArrow, null, Modifier.size(size / 2), tint = Color.White)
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

/** Who can be mentioned where a text is shown, and which of them is you. */
class Names(val people: List<String>, val me: String)

val LocalNames = compositionLocalOf { Names(emptyList(), "") }

/** A message's text, formatted (see `formatText`), with its links tappable and mentions marked. */
@Composable
fun FormattedText(text: String) {
    if (remember(text) { fewEmoji(text) }) {
        Text(text.trim(), fontSize = 40.sp, lineHeight = 48.sp)
        return
    }
    val names = LocalNames.current
    val blocks = remember(text, names) { formatText(text, names.people) }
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
            ).merge(if (span.code) codeStyle else null).merge(
                when {
                    !span.mention -> null
                    // You're the one to look: marked, not just coloured.
                    span.text.drop(1).equals(names.me, ignoreCase = true) ->
                        SpanStyle(colors.onPrimaryContainer, fontWeight = FontWeight.Medium, background = colors.primaryContainer)
                    else -> SpanStyle(colors.primary, fontWeight = FontWeight.Medium)
                },
            )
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
            val open = LocalViewer.current
            if (it.mime.startsWith("video/")) VideoMessage(client, it, { open(Sight(it)) }) else Picture(client, it, { open(Sight(it)) })
        }
    }
}

/** What's picked to send, waiting above the box: tap one to see it, or × to take it out. */
@Composable
fun PickedRow(picks: Picks, onLook: (Outgoing) -> Unit) {
    LazyRow(
        Modifier.fillMaxWidth().padding(top = 8.dp),
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(picks.ready) { item ->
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
                TakeOut("Remove ${item.name}", Modifier.align(Alignment.TopEnd)) { picks.remove(item) }
            }
        }
        items(picks.preparing) { item ->
            Box(
                Modifier.size(72.dp).clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surfaceVariant),
                contentAlignment = Alignment.Center,
            ) {
                FetchRing(item.part, Modifier.size(36.dp), MaterialTheme.colorScheme.onSurfaceVariant)
                TakeOut("Stop", Modifier.align(Alignment.TopEnd)) { item.stop() }
            }
        }
    }
}

@Composable
private fun TakeOut(label: String, modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier.padding(2.dp).size(24.dp).background(Color.Black.copy(alpha = 0.6f), CircleShape).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(Icons.Default.Close, label, Modifier.size(16.dp), tint = Color.White)
    }
}

/** One picked thing, big, before it's sent. */
@Composable
fun PickedPreview(item: Outgoing, onDone: () -> Unit) {
    // A video plays, as it will once sent; one that won't shows its first frame.
    var unplayable by remember(item) { mutableStateOf(false) }
    if (item.mime.startsWith("video/") && !unplayable) {
        VideoScreen(remember(item) { StoredSource(item.file) }, onError = { unplayable = true }, onClose = onDone)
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
