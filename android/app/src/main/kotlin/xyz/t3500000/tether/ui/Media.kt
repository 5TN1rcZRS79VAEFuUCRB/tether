package xyz.t3500000.tether.ui

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.util.LruCache
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.CoreSource
import xyz.t3500000.tether.Outgoing
import xyz.t3500000.tether.Picks
import xyz.t3500000.tether.Preparing
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.CustomEmoji
import xyz.t3500000.tether.core.LinkPreview
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.TetherException
import xyz.t3500000.tether.core.TextBlock
import xyz.t3500000.tether.core.TextSpan
import xyz.t3500000.tether.core.fewEmoji
import xyz.t3500000.tether.core.formatText
import xyz.t3500000.tether.firstFrame
import xyz.t3500000.tether.look.Fades
import xyz.t3500000.tether.look.Hops
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.LocalOrigins
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.Written
import xyz.t3500000.tether.look.among
import xyz.t3500000.tether.look.leaving
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.origin
import xyz.t3500000.tether.look.written
import xyz.t3500000.tether.look.writtenInLine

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

/** The sharpest copy of a picture, or of a video's first frame, that's at hand. */
internal fun atHand(attachment: Attachment): ImageBitmap? = shown.get(attachment.fileId) ?: small.get(attachment.fileId)

/** It's shown as this, which is at hand, and needn't be read. */
internal fun showAs(attachment: Attachment, picture: ImageBitmap) {
    if (shown.get(attachment.fileId) == null) shown.put(attachment.fileId, picture)
}

/** What's being made ready to be shown, before anything asks for it. */
private val coming = HashMap<String, Deferred<ImageBitmap?>>()

private suspend fun readShown(client: TetherClient, attachment: Attachment): ImageBitmap? {
    val picture = if (attachment.mime.startsWith("video/")) {
        client.openAttachment(attachment).use { withContext(Dispatchers.IO) { firstFrame(CoreSource(it), 960) } }
    } else {
        val bytes = client.downloadAttachment(attachment)
        withContext(Dispatchers.Default) { decode(bytes)?.asImageBitmap() }
    }
    return picture?.also {
        it.prepareToDraw()
        shown.put(attachment.fileId, it)
    }
}

/** As the chat shows it: at once, if it was read before. */
private suspend fun getShown(client: TetherClient, attachment: Attachment): ImageBitmap? {
    val id = attachment.fileId
    return shown.get(id) ?: coming[id]?.await() ?: readShown(client, attachment)
}

