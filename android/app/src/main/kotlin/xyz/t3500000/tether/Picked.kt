package xyz.t3500000.tether

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaDataSource
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.annotation.OptIn
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.media3.common.Effect
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.UnstableApi
import androidx.media3.effect.FrameDropEffect
import androidx.media3.effect.Presentation
import androidx.media3.transformer.Composition
import androidx.media3.transformer.DefaultEncoderFactory
import androidx.media3.transformer.EditedMediaItem
import androidx.media3.transformer.EditedMediaItemSequence
import androidx.media3.transformer.Effects
import androidx.media3.transformer.ExportException
import androidx.media3.transformer.ExportResult
import androidx.media3.transformer.ProgressHolder
import androidx.media3.transformer.Transformer
import androidx.media3.transformer.VideoEncoderSettings
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.io.RandomAccessFile
import java.util.UUID
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.core.FileContent
import xyz.t3500000.tether.core.NewFile
import xyz.t3500000.tether.core.OpenFile
import xyz.t3500000.tether.ui.decode

/** Something picked to send, ready to go, with what the row above the box shows of it. */
class Outgoing(val name: String, val mime: String, val file: File, val preview: ImageBitmap?) {
    /** Which one it is in that row: the one that was being prepared there. */
    var key: String = file.path
        internal set

    /** The core deletes the copy once it has read it. */
    fun toSend() = NewFile(name, mime, FileContent.Copy(file.path))
}

/** Picked to send, but still being read or made small enough. */
class Preparing {
    val key = UUID.randomUUID().toString()

    /** How much of it is done, of 1. */
    var part by mutableFloatStateOf(0f)
        internal set
    internal var job: Job? = null

    fun stop() {
        job?.cancel()
    }
}

/** What's picked to send in one chat, above its box. It stays there when the chat is left meanwhile. */
class Picks(private val context: Context, private val scope: CoroutineScope) {
    var ready by mutableStateOf<List<Outgoing>>(emptyList())
        private set
    var preparing by mutableStateOf<List<Preparing>>(emptyList())
        private set
    var error by mutableStateOf<String?>(null)
    val any get() = ready.isNotEmpty() || preparing.isNotEmpty()

    /** Sent a moment ago: they set out for the chat from where they were. */
    var leaving by mutableStateOf<List<Outgoing>>(emptyList())
        private set
    private val inTurn = Mutex()

    fun add(uris: List<Uri>) = uris.forEach { uri -> prepare { item -> Picked.take(context, uri) { item.part = it } } }

    /** A text that's too long for a message, as logs are. */
    fun addText(text: String) = prepare {
        withContext(Dispatchers.IO) { Picked.keep(context, "Pasted text.txt", "text/plain", text.toByteArray()) }
    }

    /** The one just taken. */
    fun addPhoto() = prepare { withContext(Dispatchers.IO) { Picked.keep(context, "Photo.jpg", "image/jpeg", Photos.take(context)) } }

    fun remove(item: Outgoing) {
        ready = ready.filter { it !== item }
        item.file.delete()
    }

    /** They're on their way now. */
    fun take(): List<Outgoing> = ready.also {
        leaving = ready
        ready = emptyList()
        error = null
    }

    /** They're gone from here. */
    fun left() {
        leaving = emptyList()
    }

    /** They couldn't go, so they're here again, unless some of them have gone. */
    fun giveBack(those: List<Outgoing>): Boolean {
        if (those.any { !it.file.exists() }) return false
        leaving = emptyList()
        ready = those + ready
        return true
    }

    fun clear() {
        preparing.forEach(Preparing::stop)
        ready.forEach(::remove)
    }

    private fun prepare(get: suspend (Preparing) -> Outgoing) {
        val item = Preparing()
        left()
        preparing = preparing + item
        error = null
        item.job = scope.launch {
            try {
                // One after another, so they stay in the order they were picked.
                val outgoing = inTurn.withLock { get(item) }.also { it.key = item.key }
                ready = ready + outgoing
            } catch (stopped: CancellationException) {
                throw stopped
            } catch (_: SecurityException) {
                error = "The other app didn't let Tether read that file."
            } catch (failure: Throwable) {
                error = failure.message ?: "Couldn't read the file."
            } finally {
                preparing = preparing - item
            }
        }
    }
}

