package xyz.t3500000.tether.look

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import xyz.t3500000.tether.core.faceOf
import xyz.t3500000.tether.look.AroundWords.Companion.ROUND

// Signs.

private val drawn = arrayOfNulls<ImageVector>(Sign.entries.size)

/** The sign, ready to be drawn in any colour. */
val Sign.image: ImageVector
    get() = drawn[ordinal] ?: ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f, autoMirror = turns).addPath(
        addPathNodes(lines),
        fill = if (filled) SolidColor(Color.Black) else null,
        stroke = SolidColor(Color.Black),
        strokeLineWidth = 1.8f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ).build().also { drawn[ordinal] = it }

/** A sign, and what a screen reader calls it, if the words beside it don't say. */
@Composable
fun Icon(sign: Sign, says: String?, modifier: Modifier = Modifier, tint: Color = LocalContentColor.current, across: Dp = 21.dp) {
    androidx.compose.material3.Icon(sign.image, says, modifier.size(across).melts(sign to tint), tint)
}

/**
 * For what the core's words about a message begin with, and the rest of them:
 * the system's own emoji can be loud.
 */
fun signOf(words: String): Pair<Sign, String>? {
    val rest = words.substringAfter(' ', "")
    val sign = when (words.substringBefore(' ')) {
        "📞" -> if (rest.startsWith("Missed")) Sign.PhoneMissed else Sign.Phone
        "📹", "🎥" -> if (rest.startsWith("Missed")) Sign.PhoneMissed else Sign.Video
        "🎤" -> Sign.Mic
        "📷" -> Sign.Camera
        "🎞️" -> Sign.Image
        "🎵" -> Sign.Music
        "📎" -> Sign.FileText
        else -> return null
    }
    return sign to rest
}

/**
 * The core's words about a message, with a sign where they begin with an
 * emoji. Hand what comes back to the text as its `inlineContent`.
 */
fun AnnotatedString.Builder.appendAbout(words: String, colour: Color): Map<String, InlineTextContent> {
    val (sign, rest) = signOf(words) ?: return emptyMap<String, InlineTextContent>().also { append(words) }
    // The words say what it is.
    appendInlineContent(sign.name, " ")
    append(" $rest")
    return mapOf(
        sign.name to InlineTextContent(Placeholder(1.1.em, 1.1.em, PlaceholderVerticalAlign.TextCenter)) {
            androidx.compose.material3.Icon(sign.image, null, Modifier.fillMaxSize(), colour)
        },
    )
}

/** The core's words about a message, in as few lines. */
@Composable
fun About(words: String, style: TextStyle, colour: Color, modifier: Modifier = Modifier, lines: Int = 1) {
    val (text, signs) = remember(words, colour) {
        val whole = AnnotatedString.Builder()
        val signs = whole.appendAbout(words, colour)
        whole.toAnnotatedString() to signs
    }
    Text(text, modifier, colour, style = style.writtenInLine, maxLines = lines, overflow = TextOverflow.Ellipsis, inlineContent = signs)
}

/**
 * One button to a screen reader, whatever is drawn in it. It stays where it is
 * while its sign and what it does change: when a button goes and another comes
 * in its place, the reader starts again at the top of the page.
 */
fun Modifier.saysButton(title: String, enabled: Boolean = true, does: () -> Unit): Modifier = clearAndSetSemantics {
    role = Role.Button
    contentDescription = title
    onClick { does(); true }
    if (!enabled) disabled()
}

/** Only a sign to tap, with room around it for a finger. */
@Composable
fun SignButton(
    title: String,
    sign: Sign,
    modifier: Modifier = Modifier,
    across: Dp = 21.dp,
    room: Dp = 42.dp,
    tint: Color = LocalContentColor.current,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    Box(
        modifier.size(room).clip(RoundedCornerShape(11.dp)).clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .ready(enabled, 0.4f),
        contentAlignment = Alignment.Center,
    ) { Icon(sign, title, tint = tint, across = across) }
}

// Buttons.

