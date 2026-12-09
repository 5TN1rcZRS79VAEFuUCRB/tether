package xyz.t3500000.tether.ui

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.os.Build
import android.util.LruCache
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.net.toUri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.LinkPreview
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.textParts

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
        files.get(attachment.blobId)
            ?: client.downloadAttachment(attachment).also { files.put(attachment.blobId, it) }
}

/** Pictures and videos' first frames as the chat shows them, so scrolling back to one draws it at once. */
private val shown = object : LruCache<String, ImageBitmap>((Runtime.getRuntime().maxMemory() / 6).toInt()) {
    override fun sizeOf(key: String, value: ImageBitmap) = value.asAndroidBitmap().allocationByteCount
}

/** No bigger than the chat needs, however huge the file says it is. */
private fun decode(bytes: ByteArray): Bitmap? {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
    var sample = 1
    while (maxOf(size.outWidth, size.outHeight) / sample > 1600) sample *= 2
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
}

@Composable
fun Picture(client: TetherClient, attachment: Attachment, otherwise: @Composable () -> Unit = {}) {
    val image by produceState(shown.get(attachment.blobId), attachment.blobId) {
        value = shown.get(attachment.blobId) ?: runCatching {
            val bytes = client.downloadAttachment(attachment)
            withContext(Dispatchers.Default) { decode(bytes)?.asImageBitmap() }
        }.getOrNull()?.also { shown.put(attachment.blobId, it) }
    }
    image?.let {
        Image(
            it,
            attachment.caption ?: attachment.name,
            Modifier.widthIn(max = 276.dp).heightIn(max = 320.dp).clip(RoundedCornerShape(8.dp)),
            contentScale = ContentScale.Fit,
        )
    } ?: otherwise()
}

/** A video in the chat: its first frame, and a tap plays it. */
@Composable
fun VideoMessage(client: TetherClient, attachment: Attachment) {
    val scope = rememberCoroutineScope()
    var loading by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf<ByteArray?>(null) }
    val poster by produceState(shown.get(attachment.blobId), attachment.blobId) {
        if (attachment.size >= INLINE_LIMIT) return@produceState
        value = shown.get(attachment.blobId) ?: runCatching {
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
        }.getOrNull()?.also { shown.put(attachment.blobId, it) }
    }
    Box(
        Modifier
            .clip(RoundedCornerShape(8.dp))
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
        poster?.let {
            Image(it, null, Modifier.widthIn(max = 276.dp).heightIn(max = 320.dp), contentScale = ContentScale.Fit)
        } ?: Box(Modifier.size(240.dp, 135.dp))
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
                    { if (ready) { position = it.toInt(); player.seekTo(position) } },
                    Modifier.weight(1f).padding(horizontal = 8.dp),
                    valueRange = 0f..length.toFloat(),
                )
                Text("${formatDuration(position.toLong())} / ${formatDuration(length.toLong())}", color = Color.White)
            }
        }
    }
}

/** A message's text with its links made tappable. */
@Composable
fun LinkedText(text: String) {
    val parts = remember(text) { textParts(text) }
    val uris = LocalUriHandler.current
    val style = TextLinkStyles(SpanStyle(MaterialTheme.colorScheme.primary, textDecoration = TextDecoration.Underline))
    Text(
        buildAnnotatedString {
            parts.forEach { part ->
                if (part.link) {
                    withLink(LinkAnnotation.Url(part.text, style) { runCatching { uris.openUri(part.text) } }) { append(part.text) }
                } else {
                    append(part.text)
                }
            }
        },
        style = MaterialTheme.typography.bodyLarge,
    )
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
                shape = RoundedCornerShape(8.dp),
                color = MaterialTheme.colorScheme.surfaceVariant,
                modifier = Modifier.padding(bottom = 4.dp),
            ) {
                Column(Modifier.padding(10.dp)) {
                    Text(listOfNotNull(site, host).joinToString(" · "), style = MaterialTheme.typography.labelSmall, color = dim, maxLines = 1)
                    Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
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
