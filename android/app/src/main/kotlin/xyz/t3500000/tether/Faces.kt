package xyz.t3500000.tether

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import androidx.compose.ui.graphics.toArgb
import androidx.core.content.res.ResourcesCompat
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.faceOf
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.ui.pictureId

/** People's and groups' pictures for outside the app, the same as inside it. */
class Faces(private val context: Context, private val picture: (String) -> Bitmap?, private val hue: (String) -> Hue) {
    private val letters by lazy {
        runCatching { ResourcesCompat.getFont(context, R.font.bricolage_semibold) }.getOrNull() ?: Typeface.DEFAULT_BOLD
    }

    /** What the list shows for a chat. */
    fun of(chat: Conversation, round: Boolean = true) = of(pictureId(chat).orEmpty(), chat.title, round)

    /** The picture of someone or of a group, or the name's initials on its colours. */
    fun of(id: String, name: String, round: Boolean = true): Bitmap {
        val hue = hue(name)
        val out = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        val whole = RectF(0f, 0f, SIZE.toFloat(), SIZE.toFloat())
        if (round) canvas.clipPath(Path().apply { addOval(whole, Path.Direction.CW) })
        // Some are see-through in places.
        canvas.drawColor(hue.high.toArgb())
        // Android cuts the others to shape itself, and shows only the middle two thirds.
        val middle = RectF(whole).apply { if (!round) inset(SIZE / 6f, SIZE / 6f) }
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        val own = picture(id)
        if (own != null) {
            val side = minOf(own.width, own.height)
            val square = Rect((own.width - side) / 2, (own.height - side) / 2, (own.width + side) / 2, (own.height + side) / 2)
            // A bigger one fills the edge, unless it would show through this one.
            if (!round && !own.hasAlpha()) canvas.drawBitmap(own, square, whole, paint)
            canvas.drawBitmap(own, square, middle, paint)
            return out
        }
        val (upper, lower) = hue.face.map { it.toArgb() }
        paint.shader = LinearGradient(middle.left, middle.top, middle.right, middle.bottom, upper, lower, Shader.TileMode.CLAMP)
        canvas.drawRect(whole, paint)
        paint.shader = null
        paint.color = hue.letters.toArgb()
        paint.textSize = middle.height() * 0.42f
        paint.typeface = letters
        paint.textAlign = Paint.Align.CENTER
        canvas.drawText(faceOf(name).initials, middle.centerX(), middle.centerY() - (paint.descent() + paint.ascent()) / 2, paint)
        return out
    }

    private companion object {
        const val SIZE = 192
    }
}