/**
 * What's picked to send is kept as a copy in Tether's own cache until it goes:
 * a few videos are more than Android lets an app hold in memory.
 */
object Picked {
    /** What the server takes (the proto crate's MAX_BLOB_SIZE), less room for encryption. */
    private const val MOST = 100L * 1024 * 1024 - 1024
    private const val TOO_BIG = "That file is too big to send (100 MB at most)."

    private fun folder(context: Context) = File(context.cacheDir, "picked")

    private fun newFile(context: Context) = File(folder(context).apply { mkdirs() }, UUID.randomUUID().toString())

    /** Throw away what was never sent. */
    fun clear(context: Context) {
        folder(context).deleteRecursively()
    }

    /** One that's made here. */
    fun keep(context: Context, name: String, mime: String, bytes: ByteArray): Outgoing {
        val file = newFile(context).apply { writeBytes(bytes) }
        return Outgoing(name, mime, file, previewOf(mime, file))
    }

    /**
     * Copy what another app hands over. A video that's too big to send is made
     * smaller, and [progress] hears how much of it is done, of 1.
     */
    suspend fun take(context: Context, uri: Uri, progress: (Float) -> Unit): Outgoing {
        val file = newFile(context)
        try {
            return withContext(Dispatchers.IO) { take(context, uri, file, progress) }
        } catch (failure: Throwable) {
            // Also when it was stopped just as it got ready.
            file.delete()
            throw failure
        }
    }

