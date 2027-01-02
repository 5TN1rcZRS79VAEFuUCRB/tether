package xyz.t3500000.tether

import android.app.Application
import androidx.compose.runtime.Composable
import kotlinx.coroutines.CoroutineScope

/** Said behind the version: the app from GitHub has the same name and number, but neither can update the other. */
const val VERSION_FROM = " (Google Play)"

/** Google Play brings newer versions, and an app from there may not get them in any other way. */
@Suppress("UNUSED_PARAMETER")
class Updates(app: Application, scope: CoroutineScope, tether: Tether)

@Suppress("UNUSED_PARAMETER")
@Composable
fun UpdateBanner(tether: Tether, here: Boolean) {
}
