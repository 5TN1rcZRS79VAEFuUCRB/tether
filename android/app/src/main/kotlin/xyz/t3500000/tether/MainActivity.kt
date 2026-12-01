package xyz.t3500000.tether

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import xyz.t3500000.tether.ui.App
import xyz.t3500000.tether.ui.TetherTheme

class MainActivity : ComponentActivity() {
    private val tether get() = (application as TetherApp).tether

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent { TetherTheme { App(tether) } }
        if (savedInstanceState == null) handle(intent)
        // A ringing or ongoing call shows over the lock screen and wakes it.
        lifecycleScope.launch {
            combine(tether.calls.ringing, tether.calls.active) { ringing, active -> ringing != null || active != null }
                .collect(::showWhenLocked)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent?) {
        val conversation = intent?.getStringExtra(Notifications.EXTRA_CONVERSATION)
        when (intent?.action) {
            Notifications.ACTION_OPEN -> conversation?.let { tether.openRequest.value = it }
            Notifications.ACTION_ANSWER -> {
                val call = intent.getStringExtra(Notifications.EXTRA_CALL) ?: return
                conversation ?: return
                tether.notifications.stopRinging()
                tether.answerRequest.value =
                    Tether.Answer(conversation, call, intent.getBooleanExtra(Notifications.EXTRA_VIDEO, false))
            }
        }
    }

    private fun showWhenLocked(on: Boolean) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(on)
            setTurnScreenOn(on)
        } else {
            @Suppress("DEPRECATION")
            val flags = WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON
            if (on) window.addFlags(flags) else window.clearFlags(flags)
        }
    }
}
