package xyz.t3500000.tether

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.IntentCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import xyz.t3500000.tether.calls.toAskForCall
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.ui.App
import xyz.t3500000.tether.ui.Today
import xyz.t3500000.tether.ui.isLocked

class MainActivity : ComponentActivity() {
    private val tether get() = (application as TetherApp).tether

    /** There's a call to be seen, over the lock screen too. */
    private var shows = false

    /** Tether may be over the lock screen, with nothing but that call: it has been allowed there since it was last out of sight. */
    private var overLock by mutableStateOf(false)

    @OptIn(ExperimentalCoroutinesApi::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Always dark, with light signs on the bars.
        enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
        setContent { App(tether, overLock) }
        if (savedInstanceState == null) handle(intent)
        // A ringing or ongoing call shows over the lock screen and wakes it;
        // not one tucked behind the chat, which would show the chat there.
        lifecycleScope.launch {
            val callShown = tether.calls.active.flatMapLatest { call -> call?.hidden?.map { !it } ?: flowOf(false) }
            combine(tether.calls.ringing, callShown) { ringing, shown -> ringing != null || shown }.distinctUntilChanged().collectLatest { shown ->
                if (shows && !shown) {
                    // When it's answered, there's neither for an instant.
                    delay(50)
                    // Over the lock screen Tether was only there for that, and goes with it: Android 16 takes five seconds to cover it.
                    if (isLocked && started) moveTaskToBack(true)
                }
                showWhenLocked(shown)
            }
        }
    }

    override fun onStart() {
        super.onStart()
        Looks.follow(this)
        Today.look(this)
    }

    override fun onStop() {
        super.onStop()
        overLock = shows
    }

    private val started get() = lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    /** As for the phone's own calls: a key for the volume makes the ringing quiet. */
    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        val volume = keyCode == KeyEvent.KEYCODE_VOLUME_DOWN || keyCode == KeyEvent.KEYCODE_VOLUME_UP || keyCode == KeyEvent.KEYCODE_VOLUME_MUTE
        return (volume && tether.calls.hush()) || super.onKeyDown(keyCode, event)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent?) {
        val conversation = intent?.getStringExtra(Notifications.EXTRA_CONVERSATION)
        when (intent?.action) {
            Notifications.ACTION_OPEN -> conversation?.let { tether.openRequest.value = it }
            Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE -> {
                val files = if (intent.action == Intent.ACTION_SEND) {
                    listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
                } else {
                    IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
                }
                // Only what another app hands out: never a path, which could be one of Tether's own files.
                val theirs = files.filter { it.scheme == "content" && it.authority?.startsWith(packageName) != true }
                val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty()
                // One of the chats offered in the share sheet, if that's what was chosen.
                val chat = intent.getStringExtra(ShortcutManagerCompat.EXTRA_SHORTCUT_ID)
                if (text.isNotBlank() || theirs.isNotEmpty()) tether.shareRequest.value = Tether.Shared(text, theirs, chat)
            }
            Notifications.ACTION_CALL -> conversation?.let {
                tether.notifications.clearMessages(it)
                tether.openRequest.value = it
                tether.callRequest.value = it to intent.getBooleanExtra(Notifications.EXTRA_VIDEO, false)
            }
            Notifications.ACTION_JOIN -> conversation?.let {
                tether.notifications.clearMessages(it)
                tether.openRequest.value = it
                tether.joinRequest.value = it
            }
            Notifications.ACTION_SHOW_CALL -> tether.calls.active.value?.hidden?.value = false
            Notifications.ACTION_ANSWER -> {
                val call = intent.getStringExtra(Notifications.EXTRA_CALL) ?: return
                conversation ?: return
                val video = intent.getBooleanExtra(Notifications.EXTRA_VIDEO, false)
                tether.calls.answering()
                // With nothing to wait for, the call is there as Tether opens.
                if (tether.client.value != null && toAskForCall(video).isEmpty()) tether.calls.join(conversation, call, video)
                else tether.answerRequest.value = Tether.Answer(conversation, call, video)
            }
        }
    }

    private fun showWhenLocked(on: Boolean) {
        shows = on
        overLock = on || overLock && started
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(on)
            setTurnScreenOn(on)
        } else {
            @Suppress("DEPRECATION")
            val flags = WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON
            if (on) window.addFlags(flags) else window.clearFlags(flags)
        }
    }

    companion object {
        /**
         * Opens Tether from outside, as from a notification. What lies over
         * it (a picker, a question of Android's) goes, or there'd be a second
         * Tether on top of that. The category is only there to tell it from
         * the ones of 0.3.0 and before, which Android would go on using,
         * without the flags.
         */
        fun opened(context: Context, action: String): Intent = Intent(context, MainActivity::class.java)
            .setAction(action)
            .addCategory(Intent.CATEGORY_DEFAULT)
            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    }
}
