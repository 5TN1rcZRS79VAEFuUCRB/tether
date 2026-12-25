package xyz.t3500000.tether

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import xyz.t3500000.tether.core.Conversation
import xyz.t3500000.tether.core.faceOf
import xyz.t3500000.tether.ui.pictureId

/** People's and groups' pictures for outside the app, the same as inside it. */
class Faces(private val picture: (String) -> Bitmap?) {
    /** What the list shows for a chat. */
    fun of(chat: Conversation, round: Boolean = true) = of(pictureId(chat).orEmpty(), chat.title, round)

    /** The picture of someone or of a group, or the name's initials on a colour. */
    fun of(id: String, name: String, round: Boolean = true): Bitmap {
        val out = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        val whole = RectF(0f, 0f, SIZE.toFloat(), SIZE.toFloat())
        if (round) canvas.clipPath(Path().apply { addOval(whole, Path.Direction.CW) })
        // Android cuts the others to shape itself, and shows only the middle two thirds.
        val middle = RectF(whole).apply { if (!round) inset(SIZE / 6f, SIZE / 6f) }
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        val own = picture(id)
        if (own != null) {
            // Android has black behind what's see-through.
            canvas.drawColor(Color.WHITE)
            val side = minOf(own.width, own.height)
            val square = Rect((own.width - side) / 2, (own.height - side) / 2, (own.width + side) / 2, (own.height + side) / 2)
            // A bigger one fills the edge.
            if (!round) canvas.drawBitmap(own, square, whole, paint)
            canvas.drawBitmap(own, square, middle, paint)
            return out
        }
        val face = faceOf(name)
        paint.shader = LinearGradient(0f, middle.top, 0f, middle.bottom, opaque(face.top), opaque(face.bottom), Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)
        paint.shader = null
        paint.color = opaque(face.letters)
        paint.textSize = middle.height() * 0.42f
        paint.typeface = Typeface.DEFAULT_BOLD
        paint.textAlign = Paint.Align.CENTER
        canvas.drawText(face.initials, middle.centerX(), middle.centerY() - (paint.descent() + paint.ascent()) / 2, paint)
        return out
    }

    companion object {
        private const val SIZE = 192
    }
}

/** One of a face's colours, as Android wants them. */
fun opaque(rgb: UInt) = (rgb or 0xFF000000u).toInt()
