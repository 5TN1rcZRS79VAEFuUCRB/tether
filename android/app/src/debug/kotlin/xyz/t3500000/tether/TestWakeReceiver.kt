package xyz.t3500000.tether

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/** `adb shell am broadcast -a xyz.t3500000.tether.TEST_WAKE -n …`: the same as a push arriving. */
class TestWakeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val done = goAsync()
        CoroutineScope(Dispatchers.Default).launch {
            try {
                (context.applicationContext as TetherApp).tether.wake()
            } finally {
                done.finish()
            }
        }
    }
}
