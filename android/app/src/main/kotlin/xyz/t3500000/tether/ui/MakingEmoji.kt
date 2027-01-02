package xyz.t3500000.tether.ui

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.EmojiLook
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.CustomEmoji
import xyz.t3500000.tether.core.Naming
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.core.emojiName
import xyz.t3500000.tether.core.emojiNameOfFile
import xyz.t3500000.tether.core.emojiOutOf
import xyz.t3500000.tether.core.naming
import xyz.t3500000.tether.core.pictureMoves
import xyz.t3500000.tether.look.Ask
import xyz.t3500000.tether.look.Avatar
import xyz.t3500000.tether.look.Field
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.LocalGround
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.MainButton
import xyz.t3500000.tether.look.Note
import xyz.t3500000.tether.look.Page
import xyz.t3500000.tether.look.QuietButton
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sheet
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.Tiles
import xyz.t3500000.tether.look.among
import xyz.t3500000.tether.look.focusedAtOnce
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.melts
import xyz.t3500000.tether.look.of
import xyz.t3500000.tether.look.rememberMakesWay
import xyz.t3500000.tether.look.title
import xyz.t3500000.tether.within

/** What the sheet below is for: */
internal sealed interface Making {
    /** a new one, with as much of its name as there is, */
    data class New(val name: String = "") : Making

    /** one of yours, to call it something else or to delete it, */
    data class Yours(val one: CustomEmoji) : Making

    /** or somebody else's, when one of yours has its name already. */
    data class Theirs(val one: CustomEmoji) : Making
}

private val whoWords = look(15.0, FontWeight.Bold)
private val whenWords = look(12.0)
private val saidWords = look(16.0)
private val countWords = look(12.5, FontWeight.SemiBold).copy(fontFeatureSettings = "tnum")

/**
 * Here a picture or a GIF becomes an emoji. The same sheet gives one another
 * name, or somebody else's a name that's still free. In the end it says what
 * it's called now, if it's there.
 */
@Composable
internal fun MakingEmoji(tether: Tether, client: TetherClient, about: Making, onDone: (String?) -> Unit) {
    val emojis = LocalEmojis.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val there = when (about) {
        is Making.New -> null
        is Making.Yours -> about.one
        is Making.Theirs -> about.one
    }
    // As they were: once it's added, its name is taken, and by nothing else.
    val own = remember { emojis.own.value }
    var name by remember {
        val first = there?.name ?: emojiName((about as Making.New).name)
        mutableStateOf(TextFieldValue(first, TextRange(first.length)))
    }
    /** As it'll be kept, */
    var picture by remember { mutableStateOf<ByteArray?>(null) }
    /** and what that looks like. */
    var look by remember { mutableStateOf(there?.let { emojis.look(it.id) }) }
    /** The name out of the last file's, which the next one's takes the place of. */
    var suggested by remember { mutableStateOf("") }
    /** What didn't work. */
    var wrong by remember { mutableStateOf<String?>(null) }
    var reading by remember { mutableStateOf<Job?>(null) }
    var busy by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val kept = remember { arrayOfNulls<String>(1) }
    val focus = remember { FocusRequester() }
    /** What's written, as it can be in a name. */
    val called = remember(name.text) { emojiName(name.text) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        reading?.cancel()
        wrong = null
        reading = scope.launch {
            try {
                val read = withContext(Dispatchers.IO) { read(context, uri) }
                picture = read.picture
                look = emojis.lookOf(read.picture)
                // Unless somebody wrote one.
                if (name.text == suggested) {
                    suggested = read.name
                    // To write another over it.
                    name = TextFieldValue(read.name, TextRange(0, read.name.length))
                    runCatching { focus.requestFocus() }
                }
            } catch (stopped: CancellationException) {
                throw stopped
            } catch (failure: Exception) {
                wrong = failure.message ?: UNREADABLE
            }
            reading = null
        }
    }
    // There may be a keyboard behind the sheet.
    val under = rememberMakesWay()
    // A new one needs a picture first.
    var writes by remember { mutableStateOf(about is Making.Theirs) }
    Sheet({ onDone(kept[0]) }, types = writes) { close ->
        val new = about is Making.New
        val says = remember(called, own, reading == null, picture == null) {
            when {
                reading != null -> Naming("Reading that picture…", bad = false, fine = false)
                new && picture == null -> Naming("Choose a picture or a GIF.", bad = false, fine = false)
                else -> naming(called, own, (about as? Making.Yours)?.one?.id)
            }
        }
        fun finish() {
            if (busy || !says.fine) return
            busy = true
            scope.launch {
                try {
                    if (there == null) client.addEmoji(called, picture!!)
                    else withContext(Dispatchers.IO) { client.saveEmoji(there.id, called) }
                    kept[0] = called
                    close {}
                } catch (stopped: CancellationException) {
                    throw stopped
                } catch (failure: Exception) {
                    wrong = failure.message ?: "That didn't work."
                    busy = false
                }
            }
        }
        Text(
            when (about) {
                is Making.New -> "New Emoji"
                is Making.Yours -> "Change Emoji"
                is Making.Theirs -> "Save Emoji"
            },
            Modifier.padding(horizontal = 2.dp).semantics { heading() }, style = title(19.0),
        )
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy((18 - HANGS).dp), Alignment.CenterVertically) {
            val here = rememberMakesWay()
            val choose: () -> Unit = {
                here.go()
                under.go()
                scope.launch {
                    here.gone()
                    under.gone()
                    pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                }
            }
            Tile(look, choose.takeIf { new }, !busy)
            Preview(tether, look, Modifier.weight(1f).padding(bottom = if (new) HANGS.dp else 0.dp))
        }
        // What went wrong comes first. The picture from before is still there, and can be added.
        val problem = wrong ?: says.says.takeIf { says.bad }
        Field(
            name,
            change@{ now ->
                if (busy) return@change
                val fine = emojiName(now.text)
                if (fine != called) wrong = null
                // A capital letter or a blank is only shown as what becomes of it. If it were changed
                // here, the keyboard would begin anew, and lose what's typed in the meantime.
                name = if (fine.length == now.text.length) now
                else TextFieldValue(fine, TextRange(emojiName(now.text.take(now.selection.start)).length))
            },
            // Somebody else's is only here for another name.
            prompt = "", Modifier.focusRequester(focus).onFocusChanged { if (it.isFocused) writes = true }
                .then(if (about is Making.Theirs) Modifier.focusedAtOnce() else Modifier),
            says = "Name", problem = problem, note = says.says, style = look(17.0),
            options = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii, imeAction = ImeAction.Done),
            actions = KeyboardActions(onDone = { finish() }), seen = BetweenColons,
        )
        MainButton(if (new) "Add Emoji" else "Save", Modifier.fillMaxWidth(), enabled = says.fine, busy = busy, onClick = ::finish)
        if (about is Making.Yours) {
            QuietButton("Delete…", Modifier.fillMaxWidth(), words = Shade.bad, enabled = !busy) { deleting = true }
            if (deleting) Ask(
                "Delete “${about.one.name}”?", "Delete", ready = true, danger = true, onCancel = { deleting = false },
                onAction = {
                    deleting = false
                    busy = true
                    scope.launch {
                        val gone = withContext(Dispatchers.IO) { runCatching { client.removeEmoji(about.one.id) } }
                        gone.onSuccess { close {} }.onFailure {
                            wrong = it.message ?: "That didn't work."
                            busy = false
                        }
                    }
                },
            ) { Text("It stays in the messages where you used it.") }
        }
    }
}