/** What a page is about, in your colour or somebody else's. */
@Composable
fun MainButton(
    title: String,
    modifier: Modifier = Modifier,
    sign: Sign? = null,
    hue: Hue = LocalMine.current,
    small: Boolean = false,
    enabled: Boolean = true,
    /** At work: a circle turns in place of what it's called. */
    busy: Boolean = false,
    onClick: () -> Unit,
) = Filled(title, hue.line, hue.on, modifier, sign, small, enabled, busy, onClick)

/** Everything else. */
@Composable
fun QuietButton(
    title: String,
    modifier: Modifier = Modifier,
    sign: Sign? = null,
    words: Color = Shade.ink,
    small: Boolean = false,
    enabled: Boolean = true,
    busy: Boolean = false,
    onClick: () -> Unit,
) = Filled(title, LocalGround.current.button, words, modifier, sign, small, enabled, busy, onClick)

/** Something will be gone, or ends. */
@Composable
fun RedButton(
    title: String,
    modifier: Modifier = Modifier,
    sign: Sign? = null,
    small: Boolean = false,
    enabled: Boolean = true,
    busy: Boolean = false,
    onClick: () -> Unit,
) = Filled(title, Shade.leave, Color.White, modifier, sign, small, enabled, busy, onClick)

@Composable
private fun Filled(
    title: String, ground: Color, words: Color, modifier: Modifier, sign: Sign?, small: Boolean, enabled: Boolean, busy: Boolean,
    onClick: () -> Unit,
) {
    val across = if (small) 16.dp else 19.dp
    val works by animateFloatAsState(if (busy) 1f else 0f, turns(), label = "works")
    Box(
        modifier.ready(enabled || busy).clip(RoundedCornerShape(if (small) 9.dp else 12.dp)).background(ground)
            .clickable(enabled = enabled && !busy, role = Role.Button, onClick = onClick)
            .defaultMinSize(minHeight = if (small) 34.dp else 46.dp)
            .padding(horizontal = if (small) 14.dp else 18.dp, vertical = 5.dp),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier.graphicsLayer { alpha = 1 - works }.melts(title), Arrangement.spacedBy(if (small) 7.dp else 9.dp), Alignment.CenterVertically,
        ) {
            if (sign != null) Icon(sign, null, tint = words, across = across)
            Text(title, style = if (small) smallWords else words(), color = words, textAlign = TextAlign.Center)
        }
        if (busy || works > 0) {
            CircularProgressIndicator(Modifier.size(across).graphicsLayer { alpha = works }, words, strokeWidth = 2.dp)
        }
    }
}

private val smallWords = look(14.0, FontWeight.SemiBold)
private val buttonWords = look(15.5, FontWeight.SemiBold)
private fun words() = buttonWords

/**
 * What a screen reader says about something to slide, and lets people do with
 * it. What a slider says by itself comes in two pieces.
 */
fun Modifier.saysSlider(
    title: String, now: String?, value: Float, range: ClosedFloatingPointRange<Float>, onValue: (Float) -> Unit,
): Modifier =
    // Not a part of the message it's in, or nobody could get at it.
    semantics(mergeDescendants = true) {}.clearAndSetSemantics {
        contentDescription = title
        if (now != null) stateDescription = now
        progressBarRangeInfo = ProgressBarRangeInfo(value.coerceIn(range), range)
        setProgress { onValue(it.coerceIn(range)); true }
    }

