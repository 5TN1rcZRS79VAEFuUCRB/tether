package xyz.t3500000.tether

import android.util.Log
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Firebase wakes Tether with an empty "message", "inbox" (nothing to notify
 * about) or "ring" push; Tether then
 * fetches what's waiting from its own server and decrypts it here.
 */
class PushService : FirebaseMessagingService() {
    private val tether get() = (application as TetherApp).tether

    override fun onNewToken(token: String) {
        tether.registerPush(token)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        val wake = message.data["wake"]
        Log.i("Tether", "woken by push: $wake")
        // Android gives a high-priority push about twenty seconds.
        runBlocking {
            val done = withTimeoutOrNull(9_000) { tether.wake() } ?: false
            if (!done && wake == "message") {
                // Something is there all the same: say so, and try again.
                tether.notifications.behind()
                CatchUp.schedule(this@PushService)
            }
            // Let the app react to what arrived (ring, notify) before Android
            // may put the process back to sleep.
            withTimeoutOrNull(6_000) { tether.notifications.settled() }
            // For the next one.
            withTimeoutOrNull(4_000) { tether.fetchLooks() }
        }
    }

    /** Google gave up on some: they may have been about anything. */
    override fun onDeletedMessages() {
        CatchUp.schedule(this)
    }
}
