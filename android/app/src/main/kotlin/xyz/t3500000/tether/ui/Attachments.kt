package xyz.t3500000.tether.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.Hops
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalOrigins
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.landing
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.speaker

/** Pictures sent together, one at a time: swipe sideways for the next. Other files are listed under them. */
@Composable
internal fun AlbumView(client: TetherClient, members: List<Message>, hop: Hops.Hop?, onSave: (List<Attachment>) -> Unit, onMenu: () -> Unit) {
    val all = members.mapNotNull { message -> (message.body as? MessageBody.Attachment)?.attachment?.let { message to it } }
    val (pictures, others) = all.partition { (_, attachment) -> attachment.viewable }
    val sights = remember(pictures) { pictures.map { (message, shown) -> Sight(shown, message) } }
    val open = LocalViewer.current
    val pager = rememberPagerState { pictures.size }
    val room = remember(pictures) { albumPage(pictures.map { it.second }) }
    val hue = speaker
    val origins = LocalOrigins.current
    // The one that's shown on the whole screen.
    val large by remember(origins, sights) { derivedStateOf { sights.indexOfFirst { it.id == origins.away } } }
    val here by animateFloatAsState(if (large < 0) 1f else 0f, tween(150))
    // Turned to another one there: that goes back into its place from there.
    LaunchedEffect(large) { if (large >= 0) pager.scrollToPage(large) }
    Column(Modifier.padding(vertical = 2.dp), Arrangement.spacedBy(6.dp)) {
        if (pictures.isNotEmpty()) {
            Box(Modifier.landing(hop?.pictures).clip(RoundedCornerShape(13.dp)).background(Shade.up)) {
                HorizontalPager(pager, Modifier.size(room), pageSpacing = Hops.BESIDE.dp) { page ->
                    val sight = sights[page]
                    val place = "${page + 1} of ${pictures.size}".takeIf { pictures.size > 1 }
                    if (sight.attachment.mime.startsWith("video/")) {
                        VideoMessage(client, sight, open, onMenu, room, place)
                    } else {
                        Picture(client, sight, open, onMenu, room, place)
                    }
                }
                if (pictures.size > 1) {
                    val corner = Modifier.align(Alignment.TopEnd).graphicsLayer { alpha = here }.clearAndSetSemantics {}
                    OnPicture("${pager.currentPage + 1}/${pictures.size}", corner)
                }
            }
        }
        if (pictures.size > 1) {
            Row(Modifier.width(room.width), Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally)) {
                repeat(pictures.size) { page ->
                    Box(Modifier.size(6.dp).background(if (page == pager.currentPage) hue.line else Shade.highest, CircleShape))
                }
            }
        }
        others.forEach { (message, attachment) ->
            AttachmentView(client, message, attachment.copy(caption = null), hop, onSave = { onSave(listOf(attachment)) }, onMenu = onMenu)
        }
        all.map { it.second }.filter { it.caption != null }.forEach { Box(Modifier.landing(hop?.words)) { FormattedText(it.caption!!, it.emojis) } }
    }
}

@Composable
internal fun AttachmentView(
    client: TetherClient,
    message: Message,
    attachment: Attachment,
    /** It's on its way here. */
    hop: Hops.Hop?,
    onSave: () -> Unit,
    onMenu: () -> Unit,
) {
    val open = LocalViewer.current
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val sight = remember(attachment, message) { Sight(attachment, message) }
    var opening by remember { mutableStateOf(false) }
    val card = @Composable {
        FileCard(
            client,
            attachment,
            onOpen = {
                // A big one takes a while to get here: not twice.
                if (!opening) scope.launch {
                    opening = true
                    try { openFile(context, client, attachment) } finally { opening = false }
                }
            },
            onSave,
            onMenu,
        )
    }
    Column(Modifier.padding(vertical = 2.dp), Arrangement.spacedBy(6.dp)) {
        Box(Modifier.landing(if (attachment.viewable) hop?.pictures else hop?.files?.get(message.id))) {
            if (attachment.viewable && attachment.mime.startsWith("video/")) {
                VideoMessage(client, sight, open, onMenu)
            } else if (attachment.viewable) {
                Picture(client, sight, open, onMenu) { card() }
            } else if (attachment.mime.startsWith("audio/")) {
                Column {
                    Text(attachment.name, color = Shade.dim, style = sizeWords)
                    VoiceMessage(client, attachment)
                }
            } else {
                card()
            }
        }
        attachment.caption?.let { Box(Modifier.landing(hop?.words)) { FormattedText(it, attachment.emojis) } }
    }
}

private val fileWords = look(15.0, FontWeight.SemiBold)
private val sizeWords = look(12.5)

/** A file: a tap opens it, the arrow saves it. */
@Composable
private fun FileCard(client: TetherClient, attachment: Attachment, onOpen: () -> Unit, onSave: () -> Unit, onMenu: () -> Unit) {
    // How many percent are here, from when it's asked for.
    var asked by remember { mutableIntStateOf(0) }
    var here by remember { mutableStateOf<UByte?>(null) }
    LaunchedEffect(asked) {
        if (asked == 0) return@LaunchedEffect
        delay(600)
        do {
            here = client.downloaded(attachment)
            delay(200)
        } while (here != null)
    }
    val hue = speaker
    Row(
        Modifier.widthIn(max = 330.dp).clip(RoundedCornerShape(12.dp)).background(Shade.up)
            .combinedClickable(onClickLabel = "open it", onLongClickLabel = "open its menu", onLongClick = onMenu) { asked++; onOpen() }
            .padding(start = 10.dp, top = 10.dp, bottom = 10.dp, end = 4.dp),
        Arrangement.spacedBy(11.dp),
        Alignment.CenterVertically,
    ) {
        Box(Modifier.size(38.dp).background(hue.middle, RoundedCornerShape(9.dp)), Alignment.Center) {
            Icon(if (attachment.mime.startsWith("image/")) Sign.Image else Sign.FileText, null, tint = hue.line, across = 20.dp)
        }
        Column(Modifier.weight(1f, fill = false)) {
            Text(attachment.name, style = fileWords, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            Text(here?.let { "$it% of ${size(attachment.size)}" } ?: size(attachment.size), color = Shade.dim, style = sizeWords)
        }
        SignButton("Save", Sign.Download, across = 19.dp, room = 38.dp, tint = Shade.dim) { asked++; onSave() }
    }
}

internal fun size(bytes: ULong): String = when {
    bytes >= 1_000_000u -> "%.1f MB".format(bytes.toDouble() / 1_000_000)
    bytes >= 1_000u -> "${bytes / 1_000u} KB"
    else -> "$bytes bytes"
}
