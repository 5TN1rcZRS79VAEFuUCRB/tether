package xyz.t3500000.tether

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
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

    fun get(userId: String): ImageBitmap? = cache.getOrPut(userId) { read(client(), userId) }

    private fun read(client: TetherClient?, userId: String): ImageBitmap? = runCatching {
        val bytes = client?.picture(userId) ?: return@runCatching null
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
    }.getOrNull()

    /** Read these before anybody asks for them: what's on its way onto the screen would have to wait for each. */
    suspend fun look(client: TetherClient, userIds: Collection<String>) {
        val new = userIds.filter { it !in cache }
        if (new.isEmpty()) return
        val version = versionState.value
        val read = withContext(Dispatchers.IO) { new.associateWith { id -> read(client, id)?.also { it.prepareToDraw() } } }
        // One of them may have changed meanwhile.
        if (version == versionState.value) read.forEach { (id, picture) -> if (id !in cache) cache[id] = picture }
    }

    fun changed(userId: String) {
        cache.remove(userId)
        versionState.value++
    }
}