    private suspend fun take(context: Context, uri: Uri, file: File, progress: (Float) -> Unit): Outgoing {
        val resolver = context.contentResolver
        val mime = resolver.getType(uri) ?: "application/octet-stream"
        var name: String? = null
        var length = 0L
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                name = cursor.getString(0)
                if (!cursor.isNull(1)) length = cursor.getLong(1)
            }
        }
        val called = nameFor(name, mime, MimeTypeMap.getSingleton().getExtensionFromMimeType(mime))
        // Not every app says how long it is.
        if (length <= MOST && copy(context, uri, file)) return Outgoing(called, mime, file, previewOf(mime, file))
        if (!mime.startsWith("video/")) throw IOException(TOO_BIG)
        shrink(context, uri, file, progress)
        return Outgoing(called.substringBeforeLast('.') + ".mp4", "video/mp4", file, previewOf("video/mp4", file))
    }

    /**
     * What to call it. Keyboards don't name their GIFs, and Android's own
     * picker only numbers what it hands over, which says nothing to anybody.
     */
    internal fun nameFor(given: String?, mime: String, ending: String?): String {
        val kind = mime.substringBefore('/')
        val seen = kind == "image" || kind == "video"
        if (given != null && !(seen && given.substringBeforeLast('.').all(Char::isDigit))) return given
        val name = when (kind) {
            "image" -> "Picture"
            "video" -> "Video"
            else -> "File"
        }
        return if (ending == null) name else "$name.$ending"
    }

    /** False if there's more of it than can be sent. */
    private suspend fun copy(context: Context, uri: Uri, into: File): Boolean {
        val from = context.contentResolver.openInputStream(uri) ?: throw IOException("Couldn't read that file.")
        from.use {
            into.outputStream().use { out ->
                val part = ByteArray(256 * 1024)
                var total = 0L
                while (true) {
                    currentCoroutineContext().ensureActive()
                    val count = from.read(part)
                    if (count < 0) return true
                    total += count
                    if (total > MOST) return false
                    out.write(part, 0, count)
                }
            }
        }
    }

    /** A small picture of a picture or a video's first frame. */
    private fun previewOf(mime: String, file: File): ImageBitmap? = runCatching {
        when {
            mime.startsWith("image/") -> decode(file.readBytes(), 1200)?.asImageBitmap()
            mime.startsWith("video/") -> firstFrame(StoredSource(file), 1200)
            else -> null
        }
    }.getOrNull()

    /** What a video is like, before it's made smaller. */
    private class Film(val seconds: Double, val width: Int, val height: Int, val sound: Int, val hdr: Boolean)

    private fun look(context: Context, uri: Uri): Film {
        val reader = MediaMetadataRetriever()
        val extractor = MediaExtractor()
        try {
            reader.setDataSource(context, uri)
            fun number(key: Int) = reader.extractMetadata(key)?.toIntOrNull() ?: 0
            val sideways = number(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION) % 180 != 0
            val width = number(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)
            val height = number(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)
            // The sound stays as it is, so it takes the room it takes.
            extractor.setDataSource(context, uri, null)
            val (sounds, pictures) = (0 until extractor.trackCount).map(extractor::getTrackFormat)
                .partition { it.getString(MediaFormat.KEY_MIME)?.startsWith("audio/") == true }
            val sound = sounds.sumOf { if (it.containsKey(MediaFormat.KEY_BIT_RATE)) it.getInteger(MediaFormat.KEY_BIT_RATE) else 256_000 }
            return Film(
                number(MediaMetadataRetriever.METADATA_KEY_DURATION) / 1000.0,
                if (sideways) height else width,
                if (sideways) width else height,
                sound,
                pictures.any {
                    it.containsKey(MediaFormat.KEY_COLOR_TRANSFER) &&
                        it.getInteger(MediaFormat.KEY_COLOR_TRANSFER) in listOf(MediaFormat.COLOR_TRANSFER_HLG, MediaFormat.COLOR_TRANSFER_ST2084)
                },
            )
        } finally {
            reader.release()
            extractor.release()
        }
    }

    /** The short sides a video is made smaller to. */
    private val SIZES = listOf(1080, 720, 540, 360, 240, 180)

    /** Smaller, but as good as fits. */
    private suspend fun shrink(context: Context, uri: Uri, into: File, progress: (Float) -> Unit) {
        val film = runCatching { look(context, uri) }.getOrNull()
        if (film == null || film.seconds <= 0 || film.width <= 0 || film.height <= 0) throw IOException(TOO_BIG)
        // Encoders take what they're told only roughly.
        var bits = (MOST * 0.92 * 8 / film.seconds - film.sound).toInt()
        val short = minOf(film.width, film.height)
        val decent = minOf(short, 360)
        if (bits < bitsFor(decent, film) / 6) throw IOException("That video is too long to send (100 MB at most).")
        // As sharp as that many bits allow, and no sharper than it was.
        var size = SIZES.firstOrNull { it in decent..short && bits >= bitsFor(it, film) / 2 } ?: decent
        var last = Long.MAX_VALUE
        repeat(5) {
            bits = minOf(bits, bitsFor(size, film))
            // Other devices show what modern phones film in HDR far too pale,
            // and not every phone can turn it into ordinary colours the same way.
            val ways = if (film.hdr) HDR_WAYS else HDR_WAYS.take(1)
            for (way in ways) {
                try {
                    encode(context, uri, into, size * film.height / short, bits, way, progress)
                    break
                } catch (failure: IOException) {
                    Log.w("Tether", "making a video smaller", failure)
                    if (way == ways.last()) throw failure
                }
            }
            Log.i("Tether", "asked for $bits bits a second at $size, got ${into.length()} bytes")
            if (into.length() <= MOST) return
            // Some won't go below a quality they think decent: fewer pixels then.
            val fewer = SIZES.firstOrNull { it < size }
            val stuck = into.length() > last * 0.97
            if (stuck && fewer == null) throw IOException(TOO_BIG)
            last = into.length()
            bits = (bits * (MOST * 0.9 / into.length())).toInt()
            if (fewer != null && (stuck || into.length() > MOST * 1.1)) size = fewer
        }
        throw IOException(TOO_BIG)
    }

    private val HDR_WAYS
        @OptIn(UnstableApi::class)
        get() = listOf(
            Composition.HDR_MODE_TONE_MAP_HDR_TO_SDR_USING_OPEN_GL,
            Composition.HDR_MODE_TONE_MAP_HDR_TO_SDR_USING_MEDIACODEC,
        )

    /** What looks good with a short side of [size]: 8 Mbit/s for full HD. */
    private fun bitsFor(size: Int, film: Film): Int {
        val long = size.toDouble() * maxOf(film.width, film.height) / minOf(film.width, film.height)
        return (size * long * 3.9).toInt()
    }

    @OptIn(UnstableApi::class)
    private suspend fun encode(context: Context, uri: Uri, into: File, height: Int, bits: Int, hdr: Int, progress: (Float) -> Unit) =
        withContext(Dispatchers.Main) {
            val effects = listOf<Effect>(
                FrameDropEffect.createDefaultFrameDropEffect(30f),
                Presentation.createForHeight(height / 2 * 2),
            )
            val item = EditedMediaItem.Builder(MediaItem.fromUri(uri)).setEffects(Effects(emptyList(), effects)).build()
            val film = Composition.Builder(EditedMediaItemSequence.Builder(item).build())
                .setHdrMode(hdr)
                .build()
            val encoders = DefaultEncoderFactory.Builder(context)
                .setRequestedVideoEncoderSettings(VideoEncoderSettings.Builder().setBitrate(bits).build())
                .build()
            var transformer: Transformer? = null
            val watching = launch {
                val holder = ProgressHolder()
                while (true) {
                    delay(300)
                    if (transformer?.getProgress(holder) == Transformer.PROGRESS_STATE_AVAILABLE) progress(holder.progress / 100f)
                }
            }
            try {
                suspendCancellableCoroutine { waiting ->
                    transformer = Transformer.Builder(context)
                        .setVideoMimeType(MimeTypes.VIDEO_H264)
                        .setEncoderFactory(encoders)
                        .addListener(object : Transformer.Listener {
                            override fun onCompleted(composition: Composition, result: ExportResult) {
                                if (waiting.isActive) waiting.resume(Unit)
                            }

                            override fun onError(composition: Composition, result: ExportResult, failure: ExportException) {
                                if (waiting.isActive) waiting.resumeWithException(IOException("Couldn't make that video small enough to send.", failure))
                            }
                        })
                        .build()
                        .also { it.start(film, into.path) }
                }
            } finally {
                watching.cancel()
                // Nothing once it's done; it stops here when it isn't wanted any more.
                transformer?.cancel()
            }
        }
}

