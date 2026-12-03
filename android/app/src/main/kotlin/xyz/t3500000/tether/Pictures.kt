package xyz.t3500000.tether

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import xyz.t3500000.tether.core.TetherClient

/**
 * Profile pictures (end-to-end encrypted; the core fetches and decrypts
 * them), decoded once and kept until they change. Used on the main thread.
 */
class Pictures(private val client: () -> TetherClient?) {
    private val cache = HashMap<String, ImageBitmap?>()
    private val versionState = MutableStateFlow(0)

    /** Goes up whenever someone's picture changes, so what shows pictures redraws. */
    val version: StateFlow<Int> = versionState

    fun get(userId: String): ImageBitmap? = cache.getOrPut(userId) {
        runCatching {
            val bytes = client()?.picture(userId) ?: return@runCatching null
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
        }.getOrNull()
    }

    fun changed(userId: String) {
        cache.remove(userId)
        versionState.value++
    }
}
