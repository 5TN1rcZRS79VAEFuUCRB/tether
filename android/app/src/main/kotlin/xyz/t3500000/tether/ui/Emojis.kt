package xyz.t3500000.tether.ui

import android.graphics.Paint
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.input.OutputTransformation
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.EmojiLook
import xyz.t3500000.tether.Emojis
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.CustomEmoji
import xyz.t3500000.tether.core.Message
import xyz.t3500000.tether.core.MessageBody
import xyz.t3500000.tether.core.OfferedEmoji
import xyz.t3500000.tether.core.Reaction
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.emojiBefore
import xyz.t3500000.tether.core.emojiInPlace
import xyz.t3500000.tether.core.emojiPlaces
import xyz.t3500000.tether.look.Bunch
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.Looks
import xyz.t3500000.tether.look.RowWords
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.row

// Emojis, and above all those that people made themselves out of a picture.

/** What those look like, and which of them are yours. */
val LocalEmojis = staticCompositionLocalOf<Emojis> { error("Nobody has said whose emojis.") }

@Composable
internal fun rememberLook(id: String): EmojiLook {
    val all = LocalEmojis.current
    return remember(all, id) { all.look(id) }
}

/** One that somebody made, as large as there's room for. While it's still on its way there's only the room. */
@Composable
internal fun MadeEmoji(look: EmojiLook, modifier: Modifier = Modifier) {
    DisposableEffect(look) {
        look.show(true)
        onDispose { look.show(false) }
    }
    val still = Looks.calm
    LifecycleStartEffect(look, still) {
        if (!still) look.move(true)
        onStopOrDispose { if (!still) look.move(false) }
    }
    val late = remember(look) { !look.here }
    Box(modifier.onSizeChanged { look.needs(maxOf(it.width, it.height)) }) {
        // With a layer of its own nothing else is drawn again when it moves.
        if (look.here) Image(look, null, Modifier.fillMaxSize().appearing(late && !still).then(if (look.moves) Modifier.graphicsLayer() else Modifier))
    }
}

/** A usual one, or one that somebody made: then the text is its name between two colons. */
internal class Emoji(val text: String, val custom: CustomEmoji? = null) {
    /** What one reacts with. */
    val sent get() = custom?.id ?: text

    /** Some are written with a mark that asks for the emoji, and mean the same without it. */
    private val same get() = sent.replace("\uFE0F", "")
    override fun equals(other: Any?) = other is Emoji && same == other.same
    override fun hashCode() = same.hashCode()
}

internal val CustomEmoji.written get() = Emoji(":$name:", this)
internal val Reaction.what get() = Emoji(emoji, custom)

/** The name as a screen reader says it. */
internal fun spoken(name: String) = name.trim(':').replace('_', ' ')

internal val Emoji.spoken get() = if (custom == null) text else spoken(text)

