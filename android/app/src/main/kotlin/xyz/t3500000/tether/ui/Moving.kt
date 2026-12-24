package xyz.t3500000.tether.ui

import android.animation.ValueAnimator
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Drawable
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.painter.Painter
import java.nio.ByteBuffer
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.TetherClient

/**
 * A GIF (or a WebP picture) that moves, playing over and over; null until
 * it's here, for pictures that don't move, and for people who turned
 * animations off. Android plays them from version 9 on.
 */
@Composable
internal fun rememberMoving(client: TetherClient, attachment: Attachment, longest: Int = 1600): Painter? {
    if (Build.VERSION.SDK_INT < 28 || (attachment.mime != "image/gif" && attachment.mime != "image/webp")) return null
    if (attachment.size >= INLINE_LIMIT || !ValueAnimator.areAnimatorsEnabled()) return null
    val moving by produceState<MovingPainter?>(null, attachment.fileId) {
        value = runCatching {
            val bytes = Fetched.get(client, attachment)
            withContext(Dispatchers.Default) { moving(bytes, longest) }?.let(::MovingPainter)
        }.getOrNull()
    }
    val painter = moving
    DisposableEffect(painter) {
        painter?.start()
        onDispose { painter?.stop() }
    }
    return painter
}

@RequiresApi(28)
private fun moving(bytes: ByteArray, longest: Int): AnimatedImageDrawable? =
    ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
        var sample = 1
        while (maxOf(info.size.width, info.size.height) / sample > longest) sample *= 2
        decoder.setTargetSampleSize(sample)
    } as? AnimatedImageDrawable

/** Draws it, and again whenever it says there's a new frame. */
@RequiresApi(28)
private class MovingPainter(private val drawable: AnimatedImageDrawable) : Painter(), Drawable.Callback {
    private var frame by mutableIntStateOf(0)
    private val handler = Handler(Looper.getMainLooper())

    override val intrinsicSize = Size(drawable.intrinsicWidth.toFloat(), drawable.intrinsicHeight.toFloat())

    fun start() {
        drawable.callback = this
        drawable.repeatCount = AnimatedImageDrawable.REPEAT_INFINITE
        drawable.start()
    }

    fun stop() {
        drawable.stop()
        drawable.callback = null
    }

    override fun DrawScope.onDraw() {
        frame
        drawable.setBounds(0, 0, size.width.roundToInt(), size.height.roundToInt())
        drawIntoCanvas { drawable.draw(it.nativeCanvas) }
    }

    override fun invalidateDrawable(who: Drawable) {
        frame++
    }

    override fun scheduleDrawable(who: Drawable, what: Runnable, at: Long) {
        handler.postAtTime(what, who, at)
    }

    override fun unscheduleDrawable(who: Drawable, what: Runnable) = handler.removeCallbacks(what, who)
}
