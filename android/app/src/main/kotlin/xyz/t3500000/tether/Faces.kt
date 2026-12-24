package xyz.t3500000.tether

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import xyz.t3500000.tether.core.Conversation

/** People's and groups' pictures for outside the app, drawn as they are inside it. */
class Faces(private val picture: (String) -> Bitmap?) {
    /** Their picture, or a coloured background with an initial. */
    fun person(userId: String, name: String, round: Boolean = true) =
        drawn(round) { canvas, area -> face(canvas, area, name, picture(userId)) }

    /**
     * The group's own picture; without one, two of its members' side by
     * side (their pictures or initials), or the group's initial.
     */
    fun group(conversation: Conversation, round: Boolean = true) = drawn(round) { canvas, area ->
        val own = picture(conversation.id)
        val shown = conversation.members.take(2)
        if (own != null || shown.size < 2) return@drawn face(canvas, area, conversation.title, own)
        val half = area.width() / 2
        shown.forEachIndexed { index, person ->
            canvas.save()
            canvas.clipRect(index * half, 0f, (index + 1) * half, area.height())
            // Each face centred in its half.
            val place = RectF(index * half - half / 2, 0f, index * half + half * 1.5f, area.height())
            face(canvas, place, person.username, picture(person.userId))
            canvas.restore()
        }
        canvas.drawRect(half - 2f, 0f, half + 2f, area.height(), Paint().apply { color = 0xFFFFFFFF.toInt() })
    }

    private fun drawn(round: Boolean, draw: (Canvas, RectF) -> Unit): Bitmap {
        val out = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        val area = RectF(0f, 0f, SIZE.toFloat(), SIZE.toFloat())
        if (round) canvas.clipPath(Path().apply { addOval(area, Path.Direction.CW) })
        draw(canvas, area)
        return out
    }

    private fun face(canvas: Canvas, area: RectF, name: String, picture: Bitmap?) {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        if (picture != null) {
            val side = minOf(picture.width, picture.height)
            val source = Rect((picture.width - side) / 2, (picture.height - side) / 2, (picture.width + side) / 2, (picture.height + side) / 2)
            canvas.drawBitmap(picture, source, area, paint)
            return
        }
        paint.color = PALETTE[Math.floorMod(name.hashCode(), PALETTE.size)].toInt()
        canvas.drawRect(area, paint)
        paint.color = 0xFFFFFFFF.toInt()
        paint.textSize = area.height() * 0.45f
        paint.typeface = Typeface.DEFAULT_BOLD
        paint.textAlign = Paint.Align.CENTER
        val letter = name.firstOrNull()?.uppercase() ?: "?"
        canvas.drawText(letter, area.centerX(), area.centerY() - (paint.descent() + paint.ascent()) / 2, paint)
    }

    companion object {
        private const val SIZE = 192
        /** The app's avatar colours (ui/Conversations.kt). */
        private val PALETTE = longArrayOf(0xFF2B6CB0, 0xFF9B2C2C, 0xFF2F855A, 0xFFB7791F, 0xFF6B46C1, 0xFFB83280, 0xFF2C7A7B)
    }
}
