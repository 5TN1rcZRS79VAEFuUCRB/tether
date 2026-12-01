package xyz.t3500000.tether

import android.util.Log
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Firebase wakes Tether with an empty "inbox" or "ring" push; Tether then
 * fetches what's waiting from its own server and decrypts it here.
 */
class PushService : FirebaseMessagingService() {
    private val tether get() = (application as TetherApp).tether

    override fun onNewToken(token: String) {
        tether.registerPush(token)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        Log.i("Tether", "woken by push: ${message.data["wake"]}")
        // Android gives a high-priority push about ten seconds.
        runBlocking {
            withTimeoutOrNull(9_000) {
                tether.wake()
                // Let the app react to what arrived (ring, notify) before Android
                // may put the process back to sleep.
                delay(500)
            }
        }
    }
}
