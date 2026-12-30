package xyz.t3500000.tether.look

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.flow.collectLatest

/** Somebody on the line over the chats. */
data class Mate(val id: String, val name: String, val hue: Hue, val picture: ImageBitmap?, val typing: Boolean)

/**
 * Everybody you know on one line, over the chats: a tap opens the one with them. It's drawn from its beginning unless it was `there`
 * a moment ago, and holds still while `waits`, as something else moves then.
 */
@Composable
fun PeopleLine(mates: List<Mate>, modifier: Modifier = Modifier, there: Boolean = false, waits: () -> Boolean = { false }, onTap: (Mate) -> Unit) {
    val motion = remember { Motion(Line(thick = 3.2f, slack = 1.2f, deepest = 18f), sways = 0.4f, lasts = 12f) }
    val line = motion.line
    val brush = remember { LineBrush(line) }
    val still = Looks.still
    val wait by rememberUpdatedState(waits)
    LaunchedEffect(still) { if (!still) snapshotFlow { wait() }.collectLatest { if (!it) motion.move() } }
    // As high as the names below the pictures ask for.
    val high = 75.dp + with(LocalDensity.current) { 13.sp.toDp() } * 1.45f
    val seats = remember(mates.size) { Seats.besideEachOther(mates.size) }
    // It goes from left to right, also where people read the other way.
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        BoxWithConstraints(modifier.fillMaxWidth().height(high)) {
            val wide = max(maxWidth, (mates.size * Seats.APART + 10).dp)
            // Before anything is drawn.
            DisposableEffect(mates, wide, high, still) {
                // It comes from beside the screen and goes on beyond it.
                line.set(
                    Size(wide.value, high.value), mates.zip(seats) { mate, seat -> Line.Tied(mate.id, mate.hue) to seat },
                    seats.firstOrNull()?.let { Line.End(Offset(-12f, it.at.y), null) },
                    seats.lastOrNull()?.let { Line.End(Offset(wide.value + 12, it.at.y), null) },
                    calm = still,
                    // They come with the page, if that's coming.
                    there = there || waits(),
                )
                for (mate in mates) line.setLoud(mate.id, if (mate.typing) 0.5f else 0f)
                motion.wake()
                onDispose {}
            }
            Box(
                Modifier.horizontalScroll(rememberScrollState()).size(wide, high).drawWithContent {
                    drawContent()
                    motion.picture
                    inDp {
                        for (knot in line.knots) knot.who.hue?.let { brush.ring(this, knot, it, 7f) }
                        brush.draw(this, Shade.side)
                    }
                },
            ) {
                mates.forEachIndexed { at, mate ->
                    key(mate.id) {
                        val seat = seats[at]
                        // They never go far from where they belong.
                        Box(
                            Modifier.offset((seat.at.x - Seats.APART / 2).dp).size(Seats.APART.dp, high)
                                .clickable(null, Focused, role = Role.Button) {
                                    line.pluck(mate.id, 260f)
                                    motion.wake()
                                    onTap(mate)
                                }.semantics { contentDescription = if (mate.typing) "${mate.name}, typing" else mate.name },
                            contentAlignment = Alignment.TopCenter,
                        ) {
                            val across = Seats.ACROSS - 2 * line.thick - 4
                            Avatar(
                                mate.name, across.dp, mate.picture,
                                Modifier.offset(y = (seat.at.y - across / 2).dp).goesWith(motion, mate.id, seat.at, picture = true),
                            )
                            Text(
                                mate.name,
                                Modifier.offset(y = (seat.at.y + Seats.ACROSS / 2 + 5).dp).goesWith(motion, mate.id, seat.at, picture = false)
                                    .widthIn(max = (Seats.APART - 6).dp).clearAndSetSemantics {},
                                color = mate.hue.name, style = nameWords, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }
    }
}

private val nameWords = look(13.0, FontWeight.Medium)
