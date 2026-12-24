package xyz.t3500000.tether

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException

/**
 * A photo taken with the phone's camera app to send. It goes through
 * Tether's own cache, not the gallery, and is deleted once read.
 */
object Photos {
    private const val LONGEST = 4096

    private fun file(context: Context) = File(context.cacheDir, "camera/photo.jpg")

    /** Where the camera app should put it. */
    fun target(context: Context): Uri {
        val file = file(context)
        file.parentFile?.mkdirs()
        file.delete()
        return FileProvider.getUriForFile(context, "${context.packageName}.camera", file)
    }

    /** A photo made small enough for a notification, as a JPEG. */
    fun small(photo: ByteArray): ByteArray? {
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(photo, 0, photo.size, size)
        var sample = 1
        while (maxOf(size.outWidth, size.outHeight) / sample > 1600) sample *= 2
        val decoded = BitmapFactory.decodeByteArray(photo, 0, photo.size, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
        val turn = upright(ExifInterface(photo.inputStream()))
        val shown = if (turn == 0f) decoded
        else Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, Matrix().apply { postRotate(turn) }, true)
        return ByteArrayOutputStream().also { shown.compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray()
    }

    private fun upright(exif: ExifInterface) = when (exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, 0)) {
        ExifInterface.ORIENTATION_ROTATE_90 -> 90f
        ExifInterface.ORIENTATION_ROTATE_180 -> 180f
        ExifInterface.ORIENTATION_ROTATE_270 -> 270f
        else -> 0f
    }

    fun discard(context: Context) {
        file(context).delete()
    }

    /** The photo upright as a fresh JPEG, which leaves out where it was taken. */
    fun take(context: Context): ByteArray {
        val file = file(context)
        try {
            val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(file.path, size)
            var sample = 1
            while (maxOf(size.outWidth, size.outHeight) / sample > LONGEST) sample *= 2
            val photo = BitmapFactory.decodeFile(file.path, BitmapFactory.Options().apply { inSampleSize = sample })
                ?: throw IOException("Couldn't read the photo.")
            val turn = upright(ExifInterface(file.path))
            val upright = if (turn == 0f) photo
            else Bitmap.createBitmap(photo, 0, 0, photo.width, photo.height, Matrix().apply { postRotate(turn) }, true)
            return ByteArrayOutputStream().also { upright.compress(Bitmap.CompressFormat.JPEG, 90, it) }.toByteArray()
        } finally {
            file.delete()
        }
    }
}