/** Those of them that needn't come from the server are ready to be shown after this. They become it in any case. */
internal suspend fun makeReady(tether: Tether, client: TetherClient, attachments: List<Attachment>) {
    val here = withContext(Dispatchers.IO) { attachments.filter { shown.get(it.fileId) == null && client.isHere(it) } }
    here.map { attachment ->
        val id = attachment.fileId
        coming.getOrPut(id) {
            tether.finishing { runCatching { readShown(client, attachment) }.getOrNull().also { coming.remove(id) } }
        }
    }.awaitAll()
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
 * in an album, where [place] says which it is of how many). A tap shows it on
 * the whole screen, as which it's the same [sight]; a long press does [onLongPress].
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Picture(
    client: TetherClient,
    sight: Sight,
    onOpen: (Sight) -> Unit,
    onLongPress: (() -> Unit)? = null,
    page: DpSize? = null,
    place: String? = null,
    otherwise: @Composable () -> Unit = {},
) {
    val attachment = sight.attachment
    var failed by remember(attachment.fileId) { mutableStateOf(false) }
    val image by produceState(shown.get(attachment.fileId), attachment.fileId) {
        value = keepTrying { getShown(client, attachment) }
        failed = value == null
    }
    val room = (if (page != null) Modifier.size(page) else Modifier.chatSize(attachment, image))
        ?.clip(RoundedCornerShape(13.dp))
    val loaded = image
    val scale = attachment.scaleIn(page)
    if (loaded != null && room != null) {
        Image(
            rememberMoving(client, attachment) ?: remember(loaded) { BitmapPainter(loaded) },
            listOfNotNull(attachment.spoken, place).joinToString(),
            Modifier.origin(sight.id, 13.dp, page == null || scale == ContentScale.Crop).then(room)
                .combinedClickable(onClickLabel = "show it larger", onLongClickLabel = "open its menu", onLongClick = onLongPress) { onOpen(sight) },
            contentScale = scale,
        )
    } else if (room != null && !failed) {
        // Its room until it's here, so nothing moves when it comes.
        Box(room.background(Shade.up), contentAlignment = Alignment.Center) {
            rememberFetched(client, attachment)?.let { FetchRing(it, color = Shade.dim) }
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
internal fun QuotedPicture(client: TetherClient, attachment: Attachment, across: Dp) {
    Box(Modifier.size(across).clip(RoundedCornerShape(5.dp)).background(Shade.higher)) {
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
        value = keepTrying { getShown(client, attachment) }
    }
    return poster
}

/** A video in the chat: its first frame, and a tap plays it on the whole screen. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun VideoMessage(
    client: TetherClient,
    sight: Sight,
    onOpen: (Sight) -> Unit,
    onLongPress: (() -> Unit)? = null,
    page: DpSize? = null,
    place: String? = null,
) {
    val attachment = sight.attachment
    val poster = rememberPoster(client, attachment)
    // One that waits for a tap says how much there is to fetch.
    val note = attachment.durationMs?.let { formatDuration(it.toLong()) }
        ?: if (attachment.size >= INLINE_LIMIT && poster == null) size(attachment.size) else null
    val room = if (page != null) Modifier.size(page) else Modifier.chatSize(attachment, poster) ?: Modifier.size(240.dp, 135.dp)
    val scale = attachment.scaleIn(page)
    Box(
        Modifier
            .origin(sight.id, 13.dp, page == null || scale == ContentScale.Crop)
            .clip(RoundedCornerShape(13.dp))
            .background(Shade.up)
            .combinedClickable(onClickLabel = "play it", onLongClickLabel = "open its menu", onLongClick = onLongPress) { onOpen(sight) }
            .semantics { contentDescription = listOfNotNull(attachment.spoken, note, place).joinToString() },
        contentAlignment = Alignment.Center,
    ) {
        poster?.let { Image(it, null, room, contentScale = scale) } ?: Box(room)
        // Once it's back in its place, what's on it comes again.
        val origins = LocalOrigins.current
        val away by remember(origins, sight.id) { derivedStateOf { origins.away == sight.id } }
        val here by animateFloatAsState(if (away) 0f else 1f, tween(150))
        val on = Modifier.graphicsLayer { alpha = here }
        PlayMark(on)
        if (poster == null) rememberFetched(client, attachment)?.let { FetchRing(it, Modifier.size(54.dp)) }
        note?.let { OnPicture(it, on.align(Alignment.BottomStart)) }
    }
}

/** Something short in the corner of a picture. */
@Composable
internal fun OnPicture(text: String, modifier: Modifier) {
    Box(
        modifier.padding(8.dp).background(Color.Black.copy(alpha = 0.55f), RoundedCornerShape(7.dp)).heightIn(min = 21.dp).padding(horizontal = 7.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, color = Color.White, style = onPictureWords, maxLines = 1) }
}

private val onPictureWords = look(12.0, FontWeight.SemiBold).copy(fontFeatureSettings = "tnum")

/** What says a picture is a video. */
@Composable
internal fun PlayMark(modifier: Modifier = Modifier, size: Dp = 54.dp) {
    Box(modifier.size(size).background(Color.Black.copy(alpha = 0.55f), CircleShape), contentAlignment = Alignment.Center) {
        // Its middle isn't where it looks to be.
        Icon(Sign.Play, null, Modifier.offset(x = size * 0.03f), Color.White, size * 0.44f)
    }
}

/** Who can be mentioned where a text is shown, and which of them is you. */
class Names(val people: List<String>, val me: String)

val LocalNames = compositionLocalOf { Names(emptyList(), "") }

/** Nothing in this one is formatted: it looks as it was written. */
internal fun plain(text: String, people: List<String>, emojis: List<CustomEmoji>): Boolean {
    val said = (formatText(text, people, emojis).singleOrNull() as? TextBlock.Paragraph)?.spans?.singleOrNull() ?: return false
    return said == TextSpan(text, bold = false, italic = false, strike = false, code = false, link = null, mention = false, emoji = null)
}

/**
 * A message's text, formatted (see `formatText`), with its links tappable,
 * mentions marked, and the [emojis] that somebody made in place of their names.
 * Nothing but a few emojis is shown large.
 */
@Composable
fun FormattedText(text: String, emojis: List<CustomEmoji> = emptyList()) {
    val names = LocalNames.current
    val looks = LocalEmojis.current
    // Of one that can't be had any more there's its name.
    val there = emojis.filterNot { looks.look(it.id).gone }
    val large = remember(text, there) { fewEmoji(text, there) }
    val blocks = remember(text, names, there) { formatText(if (large) text.trim() else text, names.people, there) }
    val made = remember(looks, there) { there.associate { it.id to inText(looks.look(it.id)) } }
    val said = if (large) largeWords else if (made.isEmpty()) said else saidAmong
    val uris = LocalUriHandler.current
    val mine = LocalMine.current
    val linkStyle = TextLinkStyles(SpanStyle(Shade.link, textDecoration = TextDecoration.Underline))
    val codeStyle = SpanStyle(fontFamily = FontFamily.Monospace, background = Shade.up)
    fun styled(spans: List<TextSpan>) = buildAnnotatedString {
        spans.forEach { span ->
            val style = SpanStyle(
                fontWeight = if (span.bold) FontWeight.Bold else null,
                fontStyle = if (span.italic) FontStyle.Italic else null,
                textDecoration = if (span.strike) TextDecoration.LineThrough else null,
            ).merge(if (span.code) codeStyle else null)
                .merge(if (span.mention) SpanStyle(mine.line, fontWeight = FontWeight.SemiBold) else null)
            withStyle(style) {
                val (link, emoji) = span.link to span.emoji
                // Blanks keep it apart from what's right beside it, for a screen reader. A line may end after the second.
                val words = { if (emoji == null) append(span.text) else appendInlineContent(emoji, "\u00A0${spoken(span.text)} ") }
                if (link == null) words() else withLink(LinkAnnotation.Url(link, linkStyle) { runCatching { uris.openUri(link) } }) { words() }
            }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
        blocks.forEach { block ->
            when (block) {
                is TextBlock.Paragraph -> Text(styled(block.spans), style = said, inlineContent = made)
                is TextBlock.Code -> Text(
                    block.text,
                    Modifier.fillMaxWidth().background(Shade.up, RoundedCornerShape(10.dp)).horizontalScroll(rememberScrollState())
                        .padding(horizontal = 11.dp, vertical = 9.dp),
                    style = codeWords,
                    softWrap = false,
                )
                is TextBlock.Quote -> Text(styled(block.spans), Modifier.quoted().padding(start = 13.dp), Shade.dim, style = said, inlineContent = made)
                is TextBlock.Item -> Row(Modifier.padding(start = (block.indent.toInt() * 16).dp), Arrangement.spacedBy(7.dp)) {
                    Text(block.marker, color = Shade.dim, style = said)
                    Text(styled(block.spans), style = said, inlineContent = made)
                }
            }
        }
    }
}

/** How large words are in a chat, and a few emojis by themselves, in sp. */
internal const val SAID = 16f
internal const val LARGE = 40f

/** The bar beside a quote. It's only drawn, because somebody's quote can be higher than a thing beside it is allowed to be. */
private fun Modifier.quoted() = drawBehind {
    val bar = Size(3.dp.toPx(), size.height)
    val at = if (layoutDirection == LayoutDirection.Ltr) 0f else size.width - bar.width
    drawRoundRect(Shade.highest, Offset(at, 0f), bar, CornerRadius(bar.width / 2))
}

private val said = look(SAID.toDouble()).written

/** With pictures in it, a line gets as high as those need. */
private val saidAmong = said.copy(lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None, LineHeightStyle.Mode.PerLine))
private val largeWords = saidAmong.copy(fontSize = LARGE.sp, lineHeight = 48.sp)
private val codeWords = said.copy(fontFamily = FontFamily.Monospace, fontSize = 14.sp)

/** What a link leads to. The sender's device looked; this one doesn't. */
@Composable
fun LinkCard(client: TetherClient, link: LinkPreview) {
    val uris = LocalUriHandler.current
    val open = LocalViewer.current
    val media = link.media?.takeIf { it.size < INLINE_LIMIT }
    val picture = @Composable {
        media?.let {
            val sight = remember(it) { Sight(it) }
            if (it.mime.startsWith("video/")) VideoMessage(client, sight, open) else Picture(client, sight, open)
        }
    }
    val title = link.title
    if (title == null) {
        Box(Modifier.padding(vertical = 4.dp)) { picture() }
        return
    }
    // The address is the message's own; the rest is what the sender said it is.
    val host = link.url.toUri().host.orEmpty().removePrefix("www.")
    val site = link.site?.takeIf { !it.equals(host, ignoreCase = true) }
    Column(
        Modifier.padding(vertical = 4.dp).widthIn(max = 330.dp).clip(RoundedCornerShape(13.dp)).background(Shade.up)
            .clickable(onClickLabel = "open it") { runCatching { uris.openUri(link.url) } }.padding(12.dp),
        Arrangement.spacedBy(2.dp),
    ) {
        Text(listOfNotNull(site, host).joinToString(" · "), color = Shade.dim, style = siteWords, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(title, style = linkTitle.writtenInLine, maxLines = 2, overflow = TextOverflow.Ellipsis)
        link.description?.let { Text(it, color = Shade.dim, style = linkWords.writtenInLine, maxLines = 3, overflow = TextOverflow.Ellipsis) }
        if (media != null) Box(Modifier.padding(top = 8.dp)) { picture() }
    }
}

private val siteWords = look(12.5)
private val linkTitle = look(15.0, FontWeight.SemiBold)
private val linkWords = look(13.5)

/** How large what's picked is shown above the box. */
internal const val PICKED = 72

/** What's picked to send, waiting above the box: tap one to see it, or × to take it out. Once it's sent it flies to the chat from here. */
@Composable
internal fun PickedRow(picks: Picks, written: Written, onLook: (Outgoing) -> Unit) {
    LazyRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Hops.BESIDE.dp)) {
        // Once it's ready, it's there in place of its ring.
        items(picks.leaving + picks.ready + picks.preparing, key = { if (it is Outgoing) it.key else (it as Preparing).key }) { item ->
            Box(Modifier.among(this).size(PICKED.dp).melts(item is Outgoing)) {
                if (item is Outgoing) {
                    PickedTile(item, gone = item in picks.leaving, written, onLook)
                    Fades(item !in picks.leaving, Modifier.align(Alignment.TopEnd)) { TakeOut("Remove ${item.name}") { picks.remove(item) } }
                } else if (item is Preparing) {
                    Box(Modifier.fillMaxSize().clip(RoundedCornerShape(11.dp)).background(Shade.up), Alignment.Center) {
                        FetchRing(item.part, Modifier.size(36.dp), Shade.dim)
                    }
                    TakeOut("Stop", Modifier.align(Alignment.TopEnd)) { item.stop() }
                }
            }
        }
    }
}

@Composable
private fun PickedTile(item: Outgoing, gone: Boolean, written: Written, onLook: (Outgoing) -> Unit) {
    val tile = remember { Hops.Tile(item.preview) }
    DisposableEffect(tile) {
        written.tiles[item] = tile
        onDispose { written.tiles.remove(item, tile) }
    }
    Box(
        Modifier.fillMaxSize().leaving(tile, gone).clip(RoundedCornerShape(11.dp)).background(Shade.up).clickable { onLook(item) },
        Alignment.Center,
    ) {
        val preview = item.preview
        if (preview != null) {
            Image(preview, item.name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            if (item.mime.startsWith("video/")) Icon(Sign.Play, "Video", tint = Color.White, across = 24.dp)
        } else {
            Column(Modifier.padding(4.dp), Arrangement.spacedBy(3.dp), Alignment.CenterHorizontally) {
                Icon(Sign.FileText, null, tint = LocalMine.current.line, across = 20.dp)
                // As small as it must be here, whatever size text has.
                val small = with(LocalDensity.current) { 11.dp.toSp() }
                Text(
                    item.name, color = Shade.dim, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis,
                    style = look(11.0).copy(fontSize = small, lineHeight = small * 1.2f),
                )
            }
        }
    }
}

@Composable
private fun TakeOut(label: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    // Easier to hit than it looks.
    Box(modifier.size(34.dp).clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick).padding(4.dp), Alignment.TopEnd) {
        Box(Modifier.size(22.dp).background(Color.Black.copy(alpha = 0.65f), CircleShape), Alignment.Center) {
            Icon(Sign.X, label, tint = Color.White, across = 15.dp)
        }
    }
}

/** Names the file on this phone: the same before and after it's uploaded, unlike its blobId. */
internal val Attachment.fileId: String get() = String(CharArray(sha256.size * 2) { DIGITS[sha256[it / 2].toInt() shr (if (it % 2 == 0) 4 else 0) and 15] })

private const val DIGITS = "0123456789abcdef"
