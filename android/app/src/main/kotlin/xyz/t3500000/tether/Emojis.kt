package xyz.t3500000.tether

import android.graphics.Bitmap
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.core.CustomEmoji
import xyz.t3500000.tether.core.EmojiPicture
import xyz.t3500000.tether.core.EmojiSheet
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.emojiSheet
import xyz.t3500000.tether.ui.decode

/** The most memory (in bytes) for those that nothing shows at the moment. */
private const val KEPT = 24_000_000

/**
 * The emojis that people made themselves: which ones are yours, and what all
 * those look like that are shown. (The core fetches and decrypts them.) All
 * places that show the same one share its picture, so one that moves does so
 * in step. Used on the main thread.
 */
class Emojis(private val scope: CoroutineScope, private val client: () -> TetherClient?) {
    private val ownState = MutableStateFlow<List<CustomEmoji>>(emptyList())

    /** Yours, the last one added first. */
    val own: StateFlow<List<CustomEmoji>> = ownState

    // The one that was asked for last is the last one.
    private val looks = LinkedHashMap<String, EmojiLook>(64, 0.75f, true)

    /** What that one looks like. It's read when something shows it. */
    fun look(id: String): EmojiLook = looks.getOrPut(id) {
        EmojiLook(scope, ::tidy) { side ->
            when (val picture = runCatching { client()?.emojiPicture(id) }.getOrNull()) {
                is EmojiPicture.Here -> looksOf(picture.bytes, side)
                EmojiPicture.Gone -> Looking.Gone
                EmojiPicture.Coming, null -> Looking.Coming
            }
        }
    }

    /** What one looks like that isn't kept yet. */
    fun lookOf(picture: ByteArray): EmojiLook = EmojiLook(scope, {}) { side -> looksOf(picture, side) }

    /** Read these before they're shown, as large as they'll be (in pixels). */
    suspend fun look(those: Map<String, Int>) = those.mapNotNull { (id, side) -> look(id).needs(side) }.joinAll()

    /** It's here now, or gone. */
    fun changed(id: String) {
        looks[id]?.changed()
    }

    suspend fun readOwn(client: TetherClient) {
        val read = withContext(Dispatchers.IO) { runCatching { client.ownEmojis() } }
        read.onSuccess { ownState.value = it }.onFailure { Log.w("Tether", "couldn't read your emojis", it) }
    }

    /** Those of an account that's gone. */
    fun forget() {
        ownState.value = emptyList()
        looks.clear()
    }

    private fun tidy() {
        var bytes = looks.values.sumOf { if (it.seen) 0 else it.bytes }
        val eldest = looks.values.iterator()
        while (bytes > KEPT && eldest.hasNext()) {
            val one = eldest.next()
            if (one.seen) continue
            bytes -= one.bytes
            eldest.remove()
        }
    }
}

/** What there is of one, */
internal sealed interface Looking {
    data object Coming : Looking

    /** It can't be had any more. */
    data object Gone : Looking

    /** in one or more sizes. If it moves, how long each of its pictures stays; and whether it can be had any larger. */
    class Here(val sizes: List<Sizes>, val stays: List<UInt>, val largest: Boolean) : Looking
}

/** One picture, or all of those of one that moves, a clear pixel after each. */
internal class Sizes(val image: ImageBitmap, val wide: Int, val high: Int, val across: Int = 1) {
    val longest get() = max(wide, high)
    val bytes get() = image.width * image.height * 4
}

