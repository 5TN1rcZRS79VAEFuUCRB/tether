package xyz.t3500000.tether.ui

import android.app.KeyguardManager
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleStartEffect
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

internal val Context.isLocked get() = getSystemService(KeyguardManager::class.java).isKeyguardLocked

/** The phone is locked, and Tether to be seen all the same, as it is for a call. Android doesn't tell when it's unlocked. */
@Composable
internal fun phoneIsLocked(): Boolean {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var locked by remember { mutableStateOf(context.isLocked) }
    LifecycleStartEffect(Unit) {
        locked = context.isLocked
        val looks = scope.launch {
            while (locked) {
                delay(100)
                locked = context.isLocked
            }
        }
        onStopOrDispose { looks.cancel() }
    }
    return locked
}

/** What isn't for a locked phone: Android asks for the finger or the PIN first. */
internal fun Context.unlocked(then: () -> Unit) {
    val activity = findActivity()
    if (activity == null || !isLocked) return then()
    getSystemService(KeyguardManager::class.java).requestDismissKeyguard(
        activity,
        object : KeyguardManager.KeyguardDismissCallback() {
            override fun onDismissSucceeded() = then()
        },
    )
}
