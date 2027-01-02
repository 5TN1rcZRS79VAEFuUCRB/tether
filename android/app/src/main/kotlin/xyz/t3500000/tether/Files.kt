package xyz.t3500000.tether

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ComponentName
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.OpenFile
import xyz.t3500000.tether.core.TetherClient

/**
 * What was sent, on its way out of Tether: saved among the phone's own
 * pictures and downloads, or handed to another app. Only ever because
 * someone asked: Tether itself keeps files encrypted.
 */
object Files {
    /** Tether may put files there without asking for the phone's whole storage. */
    val savesByItself = Build.VERSION.SDK_INT >= 29

    /** Save it, and say in which folder. */
    @RequiresApi(29)
    fun save(context: Context, attachment: Attachment, file: OpenFile): String {
        val mime = mime(attachment)
        val own = when {
            mime.startsWith("image/") -> Triple(
                MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), Environment.DIRECTORY_PICTURES, "Pictures",
            )
            mime.startsWith("video/") -> Triple(
                MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), Environment.DIRECTORY_MOVIES, "Movies",
            )
            else -> null
        }
        val downloads = Triple(
            MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), Environment.DIRECTORY_DOWNLOADS, "Downloads",
        )
        // A kind of picture Android doesn't take for one goes with the files.
        for ((where, folder, name) in listOfNotNull(own, downloads)) {
            if (runCatching { write(context, where, folder, attachment, mime, file) }.isSuccess) return name
        }
        throw IOException("Couldn't save it.")
    }

    @RequiresApi(29)
    private fun write(context: Context, where: Uri, folder: String, attachment: Attachment, mime: String, file: OpenFile) {
        val resolver = context.contentResolver
        val values = ContentValues().apply {
            // Android numbers it if the name is taken.
            put(MediaStore.MediaColumns.DISPLAY_NAME, plainName(attachment))
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Tether")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = resolver.insert(where, values) ?: throw IOException("no place for it")
        try {
            resolver.openOutputStream(uri)?.use(file::writeTo) ?: throw IOException("couldn't write it")
            resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (failure: Exception) {
            resolver.delete(uri, null, null)
            throw failure
        }
    }

    /** Send them somewhere with another app. */
    suspend fun share(context: Context, client: TetherClient, attachments: List<Attachment>) {
        val uris = attachments.map { hand(context, client, it) }
        val kinds = attachments.map(::mime).distinct()
        val send = Intent(if (uris.size == 1) Intent.ACTION_SEND else Intent.ACTION_SEND_MULTIPLE)
            .setType(kinds.singleOrNull() ?: if (kinds.all { it.startsWith("image/") }) "image/*" else "*/*")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        if (uris.size == 1) send.putExtra(Intent.EXTRA_STREAM, uris.first())
        else send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        send.clipData = ClipData.newRawUri(null, uris.first()).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
        context.startActivity(Intent.createChooser(send, null))
    }

    /** An invitation to Tether, for any other app: whoever is on Tether doesn't need one. */
    fun invite(context: Context, tether: Tether, client: TetherClient) {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, client.invitation(tether.serverUrl))
        val here = arrayOf(ComponentName(context, MainActivity::class.java))
        context.startActivity(Intent.createChooser(send, null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, here))
    }

    /** Look at it in whichever app opens such files. False if there's none. */
    @SuppressLint("QueryPermissionsNeeded")
    suspend fun open(context: Context, client: TetherClient, attachment: Attachment): Boolean {
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(hand(context, client, attachment), mime(attachment))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return try {
            context.startActivity(view)
            true
        } catch (_: ActivityNotFoundException) {
            false
        }
    }

    /** A decrypted copy another app may read, until Tether next starts. */
    private suspend fun hand(context: Context, client: TetherClient, attachment: Attachment): Uri {
        val from = client.openAttachment(attachment)
        return withContext(Dispatchers.IO) {
            val file = File(File(folder(context), UUID.randomUUID().toString()), plainName(attachment))
            file.parentFile?.mkdirs()
            from.use { file.outputStream().use(from::writeTo) }
            FileProvider.getUriForFile(context, "${context.packageName}.camera", file)
        }
    }

    /** Throw away the copies made for other apps. */
    fun clear(context: Context) {
        folder(context).deleteRecursively()
    }

    private fun folder(context: Context) = File(context.cacheDir, "out")

    /** Only the name: what came in a message mustn't point anywhere else. */
    fun plainName(attachment: Attachment): String =
        attachment.name.substringAfterLast('/').trim().trimStart('.').ifEmpty { "file" }

    /** What kind of file it is, going by its name if the sender's device didn't know. */
    private fun mime(attachment: Attachment): String {
        if (attachment.mime.isNotBlank() && attachment.mime != "application/octet-stream") return attachment.mime
        val ending = attachment.name.substringAfterLast('.', "").lowercase()
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending) ?: "application/octet-stream"
    }
}

fun toast(context: Context, text: String) = Toast.makeText(context, text, Toast.LENGTH_SHORT).show()