/** One of the emojis that somebody made, to be drawn in any size. While it's on its way there's nothing of it. */
@Stable
class EmojiLook internal constructor(
    private val scope: CoroutineScope,
    private val onRead: () -> Unit,
    private val read: suspend (side: Int) -> Looking,
) : Painter() {
    /** The smallest first. */
    private var sizes by mutableStateOf<List<Sizes>>(emptyList())
    private var stays = emptyList<UInt>()
    private var largest = false

    val here get() = sizes.isNotEmpty()

    /** It can't be had any more: its name has to do. */
    var gone by mutableStateOf(false)
        private set

    /** Which of its pictures is to be seen. */
    private var at by mutableIntStateOf(0)
    val moves get() = here && stays.size > 1

    /** As large as it was asked for. */
    private var side = 0
    private var reading: Job? = null
    private var playing: Job? = null

    /** How many places show it, and in how many of them it may move. */
    private var shown = 0
    private var lively = 0
    internal val seen get() = shown > 0
    internal val bytes get() = sizes.sumOf { it.bytes }

    /** It'll be that large, in pixels: if it has to be read for that, what does it. */
    fun needs(pixels: Int): Job? {
        val wanted = SIDES.firstOrNull { it >= pixels } ?: SIDES.last()
        if (wanted > side && !largest) {
            side = wanted
            read()
        }
        return reading
    }

    private fun read() {
        reading?.cancel()
        reading = scope.launch {
            val found = withContext(Dispatchers.IO) { read(side) }
            gone = found is Looking.Gone
            if (found is Looking.Here) {
                // Smaller places go on with the smaller ones.
                sizes = (sizes.filter { old -> found.sizes.none { it.longest == old.longest } } + found.sizes).sortedBy { it.longest }
                stays = found.stays
                largest = found.largest
                play()
            }
            onRead()
        }
    }

    internal fun changed() {
        if (!here && side > 0) read()
    }

    fun show(on: Boolean) {
        shown += if (on) 1 else -1
    }

    /** Somebody can see it there, and wants things to move. */
    fun move(on: Boolean) {
        lively += if (on) 1 else -1
        play()
    }

    private fun play() {
        if (lively == 0 || !moves) {
            playing?.cancel()
            playing = null
        } else if (playing == null) {
            playing = scope.launch {
                var next = SystemClock.uptimeMillis()
                while (true) {
                    next += stays[at].toLong()
                    val now = SystemClock.uptimeMillis()
                    // Nobody has to see what was missed.
                    if (next < now) next = now
                    delay(next - now)
                    at = (at + 1) % stays.size
                }
            }
        }
    }

    override val intrinsicSize: Size
        get() = sizes.lastOrNull()?.let { Size(it.wide.toFloat(), it.high.toFloat()) } ?: Size.Unspecified

    override fun DrawScope.onDraw() {
        // One that has to be stretched is blurred, and with one that's much too large edges look ragged.
        val one = sizes.firstOrNull { it.longest >= max(size.width, size.height) - 1 } ?: sizes.lastOrNull() ?: return
        val number = if (stays.size > 1) at else 0
        drawImage(
            one.image, IntOffset(number % one.across * (one.wide + 1), number / one.across * (one.high + 1)), IntSize(one.wide, one.high),
            dstSize = IntSize(size.width.roundToInt(), size.height.roundToInt()),
        )
    }
}

/** In pixels: whatever is a bit smaller is made of these. */
private val SIDES = listOf(64, 80, 96, 128, 192, 256)

/** No smaller ones are made of a picture than this: none is shown any smaller. */
private const val SMALLEST = 40

/** Not on the main thread. */
private fun looksOf(picture: ByteArray, side: Int): Looking = runCatching {
    emojiSheet(picture, side.toUInt())?.let { sheet ->
        val large = sizeOf(sheet)
        // A smaller one as well, for smaller places.
        val small = (large.longest / 2).takeIf { it >= SIDES.first() }?.let { emojiSheet(picture, it.toUInt()) }?.let(::sizeOf)
        return@runCatching Looking.Here(listOfNotNull(small, large), sheet.stays, largest = large.longest < side)
    }
    // Every size there'll ever be, each half as large as the one before.
    val longest = 256
    var one = (decode(picture, longest * 2 - 1) ?: return@runCatching Looking.Gone).within(longest)
    val sizes = mutableListOf(one)
    while (max(one.width, one.height) >= SMALLEST * 2) {
        one = one.scaled(0.5f)
        sizes += one
    }
    Looking.Here(sizes.map { Sizes(it.asImageBitmap(), it.width, it.height) }, emptyList(), largest = true)
}.getOrElse {
    Log.w("Tether", "couldn't read an emoji", it)
    Looking.Gone
}

private fun sizeOf(sheet: EmojiSheet): Sizes {
    val (wide, high) = sheet.width.toInt() to sheet.height.toInt()
    val across = sheet.across.toInt() * (wide + 1)
    val all = Bitmap.createBitmap(across, sheet.pixels.size / 4 / across, Bitmap.Config.ARGB_8888)
    all.copyPixelsFromBuffer(ByteBuffer.wrap(sheet.pixels))
    return Sizes(all.asImageBitmap().also { it.prepareToDraw() }, wide, high, sheet.across.toInt())
}

/** As it is, or smaller, so that neither side is longer than that. Fine lines in it stay when it's halved as often as that goes. */
internal fun Bitmap.within(longest: Int): Bitmap {
    var one = this
    while (max(one.width, one.height) >= longest * 2) one = one.scaled(0.5f)
    val now = max(one.width, one.height)
    return if (now > longest) one.scaled(longest.toFloat() / now) else one
}

private fun Bitmap.scaled(by: Float) =
    Bitmap.createScaledBitmap(this, (width * by).roundToInt().coerceAtLeast(1), (height * by).roundToInt().coerceAtLeast(1), true)