/** A video's first frame, no longer than [longest] on a side. */
internal fun firstFrame(source: MediaDataSource, longest: Int): ImageBitmap? {
    val reader = MediaMetadataRetriever()
    return try {
        reader.setDataSource(source)
        val frame: Bitmap? = if (android.os.Build.VERSION.SDK_INT >= 27) {
            reader.getScaledFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, longest, longest)
        } else {
            reader.getFrameAtTime(0)
        }
        frame?.asImageBitmap()
    } finally {
        reader.release()
    }
}

/** Plays a file in Tether's cache. */
internal class StoredSource(file: File) : MediaDataSource() {
    private val file = RandomAccessFile(file, "r")

    @Synchronized
    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        file.seek(position)
        return file.read(buffer, offset, size)
    }

    override fun getSize(): Long = file.length()
    override fun close() = file.close()
}

/** Plays what the core holds, so decrypted videos never touch the disk, nor fill the app's memory. */
internal class CoreSource(private val file: OpenFile) : MediaDataSource() {
    private val length = file.size().toLong()

    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (position >= length) return -1
        val part = file.read(position.toULong(), size.toUInt())
        part.copyInto(buffer, offset)
        return part.size
    }

    override fun getSize(): Long = length
    override fun close() = file.close()
}

/** All of it, a piece at a time. */
internal fun OpenFile.writeTo(out: OutputStream) {
    var at = 0uL
    while (true) {
        val part = read(at, 1_000_000u)
        if (part.isEmpty()) return
        out.write(part)
        at += part.size.toULong()
    }
}
