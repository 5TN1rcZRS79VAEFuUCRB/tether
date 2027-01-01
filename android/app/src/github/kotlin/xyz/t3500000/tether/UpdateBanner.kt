package xyz.t3500000.tether

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.ui.Banner

/**
 * A newer Tether is out: get and install it.
 *
 * @param here you're looking at the list. One that's found meanwhile waits until you're back at it: the banner would move
 * the chats away from under your finger.
 */
@Composable
fun UpdateBanner(tether: Tether, here: Boolean) {
    val client by tether.client.collectAsStateWithLifecycle()
    val found by tether.updates.state.collectAsStateWithLifecycle()
    var known by remember { mutableStateOf(found != null) }
    LifecycleStartEffect(client, here) {
        if (here) {
            known = tether.updates.state.value != null
            tether.updates.check()
        }
        onStopOrDispose { }
    }
    val update = found?.takeIf { known } ?: return
    val version = update.release.version
    val percent = update.percent
    Banner {
        Row(Modifier.fillMaxWidth().heightIn(min = 34.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Text(
                update.problem ?: when {
                    percent != null -> "Getting Tether $version…"
                    update.installing -> "Installing Tether $version…\nTether closes when it's done."
                    update.file != null -> "Tether $version is ready."
                    else -> "Tether $version is out."
                },
                Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                style = look(15.0),
            )
            if (percent != null) {
                Text("$percent%", Modifier.padding(end = 4.dp), Shade.dim, style = look(15.0))
            } else if (!update.installing) {
                val what = if (update.problem != null) "Try Again" else if (update.file != null) "Install" else "Update"
                MainButton(what, small = true) { tether.updates.go() }
            }
        }
        val line = Modifier.fillMaxWidth().padding(top = 8.dp, end = 4.dp)
        if (percent != null) {
            LinearProgressIndicator(
                { percent / 100f }, line, LocalMine.current.line, Shade.highest, gapSize = 0.dp, drawStopIndicator = {},
            )
        } else if (update.installing) {
            LinearProgressIndicator(line, LocalMine.current.line, Shade.highest, gapSize = 0.dp)
        }
    }
}