/** How much of something there is: a thumb to pull along a line. What it says to screen readers is up to [modifier]. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Slide(
    value: () -> Float,
    range: ClosedFloatingPointRange<Float>,
    modifier: Modifier = Modifier,
    colour: Color = LocalMine.current.line,
    /** A finger takes hold of it, or lets go of it. */
    onHold: (Boolean) -> Unit = {},
    onValue: (Float) -> Unit,
) {
    val source = remember { MutableInteractionSource() }
    val scope = rememberCoroutineScope()
    val along = remember { Along(scope) }
    val state = remember(range) { SliderState(value(), trackRange = range) }
    var held by remember { mutableStateOf(false) }
    var wide by remember { mutableIntStateOf(0) }
    val now by rememberUpdatedState(value)
    val holds by rememberUpdatedState(onHold)
    // Keys go on from there. It's too much work to have that right in each picture: what's seen is drawn beside it.
    LaunchedEffect(state) {
        snapshotFlow { now() to held }.collect { (there, taken) ->
            if (!taken) state.value = there
            delay(200)
        }
    }
    // Where the finger is, also where it can't be set to just that.
    fun part() = along.place((((if (held) state.value else now()) - range.start) / (range.endInclusive - range.start)).coerceIn(0f, 1f))
    val turned = LocalLayoutDirection.current == LayoutDirection.Rtl
    val fingers = Modifier.pointerInput(state) {
        fun hold(on: Boolean) {
            if (on) state.value = now()
            held = on
            along.hold(on)
            holds(on)
        }
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            hold(true)
            try {
                while (awaitPointerEvent(PointerEventPass.Final).changes.any { it.pressed }) Unit
            } finally {
                hold(false)
            }
        }
    }
    Slider(
        state, { state.value = it; onValue(it) }, modifier.then(fingers),
        interactionSource = source,
        thumb = {
            Box(
                Modifier.graphicsLayer {
                    val away = wide * part() - (wide * state.coercedValueAsFraction).roundToInt()
                    translationX = if (turned) -away else away
                }.size(20.dp).clip(CircleShape).background(colour).indication(source, Pressed),
            )
        },
        track = {
            Box(
                Modifier.fillMaxWidth().height(4.dp).onSizeChanged { wide = it.width }.drawBehind {
                    val round = CornerRadius(size.height / 2)
                    drawRoundRect(Shade.highest, cornerRadius = round)
                    val until = Size(size.width * part(), size.height)
                    drawRoundRect(colour, Offset(if (turned) size.width - until.width else 0f, 0f), until, round)
                },
            )
        },
    )
}

// Pictures.