/** How far the button hangs over the tile's corner. */
private const val HANGS = 10

/** The picture, large, and what chooses another. */
@Composable
private fun Tile(look: EmojiLook?, onChoose: (() -> Unit)?, enabled: Boolean) {
    val (mine, ground) = LocalMine.current to LocalGround.current
    val chooses = onChoose?.let { Modifier.clickable(enabled = enabled, role = Role.Button, onClick = it) } ?: Modifier
    Box(contentAlignment = Alignment.BottomEnd) {
        // The button on it says what a tap does.
        Box(
            Modifier.padding(end = HANGS.dp, bottom = if (onChoose == null) 0.dp else HANGS.dp).clearAndSetSemantics {}.size(118.dp)
                .clip(RoundedCornerShape(18.dp)).background(ground.row).then(chooses).melts(look),
            Alignment.Center,
        ) {
            if (look != null) MadeEmoji(look, Modifier.size(92.dp)) else Icon(Sign.Image, null, tint = Shade.faint, across = 40.dp)
        }
        if (onChoose != null) Box(
            Modifier.clip(CircleShape).background(ground.under).then(chooses).padding(3.dp).size(38.dp).background(mine.line, CircleShape),
            Alignment.Center,
        ) { Icon(Sign.Image, if (look == null) "Choose a Picture" else "Choose Another Picture", tint = mine.on, across = 19.dp) }
    }
}

/** How it will look in a message, and as a reaction. */
@Composable
private fun Preview(tether: Tether, look: EmojiLook?, modifier: Modifier = Modifier) {
    val me = tether.me.collectAsStateWithLifecycle().value ?: return
    val (mine, ground) = LocalMine.current to LocalGround.current
    val emoji = @Composable { side: Int ->
        Box(Modifier.size(side.dp).melts(look)) {
            if (look != null) MadeEmoji(look, Modifier.fillMaxSize()) else Box(Modifier.fillMaxSize().background(ground.row, RoundedCornerShape(5.dp)))
        }
    }
    Row(modifier.clearAndSetSemantics {}, Arrangement.spacedBy(10.dp)) {
        Avatar(me.username, 36.dp, rememberPicture(tether, me.userId), Modifier.padding(top = 2.dp))
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    me.username, Modifier.alignByBaseline().weight(1f, fill = false), style = whoWords.of(mine), maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(clockTime(remember { System.currentTimeMillis() }), Modifier.alignByBaseline(), Shade.faint, style = whenWords, maxLines = 1)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("breakfast?", Modifier.weight(1f, fill = false), style = saidWords, maxLines = 1, overflow = TextOverflow.Ellipsis)
                emoji(23)
            }
            Row(
                Modifier.padding(top = 4.dp).background(mine.mine, RoundedCornerShape(9.dp)).heightIn(min = 28.dp).padding(start = 8.dp, end = 10.dp),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterVertically,
            ) {
                emoji(19)
                Text("2", color = mine.count, style = countWords)
            }
        }
    }
}