/** One among words of that [style]: if somebody made it, that high and wide. One that can't be had any more is only its name. */
@Composable
internal fun EmojiSign(emoji: Emoji, style: TextStyle, side: TextUnit, modifier: Modifier = Modifier) {
    val look = emoji.custom?.let { rememberLook(it.id) }
    if (look != null && !look.gone) MadeEmoji(look, modifier.size(with(LocalDensity.current) { side.toDp() }))
    else Text(emoji.text, modifier.widthIn(max = 160.dp), style = style, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

/** How large they are among words, in em. */
internal const val AMONG_WORDS = 1.45f

/** The same between the letters of a text, by its id there. */
internal fun inText(look: EmojiLook) = InlineTextContent(Placeholder(AMONG_WORDS.em, AMONG_WORDS.em, PlaceholderVerticalAlign.TextCenter)) {
    MadeEmoji(look, Modifier.fillMaxSize())
}

/** Those that somebody made in what has been said there, and what people think of it. */
internal fun List<Message>.made(): List<CustomEmoji> = flatMap { message ->
    val said = when (val body = message.body) {
        is MessageBody.Text -> body.emojis
        is MessageBody.Attachment -> body.attachment.emojis
        else -> emptyList()
    }
    said + message.reactions.mapNotNull { it.custom }
}.distinctBy { it.id }

/** At most this many of a message can be kept from its menu. */
private const val MOST_TO_SAVE = 6

/** To keep what somebody else made as one of yours. */
@Composable
internal fun SaveEmojis(those: List<CustomEmoji>, onSave: (CustomEmoji) -> Unit) {
    val all = LocalEmojis.current
    val own by all.own.collectAsStateWithLifecycle()
    val others = those.filter { one -> own.none { it.id == one.id } && !all.look(one.id).gone }.take(MOST_TO_SAVE)
    if (others.isEmpty()) return
    Bunch {
        others.forEach { one ->
            Row(Modifier.clickable(role = Role.Button) { onSave(one) }.row(), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.width(24.dp), Alignment.Center) { MadeEmoji(rememberLook(one.id), Modifier.requiredSize(28.dp)) }
                Spacer(Modifier.width(13.dp))
                RowWords("Save :${one.name}:")
            }
        }
    }
}

/** Yours, to choose one of them. They scroll from one edge of the sheet to the other, which leaves that much [aside]. */
@Composable
internal fun OwnEmojis(aside: Dp, onPick: (Emoji) -> Unit) {
    val own by LocalEmojis.current.own.collectAsStateWithLifecycle()
    if (own.isEmpty()) return
    LazyRow(
        Modifier.layout { measurable, room ->
            val more = aside.roundToPx()
            val wide = room.maxWidth + more * 2
            val all = measurable.measure(room.copy(minWidth = wide, maxWidth = wide))
            layout(room.maxWidth, all.height) { all.placeRelative(-more, 0) }
        },
        contentPadding = PaddingValues(horizontal = aside - 6.dp),
        horizontalArrangement = Arrangement.spacedBy(1.dp),
    ) {
        items(own, key = { it.id }) { one ->
            Box(
                Modifier.size(54.dp).clip(RoundedCornerShape(12.dp)).clickable(onClickLabel = "react with it", role = Role.Button) { onPick(one.written) }
                    .semantics { contentDescription = spoken(one.name) },
                Alignment.Center,
            ) { MadeEmoji(rememberLook(one.id), Modifier.size(42.dp)) }
        }
    }
}

// While one writes.

/** Somewhere to write. */
internal interface Draft {
    val text: String

    /** Where the cursor is, if nothing's selected. */
    val cursor: Int?

    /** Takes that many letters before the cursor away, and puts this there. */
    fun put(letters: Int, text: String)
}

internal class FieldDraft(private val field: TextFieldState) : Draft {
    override val text get() = field.text.toString()
    override val cursor get() = field.selection.takeIf { it.collapsed }?.start
    override fun put(letters: Int, text: String) = field.edit {
        val end = selection.start
        replace(end - letters, end + swallowed(asCharSequence(), end, text), text)
        selection = TextRange(end - letters + text.length)
    }
}

/** With a blank at its end, it takes the place of the one that was there. */
internal fun swallowed(there: CharSequence, end: Int, text: String) = if (text.endsWith(' ') && there.getOrNull(end) == ' ') 1 else 0

/** As much of a text as any emoji's name has, and a bit of what's before that. */
private const val NEAR = 80

/** What's written right before the cursor. */
internal fun near(text: String, cursor: Int): String {
    var start = maxOf(cursor - NEAR, 0)
    // Not from the middle of a character on.
    if (start > 0 && text[start].isLowSurrogate()) start++
    return text.substring(start, cursor)
}

/** Has the second colon of a name just been written, right before the [cursor]? What was pasted, or only comes to light again, stays as it is. */
internal fun namedJustNow(before: String, text: String, cursor: Int): Boolean {
    if (cursor < 2 || text[cursor - 1] != ':') return false
    val first = text.lastIndexOf(':', cursor - 2)
    return first >= 0 && before.length > first && before.regionMatches(0, text, 0, first + 1) && !before.regionMatches(0, text, 0, cursor)
}

/** Older phones don't have the newest ones. */
private fun canBeDrawn(emoji: String) = Paint().hasGlyph(emoji)

/** ":" and the start of a name, right before the cursor: which emojis it could be. A name that's written out turns into its emoji. */
@Composable
internal fun Offers(
    tether: Tether,
    client: TetherClient,
    draft: Draft,
    /** The cursor is there: a chat that's opened to be read shows no list. */
    writing: Boolean,
    room: Modifier,
    modifier: Modifier,
    onBack: () -> Unit,
) {
    val emojis = LocalEmojis.current
    var offers by remember { mutableStateOf(emptyList<OfferedEmoji>()) }
    /** What's written of the name of one that's about to be made. */
    var making by remember { mutableStateOf<String?>(null) }
    fun begun() = draft.cursor?.let { cursor -> runCatching { emojiBefore(near(draft.text, cursor)) }.getOrNull() }
    LaunchedEffect(draft, client) {
        var before = draft.text
        snapshotFlow { draft.text to draft.cursor }.collectLatest { (text, cursor) ->
            val was = before
            before = text
            if (cursor != null && namedJustNow(was, text, cursor)) {
                val named = runCatching { emojiInPlace(near(text, cursor), emojis.own.value) }.getOrNull()
                if (named != null && canBeDrawn(named.emoji)) return@collectLatest draft.put(named.letters.toInt(), named.emoji)
            }
            val begun = begun()
            offers = if (begun == null) emptyList() else withContext(Dispatchers.IO) {
                runCatching { client.findEmoji(begun, OFFERED) }.getOrDefault(emptyList()).filter { it.custom != null || canBeDrawn(it.text) }
            }
        }
    }
    // It stays behind the window where one is made, and until the cursor is back from there.
    var open by remember { mutableStateOf(false) }
    LaunchedEffect(writing, making == null) {
        if (!writing && making == null) delay(150)
        open = writing || making != null
    }
    // As large as the faces of those who can be mentioned, and larger with larger letters, as far as a row has room for it.
    val side = (28 * LocalDensity.current.fontScale).coerceIn(28f, 40f).dp
    val another: @Composable ColumnScope.() -> Unit = {
        Box(Modifier.fillMaxWidth().height(1.dp).background(Shade.highest))
        Offer({ making = begun() ?: "" }) {
            Box(Modifier.size(side).background(Shade.highest, RoundedCornerShape(8.dp)), Alignment.Center) {
                Icon(Sign.Plus, null, tint = Shade.dim, across = 18.dp)
            }
            Text("New Emoji…", color = Shade.dim, style = offeredName, maxLines = 1)
        }
    }
    Meant(offers.takeIf { open && it.isNotEmpty() }, room, modifier, another) { those ->
        those.forEach { one ->
            Offer({ begun()?.let { draft.put(it.length + 1, "${one.text} ") } }) {
                val made = one.custom
                if (made != null) MadeEmoji(rememberLook(made.id), Modifier.size(side))
                else Box(Modifier.size(side).clearAndSetSemantics {}, Alignment.Center) {
                    Text(one.text, fontSize = with(LocalDensity.current) { (side * 0.79f).toSp() }, maxLines = 1, softWrap = false)
                }
                Text(one.name, Modifier.weight(1f), style = offeredName, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (made != null) Text("Yours", color = Shade.dim, style = offeredYours)
            }
        }
    }
    making?.let { name ->
        MakingEmoji(tether, client, Making.New(name)) { made ->
            making = null
            if (made != null && begun() == name) draft.put(name.length + 1, ":$made: ")
            onBack()
        }
    }
}

/** This many are offered at once. */
private const val OFFERED = 4u

private val offeredName = look(16.0, FontWeight.Medium)
private val offeredYours = look(13.0)

@Composable
private fun Offer(onChoose: () -> Unit, what: @Composable RowScope.() -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onChoose).heightIn(min = MEANT.dp).padding(horizontal = 10.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
    what,
)

/** Where the names of yours are, in what's being written. */
private inline fun placesOf(text: String, own: List<CustomEmoji>, at: (IntRange) -> Unit) {
    if (own.isNotEmpty() && ':' in text) {
        runCatching { emojiPlaces(text, own) }.getOrDefault(emptyList()).forEach { at(it.start.toInt() until it.end.toInt()) }
    }
}

/**
 * The names of yours stand out while you write. It's one and the same however yours change:
 * for another one the box starts anew, and the keyboard comes out again.
 */
@Composable
internal fun ownInColour(own: List<CustomEmoji>, colour: Color): OutputTransformation {
    val names by rememberUpdatedState(own)
    val shade by rememberUpdatedState(colour)
    return remember {
        OutputTransformation {
            placesOf(asCharSequence().toString(), names) { addStyle(SpanStyle(shade), it.first, it.last + 1) }
        }
    }
}

/** The same for a field of the other kind. */
internal fun ownSeenInColour(own: List<CustomEmoji>, colour: Color) = VisualTransformation { text ->
    val seen = buildAnnotatedString {
        append(text)
        placesOf(text.text, own) { addStyle(SpanStyle(colour), it.first, it.last + 1) }
    }
    TransformedText(seen, OffsetMapping.Identity)
}
