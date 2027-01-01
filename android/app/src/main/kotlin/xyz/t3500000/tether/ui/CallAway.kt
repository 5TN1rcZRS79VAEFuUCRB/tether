package xyz.t3500000.tether.ui

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlin.math.PI
import kotlin.math.roundToInt
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.calls.Away
import xyz.t3500000.tether.calls.Others
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Hues
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.of
import xyz.t3500000.tether.look.title

// Whoever of a group isn't in its call: they were only told of it, and here they can be rung.

/** What comes of it can be seen, for as long as this is on the screen. */
@Composable
private fun Seen(others: Others) = LifecycleStartEffect(others) {
    others.shown++
    onStopOrDispose { others.shown-- }
}

/** All of them in a row, while nobody else is there. */
@Composable
internal fun AwayRow(tether: Tether, others: Others, away: List<Away>, over: Boolean, modifier: Modifier, onRing: (Away) -> Unit) {
    Seen(others)
    Column(
        // Over your own picture it needs a ground.
        modifier.then(if (over) Modifier.padding(horizontal = 8.dp).onPicture(18).padding(vertical = 10.dp) else Modifier).fillMaxWidth(),
        Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally,
    ) {
        Text("Tap someone to ring them", color = Shade.dim, style = look(14.5))
        LazyRow(
            // From the first to the last edge, so that whoever comes after them can be seen.
            Modifier.fillMaxWidth(), contentPadding = PaddingValues(horizontal = 8.dp), horizontalArrangement = Arrangement.Center,
        ) { items(away, key = { it.userId }) { who -> AwayFace(tether, who, over) { onRing(who) } } }
    }
}

/** How far it is from the middle of their picture to the ring around it, and to the first and the last of its waves. */
private const val RING = 32f
private const val WAVES = 12f
private const val EACH = 78

@Composable
private fun AwayFace(tether: Tether, who: Away, over: Boolean, onRing: () -> Unit) {
    val hue = Hues.of(who.name)
    val ground = if (over) Shade.side else Shade.ground
    val touch = LocalHapticFeedback.current
    val source = remember { MutableInteractionSource() }
    val ring = {
        touch.performHapticFeedback(HapticFeedbackType.ContextClick)
        onRing()
    }
    // Nothing waves with movement switched off, but it can be seen all the same.
    val wave = if (!who.rings || Looks.still) null
    else rememberInfiniteTransition(label = "rings").animateFloat(0f, 1f, infiniteRepeatable(tween(1800, easing = LinearEasing)), "wave")
    Column(
        Modifier.width(EACH.dp).clickable(source, null, enabled = !who.rings, role = Role.Button, onClick = ring).padding(top = 10.dp)
            .clearAndSetSemantics {
                role = Role.Button
                contentDescription = who.says
                liveRegion = LiveRegionMode.Polite
                onClick { ring(); true }
            },
        Arrangement.spacedBy(7.dp), Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.size((2 * RING).dp).drawBehind {
                if (who.rings) rung(hue, wave?.value) else dots(lerp(ground, Shade.faint, 0.6f), RING.dp.toPx())
            },
            Alignment.Center,
        ) {
            Avatar(
                who.name, 54.dp, rememberPicture(tether, who.userId),
                (if (who.rings) Modifier else Modifier.graphicsLayer { alpha = 0.5f; colorFilter = faded }).clip(CircleShape)
                    .indication(source, LocalIndication.current),
            )
            Box(
                // It lies over the ring, with room around it.
                Modifier.offset(24.dp, 23.dp).size(32.dp).background(ground, CircleShape).padding(3.dp)
                    .background(if (who.rings) hue.line else Shade.higher, CircleShape),
                Alignment.Center,
            ) { Icon(who.bell, null, tint = if (who.rings) hue.on else Shade.ink, across = 15.dp) }
        }
        Text(
            who.news ?: who.name, Modifier.padding(horizontal = 2.dp), if (who.news != null) hue.line else Shade.dim,
            style = look(14.0, if (who.news != null) FontWeight.SemiBold else FontWeight.Medium), maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}

private val Away.bell get() = if (rings) Sign.BellRing else Sign.Bell

/** Whoever isn't there hangs on dots: a whole number of them. */
private fun DrawScope.dots(colour: Color, far: Float) {
    val dot = 1.5f * density
    val around = 2 * PI.toFloat() * far
    val each = around / (around / (7.8f * density)).roundToInt()
    drawCircle(colour, far, style = Stroke(2.6f * density, cap = StrokeCap.Round, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dot, each - dot))))
}

/** It rings where they are. [wave]: how far it has come, if it moves. */
private fun DrawScope.rung(hue: Hue, wave: Float?) {
    drawCircle(hue.ring, RING * density, style = Stroke(3 * density))
    for (one in 0..1) {
        val far = if (wave == null) (one + 1) / 2.4f else (wave + one / 2f) % 1f
        drawCircle(hue.ring, (RING + WAVES * far) * density, alpha = 0.55f * (1 - far), style = Stroke(3 * density))
    }
}

/** And in a list, once somebody is. */
@Composable
internal fun AwaySheet(tether: Tether, others: Others, onRing: (Away) -> Unit, onDone: () -> Unit) {
    val away by others.away.collectAsStateWithLifecycle()
    // By now everybody is there.
    if (away.isEmpty()) LaunchedEffect(Unit) { onDone() }
    Seen(others)
    Sheet(onDone) {
        Column(Modifier.padding(horizontal = 4.dp)) {
            Text("Not in the call", Modifier.padding(bottom = 6.dp).semantics { heading() }, style = title(19.0))
            for (who in away) key(who.userId) { AwayLine(tether, who) { onRing(who) } }
        }
    }
}

@Composable
private fun AwayLine(tether: Tether, who: Away, onRing: () -> Unit) {
    val hue = Hues.of(who.name)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp).clearAndSetSemantics {
            role = Role.Button
            contentDescription = who.says
            liveRegion = LiveRegionMode.Polite
            onClick { onRing(); true }
        },
        Arrangement.spacedBy(13.dp), Alignment.CenterVertically,
    ) {
        Avatar(who.name, 44.dp, rememberPicture(tether, who.userId))
        // As wide as the name is, or it wouldn't reach their second colour.
        Box(Modifier.weight(1f)) {
            Text(who.name, style = look(16.5, FontWeight.SemiBold).of(hue), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        val words = if (who.news != null) hue.line else Shade.ink
        Row(
            Modifier.clip(RoundedCornerShape(12.dp)).background(if (who.news != null) lerp(Shade.up, hue.line, 0.2f) else LocalGround.current.button)
                .clickable(enabled = !who.rings, role = Role.Button, onClick = onRing).heightIn(min = 40.dp).padding(horizontal = 15.dp),
            Arrangement.spacedBy(9.dp), Alignment.CenterVertically,
        ) {
            Icon(who.bell, null, tint = words, across = 18.dp)
            Text(who.news ?: "Ring", color = words, style = look(15.0, FontWeight.SemiBold), maxLines = 1)
        }
    }
}