/** A name as it's written in a chat. While there's none, that's what is to be there. */
private object BetweenColons : VisualTransformation {
    /** Beside a colon, so that the cursor isn't on it. */
    private const val APART = "\u200A"

    override fun filter(text: AnnotatedString): TransformedText {
        val dim = SpanStyle(Shade.dim)
        val called = emojiName(text.text)
        val seen = buildAnnotatedString {
            withStyle(dim) { append(":$APART") }
            if (text.isEmpty()) withStyle(SpanStyle(Shade.faint)) { append("name") }
            // Letter by letter, or a place in one wouldn't be a place in the other.
            else append(if (called.length == text.length) called else text.text)
            withStyle(dim) { append("$APART:") }
        }
        return TransformedText(seen, object : OffsetMapping {
            override fun originalToTransformed(offset: Int) = offset + 2
            override fun transformedToOriginal(offset: Int) = (offset - 2).coerceIn(0, text.length)
        })
    }
}

private const val UNREADABLE = "That picture can't be read."

/** Nobody makes an emoji of a GIF that's longer. (A photo may be.) */
private const val LONGEST = 30_000_000

/** Pictures that don't move are kept that large, in pixels. */
private const val KEPT = 192

private class Read(val picture: ByteArray, val name: String)

/** What's kept of a file, a small picture or a small GIF, and what it could be called. */
private suspend fun read(context: Context, uri: Uri): Read {
    val resolver = context.contentResolver
    val name = runCatching {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
    }.getOrNull()
    val file = resolver.openInputStream(uri)?.use { it.upTo(LONGEST) } ?: throw IOException(UNREADABLE)
    val moves = file.size <= LONGEST && pictureMoves(file)
    if (file.size > LONGEST && resolver.getType(uri) in listOf("image/gif", "image/webp")) throw IOException("That file is too large for an emoji.")
    val small = if (moves) file else ByteArrayOutputStream().use { out ->
        val picture = runCatching { readPicture(context, uri) }.getOrNull() ?: throw IOException(UNREADABLE)
        picture.within(KEPT).compress(Bitmap.CompressFormat.PNG, 100, out)
        out.toByteArray()
    }
    return Read(emojiOutOf(small), name?.let(::emojiNameOfFile).orEmpty())
}

/** All of it, or at least more than [most]. */
private fun InputStream.upTo(most: Int): ByteArray {
    val all = ByteArrayOutputStream()
    val part = ByteArray(64 * 1024)
    while (all.size() <= most) {
        val read = read(part)
        if (read < 0) break
        all.write(part, 0, read)
    }
    return all.toByteArray()
}

private val tileWords = look(14.5)

/** All of yours. */
@Composable
fun EmojisPage(tether: Tether, client: TetherClient, onBack: () -> Unit) {
    val own by LocalEmojis.current.own.collectAsStateWithLifecycle()
    var making by remember { mutableStateOf<Making?>(null) }
    val mine = LocalMine.current
    Page("Your Emojis", onBack) { padding ->
        Tiles(padding, least = 98.dp) {
            item("new") {
                One(Modifier.border(1.5.dp, Shade.highest, tileShape), "New", "New Emoji", mine.line, { making = Making.New() }) {
                    Icon(Sign.Plus, null, tint = mine.line, across = 28.dp)
                }
            }
            items(own, key = { it.id }) { one ->
                val tile = Modifier.among(this).background(LocalGround.current.row, tileShape)
                One(tile, one.name, spoken(one.name), Shade.dim, { making = Making.Yours(one) }) {
                    MadeEmoji(rememberLook(one.id), Modifier.size(55.dp))
                }
            }
            item("about", span = { GridItemSpan(maxLineSpan) }) {
                Note(
                    if (own.isEmpty()) "Pick a picture or a GIF and give it a name. Then you can use it in any chat, and as a reaction."
                    else "Tap one to change its name or delete it. They're on all your devices, end-to-end encrypted.",
                    Modifier.among(this).melts(own.isEmpty()).padding(vertical = 6.dp),
                )
            }
        }
    }
    making?.let { MakingEmoji(tether, client, it) { making = null } }
}

private val tileShape = RoundedCornerShape(18.dp)

@Composable
private fun One(
    modifier: Modifier, name: String, says: String, colour: Color, onChoose: () -> Unit, picture: @Composable () -> Unit,
) = Column(
    modifier.fillMaxWidth().clip(tileShape).clickable(role = Role.Button, onClick = onChoose).clearAndSetSemantics { contentDescription = says }
        .heightIn(min = 124.dp).padding(horizontal = 8.dp, vertical = 12.dp),
    Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
    Alignment.CenterHorizontally,
) {
    Box(Modifier.size(55.dp), Alignment.Center) { picture() }
    Text(name, Modifier.melts(name), colour, style = tileWords, maxLines = 1, overflow = TextOverflow.Ellipsis)
}
