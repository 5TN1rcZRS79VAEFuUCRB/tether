package xyz.t3500000.tether.look

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.ColorSpace
import android.graphics.Paint
import android.graphics.Rect
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.hueOf

/**
 * Who has which colour, by name: letter pictures and names only know that.
 * It's their picture's, or one for their name that nobody else has whom one
 * knows (the core sees to that).
 */
object Hues {
    private var known by mutableStateOf(emptyMap<String, Hue>())

    /** Of groups without a picture, and of strangers. */
    private val others = ConcurrentHashMap<String, Hue>()

    fun of(name: String): Hue = known[name] ?: others.getOrPut(name) { Hue.of(hueOf(name).toInt()) }

    /** Whether it has been given out, or asked for before. */
    fun knows(name: String) = name in known || others.containsKey(name)

    /** Those of an account that was here before, too. */
    fun forget() {
        known = emptyMap()
        others.clear()
    }

    /**
     * Gives them out to everybody in these chats, and to the groups. New
     * pictures are looked at here, so it can take a moment.
     */
    fun give(client: TetherClient, chats: List<Conversation>) {
        val people = chats.flatMap { it.members }.associate { it.userId to it.username }
        val groups = chats.filter { it.kind == ConversationKind.GROUP }.associate { it.id to it.title }
        var hues = client.hues(people, groups)
        if (hues.unseen.isNotEmpty()) {
            for (id in hues.unseen) client.lookAtPicture(id, client.picture(id)?.let(::square) ?: ByteArray(0))
            hues = client.hues(people, groups)
        }
        known = hues.of.mapValues { (_, number) -> Hue.of(number.toInt()) }
    }

    /** The middle square of a picture, small, as RGBA bytes. */
    private fun square(picture: ByteArray): ByteArray? {
        val side = 96
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(picture, 0, picture.size, options)
        options.inSampleSize = maxOf(minOf(options.outWidth, options.outHeight) / side, 1).takeHighestOneBit()
        options.inJustDecodeBounds = false
        options.inPreferredColorSpace = ColorSpace.get(ColorSpace.Named.SRGB)
        val whole = BitmapFactory.decodeByteArray(picture, 0, picture.size, options) ?: return null
        val short = minOf(whole.width, whole.height)
        val left = (whole.width - short) / 2
        val top = (whole.height - short) / 2
        val small = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        Canvas(small).drawBitmap(
            whole, Rect(left, top, left + short, top + short), Rect(0, 0, side, side), Paint(Paint.FILTER_BITMAP_FLAG),
        )
        return ByteArray(side * side * 4).also { small.copyPixelsToBuffer(ByteBuffer.wrap(it)) }
    }
}

/** Your own colour: what's chosen, switched on or to be tapped wears it. */
val LocalMine = compositionLocalOf { Hue.of(1) }

/** Of whoever says what's shown there. */
val LocalSpeaker = compositionLocalOf<Hue?> { null }

/** Theirs, or else yours. */
val speaker: Hue @Composable get() = LocalSpeaker.current ?: LocalMine.current