/** Their picture, or their initials on the colours that go with the name. Their name is beside it, for screen readers. */
@Composable
fun Avatar(name: String, size: Dp, picture: ImageBitmap? = null, modifier: Modifier = Modifier) {
    val hue = Hues.of(name)
    // Some are see-through in places.
    val ground = if (picture != null) Modifier.background(hue.high) else Modifier.background(remember(hue) { Brush.linearGradient(hue.face) })
    Box(modifier.size(size).clip(CircleShape).melts(picture to name).then(ground), Alignment.Center) {
        if (picture != null) return@Box Image(picture, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        // As large as the circle asks for, whatever size text has.
        val high = with(LocalDensity.current) { (size * 0.42f).toSp() }
        Text(
            remember(name) { faceOf(name).initials }, Modifier.clearAndSetSemantics {}, hue.letters, maxLines = 1, softWrap = false,
            style = TextStyle(fontFamily = Letters, fontSize = high, fontWeight = FontWeight.SemiBold),
        )
    }
}

/** With a ring in their colours around it. `size` is the whole. */
@Composable
fun Ringed(name: String, size: Dp, picture: ImageBitmap? = null, modifier: Modifier = Modifier, thick: Dp = 2.5.dp, gap: Dp = 2.dp) {
    Box(modifier.size(size).melts(name).border(thick, Hues.of(name).ring, CircleShape), contentAlignment = Alignment.Center) {
        Avatar(name, size - (thick + gap) * 2, picture)
    }
}

/** How many, on somebody's colour. Without one it's there, but doesn't call out. */
@Composable
fun Count(text: String, hue: Hue?, says: String, modifier: Modifier = Modifier) {
    Box(
        modifier.background(hue?.line ?: Shade.highest, CircleShape).defaultMinSize(19.dp, 19.dp).padding(horizontal = 6.dp)
            .clearAndSetSemantics { contentDescription = says },
        contentAlignment = Alignment.Center,
    ) { Text(text, color = hue?.on ?: Shade.ink, style = countWords, maxLines = 1, softWrap = false) }
}

private val countWords = look(12.0, FontWeight.Bold).copy(fontFeatureSettings = "tnum")

// Fields.

/** Something to write in, on a ground of its own. What went wrong with it, or what it may be, stands below. */
@Composable
fun Field(
    value: TextFieldValue,
    onValue: (TextFieldValue) -> Unit,
    prompt: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    /** What it's for, where the prompt is an example. */
    says: String = prompt,
    problem: String? = null,
    note: String? = null,
    lines: Int = 1,
    style: TextStyle = look(16.0),
    options: KeyboardOptions = KeyboardOptions.Default,
    actions: KeyboardActions = KeyboardActions.Default,
    seen: VisualTransformation = VisualTransformation.None,
    before: (@Composable () -> Unit)? = null,
    after: (@Composable () -> Unit)? = null,
    /** This comes around words that were there. */
    around: AroundWords? = null,
) {
    val source = remember { MutableInteractionSource() }
    val focused by source.collectIsFocusedAsState()
    val lit by animateFloatAsState(if (focused) 1f else 0f, turns(), label = "lit")
    Column(Modifier.fillMaxWidth()) {
        BasicTextField(
            value, onValue,
            modifier.fillMaxWidth().semantics {
                contentDescription = says
                if (problem != null) error(problem)
            },
            enabled = enabled,
            textStyle = style.written.copy(color = if (enabled) Shade.ink else Shade.dim),
            keyboardOptions = options,
            keyboardActions = actions,
            singleLine = lines == 1,
            maxLines = lines,
            visualTransformation = seen,
            interactionSource = source,
            cursorBrush = SolidColor(LocalMine.current.line),
        ) { words ->
            val (ground, edge) = LocalGround.current.row to LocalGround.current.edge
            Row(
                // Words that glide into it come from a bit over it.
                (if (around == null) Modifier.clip(fieldShape) else Modifier).drawBehind {
                    drawRoundRect(ground, cornerRadius = CornerRadius(ROUND.dp.toPx()), alpha = around?.shown?.coerceIn(0f, 1f) ?: 1f)
                }.edged(edge, ROUND.dp) { lit * (around?.shown?.coerceIn(0f, 1f) ?: 1f) }.heightIn(min = 46.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                before?.invoke()
                Box(
                    Modifier.weight(1f).then(if (lines > 1) Modifier.eased() else Modifier)
                        .padding(start = if (before == null) 14.dp else 0.dp, end = if (after == null) 14.dp else 4.dp)
                        .padding(vertical = 10.dp).melts(seen).then(around?.inTheBox() ?: Modifier),
                    contentAlignment = if (style.textAlign == TextAlign.Center) Alignment.Center else Alignment.CenterStart,
                ) {
                    Prompt(prompt, value.text.isEmpty(), style)
                    key(seen) { words() }
                }
                after?.invoke()
            }
        }
        OutFromBehind(problem?.let { it to true } ?: note?.let { it to false }) { (words, bad) ->
            Text(words, Modifier.eased().padding(start = 2.dp, top = 7.dp), if (bad) Shade.bad else Shade.dim, style = look(13.5))
        }
    }
}

private val fieldShape = RoundedCornerShape(ROUND.dp)

/** What a box to write in says while it's [empty]. It's gone with the first letter, and not as quickly there again. */
@Composable
internal fun Prompt(text: String, empty: Boolean, style: TextStyle, modifier: Modifier = Modifier) {
    val again = remember { booleanArrayOf(false) }
    if (empty) {
        val there = remember { Animatable(if (again[0]) 0f else 1f) }
        LaunchedEffect(Unit) { there.animateTo(1f, turns()) }
        Text(
            text, modifier.clearAndSetSemantics {}.graphicsLayer { alpha = there.value }, Shade.dim,
            style = style, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    } else {
        again[0] = true
    }
}

/** A line along the edge of something with that [round] corners: as much of it, of 1, as [lit] says for each picture. */
internal fun Modifier.edged(colour: Color, round: Dp, lit: () -> Float): Modifier = drawBehind {
    val (strong, line) = lit() to 1.5.dp.toPx()
    if (strong == 0f) return@drawBehind
    val inside = Size(size.width - line, size.height - line)
    drawRoundRect(colour, Offset(line / 2, line / 2), inside, CornerRadius(round.toPx() - line / 2), Stroke(line), strong)
}

/** Where a page is there to write something: the keyboard comes along with it. */
@Composable
fun Modifier.focusedAtOnce(): Modifier {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    return focusRequester(focus)
}

/** The same, where nobody asks where the cursor is. */
@Composable
fun Field(
    value: String,
    onValue: (String) -> Unit,
    prompt: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    says: String = prompt,
    problem: String? = null,
    note: String? = null,
    lines: Int = 1,
    style: TextStyle = look(16.0),
    options: KeyboardOptions = KeyboardOptions.Default,
    actions: KeyboardActions = KeyboardActions.Default,
    seen: VisualTransformation = VisualTransformation.None,
    before: (@Composable () -> Unit)? = null,
    after: (@Composable () -> Unit)? = null,
) {
    var field by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    // Changed by somebody else than whoever types.
    val shown = if (field.text == value) field else field.copy(value, TextRange(minOf(field.selection.end, value.length)))
    Field(
        shown,
        {
            field = it
            if (it.text != value) onValue(it.text)
        },
        prompt, modifier, enabled, says, problem, note, lines, style, options, actions, seen, before, after,
    )
}

/** What to look for. */
@Composable
fun SearchField(
    text: String,
    prompt: String,
    modifier: Modifier = Modifier,
    /** Something is on its way: a circle turns at its end. */
    busy: Boolean = false,
    /** With something to do when it's typed, rather than only the keyboard to put away. */
    onGo: (() -> Unit)? = null,
    onText: (String) -> Unit,
) {
    val focus = LocalFocusManager.current
    Field(
        text, onText, prompt, modifier,
        options = KeyboardOptions(autoCorrectEnabled = false, imeAction = if (onGo != null) ImeAction.Go else ImeAction.Search),
        actions = KeyboardActions(onSearch = { focus.clearFocus() }, onGo = { onGo?.invoke() }),
        before = { Icon(Sign.Search, null, Modifier.padding(start = 12.dp, end = 10.dp), Shade.dim, 19.dp) },
        after = {
            // Its room is there all the time.
            Box(Modifier.size(40.dp), Alignment.Center) {
                Fades(busy) { CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp) }
                Fades(!busy && text.isNotEmpty()) { SignButton("Clear", Sign.X, across = 18.dp, room = 40.dp, tint = Shade.dim) { onText("") } }
            }
        },
    )
    // Back clears the search before it leaves.
    BackHandler(text.isNotEmpty() && LocalPageNow.current?.onTop != false) { onText(""); focus.clearFocus() }
}

// Nothing to show.

/** Nothing to show: says why, and what to do about it. */
@Composable
fun Nothing(
    title: String,
    sign: Sign? = null,
    text: String? = null,
    modifier: Modifier = Modifier,
    actions: (@Composable ColumnScope.() -> Unit)? = null,
) {
    Column(
        modifier.fillMaxWidth().padding(28.dp), Arrangement.spacedBy(6.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
    ) {
        if (sign != null) Icon(sign, null, Modifier.padding(bottom = 6.dp), Shade.faint, 34.dp)
        Text(title, Modifier.melts(title).widthIn(max = 420.dp), textAlign = TextAlign.Center, style = title(19.0))
        if (text != null) Text(text, Modifier.melts(text).widthIn(max = 420.dp), Shade.dim, textAlign = TextAlign.Center, style = look(15.0))
        if (actions != null) {
            Spacer(Modifier.height(6.dp))
            actions()
        }
    }
}

/** What's in there is this dark or light, words and signs. */
@Composable
fun Inked(colour: Color, content: @Composable () -> Unit) = CompositionLocalProvider(LocalContentColor provides colour, content = content)
