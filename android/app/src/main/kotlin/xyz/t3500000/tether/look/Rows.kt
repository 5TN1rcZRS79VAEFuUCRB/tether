package xyz.t3500000.tether.look

import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.onConsumedWindowInsetsChanged
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyGridItemScope
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp

// What pages and sheets are made of: a head, rows in bunches on a ground of
// their own, and at the bottom what there is to do.

/** What something is painted with, and what lies on it a shade lighter. */
enum class Ground(val under: Color, val row: Color, val button: Color, val edge: Color) {
    /** A page by itself. */
    Page(Shade.side, Shade.up, Shade.higher, Shade.highest),

    /** A page beside the list of chats, which it stands out from. */
    Beside(Shade.ground, Shade.up, Shade.higher, Shade.highest),

    /** A sheet or a question over the rest. */
    Window(Shade.up, Shade.higher, Shade.higher, Shade.highest),
}

val LocalGround = staticCompositionLocalOf { Ground.Page }

/** Lines that are too long are hard to read. */
private val widest = 620.dp

/**
 * A page over the list of chats: what it's about, with the way back beside
 * it, what's on it, and what there is to do at the bottom, over the keyboard.
 * What's on it gets the room to leave free at its edges.
 */
@Composable
fun Page(
    title: String,
    onBack: () -> Unit,
    actions: @Composable RowScope.() -> Unit = {},
    foot: (@Composable () -> Unit)? = null,
    /** Off where what's on it says what it's about. */
    titled: Boolean = true,
    content: @Composable (PaddingValues) -> Unit,
) {
    val sides = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom).exclude(WindowInsets.ime)
    // Beside something else, only what's on its own side.
    var edges by remember { mutableStateOf(sides) }
    val keyboard = rememberKeyboard(ours = false)
    Column(
        Modifier.fillMaxSize().background(LocalGround.current.under).semantics { paneTitle = title }
            .onConsumedWindowInsetsChanged { edges = sides.exclude(it) }.onFocusChanged { if (it.hasFocus) keyboard.ours = true }
            .windowInsetsPadding(keyboard),
    ) {
        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .padding(start = 6.dp, end = 8.dp, top = 8.dp, bottom = 6.dp).heightIn(min = 44.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SignButton("Back", Sign.ArrowLeft, onClick = onBack)
            Box(Modifier.weight(1f).padding(horizontal = 4.dp)) {
                if (titled) {
                    Text(title, Modifier.semantics { heading() }.melts(title), style = title(19.0), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            actions()
        }
        Box(Modifier.weight(1f).fillMaxWidth(), Alignment.TopCenter) {
            content(if (foot == null) edges.asPaddingValues() else edges.only(WindowInsetsSides.Horizontal).asPaddingValues())
        }
        if (foot != null) {
            Eases(
                Modifier.align(Alignment.CenterHorizontally).widthIn(max = widest).fillMaxWidth().windowInsetsPadding(edges)
                    .padding(start = 18.dp, end = 18.dp, top = 10.dp, bottom = 12.dp),
                apart = 8.dp,
                content = foot,
            )
        }
    }
}

/** Bunches of rows, one under the other. */
@Composable
fun Rows(padding: PaddingValues, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(padding), horizontalAlignment = Alignment.CenterHorizontally) {
        Eases(
            Modifier.widthIn(max = widest).fillMaxWidth().padding(start = 18.dp, end = 18.dp, top = 8.dp, bottom = 24.dp),
            apart = 24.dp,
            content = content,
        )
    }
}

/** Only something in the middle: what's missing, or what's done. */
@Composable
fun Middle(padding: PaddingValues, content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(padding), Arrangement.Center, Alignment.CenterHorizontally, content,
)

/**
 * Many rows, made as they're scrolled to. They scroll from the very edge of a wide screen, too. With another [by], like
 * what's searched for, they're other rows: those fade in over the ones that were there.
 */
@Composable
fun LongRows(padding: PaddingValues, modifier: Modifier = Modifier, by: Any? = null, content: LazyListScope.() -> Unit) =
    BoxWithConstraints(modifier.fillMaxSize()) {
        val room = inTheMiddle(padding, maxWidth, bottom = 12.dp)
        Anew(by, Modifier.fillMaxSize()) { LazyColumn(Modifier.fillMaxSize(), contentPadding = room, content = content) }
    }

/** How one of many rows comes and goes, and makes room for others. */
internal fun Modifier.among(row: LazyItemScope): Modifier = with(row) {
    if (Looks.jumps) animateItem(null, null, null) else animateItem(turns(), places, turns())
}

/** And one of many things beside each other. */
internal fun Modifier.among(tile: LazyGridItemScope): Modifier = with(tile) {
    if (Looks.jumps) animateItem(null, null, null) else animateItem(turns(), places, turns())
}

private val places = spring(stiffness = QUICK * QUICK, visibilityThreshold = IntOffset.VisibilityThreshold)

/** Many things beside each other, each at least that wide, made as they're scrolled to. */
@Composable
fun Tiles(padding: PaddingValues, least: Dp, content: LazyGridScope.() -> Unit) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val direction = LocalLayoutDirection.current
    val room = inTheMiddle(padding, maxWidth, bottom = 12.dp)
    LazyVerticalGrid(
        GridCells.Adaptive(least), Modifier.fillMaxSize(),
        contentPadding = PaddingValues(
            room.calculateStartPadding(direction) + 18.dp, 8.dp, room.calculateEndPadding(direction) + 18.dp, room.calculateBottomPadding(),
        ),
        verticalArrangement = Arrangement.spacedBy(10.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        content = content,
    )
}

/** Something else among many rows, with as much room round it as between bunches. */
fun LazyListScope.among(key: Any, content: @Composable ColumnScope.() -> Unit) = item(key) {
    Column(Modifier.among(this).fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp), content = content)
}

/** What the next of many rows are about. */
fun LazyListScope.heading(text: String) = item("heading $text") {
    Heading(text, Modifier.among(this).padding(start = 18.dp, end = 18.dp, top = 12.dp, bottom = 6.dp))
}

/** What stays above many rows: what to search for in them, or which ones to show. */
@Composable
fun Above(padding: PaddingValues, content: @Composable ColumnScope.() -> Unit) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val direction = LocalLayoutDirection.current
    val room = inTheMiddle(padding, maxWidth, bottom = 0.dp)
    Column(
        Modifier.fillMaxWidth().padding(
            start = room.calculateStartPadding(direction) + 18.dp, end = room.calculateEndPadding(direction) + 18.dp, top = 4.dp, bottom = 8.dp,
        ),
        content = content,
    )
}

/** The room beside something on a page that has this much [across], and [bottom] more below it. */
@Composable
private fun inTheMiddle(padding: PaddingValues, across: Dp, bottom: Dp): PaddingValues {
    val direction = LocalLayoutDirection.current
    val start = padding.calculateStartPadding(direction)
    val end = padding.calculateEndPadding(direction)
    val aside = ((across - start - end - widest) / 2).coerceAtLeast(0.dp)
    return PaddingValues(start = start + aside, end = end + aside, bottom = padding.calculateBottomPadding() + bottom)
}

/** Rows that belong together, with what they're about above, and below what went wrong and what else there's to say. */
@Composable
fun Bunch(title: String? = null, note: String? = null, problem: String? = null, content: @Composable () -> Unit) {
    Eases(Modifier.fillMaxWidth(), apart = 9.dp) {
        if (title != null) Heading(title)
        // The ground between them is the line.
        Eases(Modifier.clip(RoundedCornerShape(14.dp)), apart = 1.5.dp, content = content)
        if (problem != null) Note(problem, colour = Shade.bad)
        if (note != null) Note(note)
    }
}

@Composable
fun Heading(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier.padding(horizontal = 2.dp).semantics { heading() }, style = headingWords)
}

private val headingWords = look(14.5, FontWeight.Bold)

/** Small words about something. */
@Composable
fun Note(text: String, modifier: Modifier = Modifier, colour: Color = Shade.dim) {
    Text(text, modifier.eased().melts(text).padding(horizontal = 2.dp), colour, style = noteWords)
}

private val noteWords = look(13.5)
private val rowWords = look(16.0)
private val mainWords = look(16.0, FontWeight.SemiBold)

/** A row's room and ground. */
@Composable
fun Modifier.row(colour: Color = LocalGround.current.row): Modifier =
    fillMaxWidth().background(colour).heightIn(min = 52.dp).padding(horizontal = 14.dp, vertical = 8.dp)

/** What a row says: a sign, what it is, something about that, and what it's set to. */
@Composable
fun RowScope.RowWords(title: String, sign: Sign? = null, detail: String? = null, value: String? = null, colour: Color = Shade.ink) {
    if (sign != null) {
        Box(Modifier.width(24.dp), Alignment.Center) { Icon(sign, null, tint = colour) }
        Spacer(Modifier.width(13.dp))
    }
    Column(Modifier.weight(1f)) {
        Text(title, Modifier.melts(title), colour, style = rowWords)
        if (detail != null) Text(detail, Modifier.eased().melts(detail), Shade.dim, style = noteWords)
    }
    if (value != null) {
        Text(
            value, Modifier.padding(start = 10.dp).melts(value), Shade.dim, style = look(15.0), maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}

/** A row to tap. */
@Composable
fun RowButton(
    title: String,
    sign: Sign? = null,
    detail: String? = null,
    value: String? = null,
    colour: Color = Shade.ink,
    /** To another page. */
    goes: Boolean = false,
    /** To something outside of Tether. */
    leaves: Boolean = false,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    Row(
        Modifier.clickable(enabled = enabled, role = Role.Button, onClick = onClick).row().ready(enabled),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RowWords(title, sign, detail, value, colour)
        val end = if (goes) Sign.ChevronRight else if (leaves) Sign.ExternalLink else null
        if (end != null) Icon(end, null, Modifier.padding(start = 10.dp), Shade.faint, 18.dp)
    }
}

/** What a bunch of rows is about, to tap. */
@Composable
fun MainRow(title: String, sign: Sign? = null, enabled: Boolean = true, onClick: () -> Unit) {
    val mine = LocalMine.current
    Row(
        Modifier.clickable(enabled = enabled, role = Role.Button, onClick = onClick).row(mine.middle).ready(enabled),
        Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
        Alignment.CenterVertically,
    ) {
        if (sign != null) Icon(sign, null, tint = mine.line, across = 20.dp)
        Text(title, color = mine.line, style = mainWords)
    }
}

/** A row to switch on and off. */
@Composable
fun RowSwitch(title: String, on: Boolean, sign: Sign? = null, detail: String? = null, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.toggleable(on, enabled = enabled, role = Role.Switch, onValueChange = onChange).row(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RowWords(title, sign, detail)
        Spacer(Modifier.width(14.dp))
        Switch(
            on, null, enabled = enabled,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Shade.ink, checkedTrackColor = Shade.good, checkedBorderColor = Color.Transparent,
                uncheckedThumbColor = Shade.dim, uncheckedTrackColor = Shade.highest, uncheckedBorderColor = Color.Transparent,
            ),
        )
    }
}

/** One of a few, with a tick at the one that's chosen. */
@Composable
fun Choice(title: String, on: Boolean, detail: String? = null, sign: Sign? = null, onChoose: () -> Unit) {
    Row(
        Modifier.selectable(on, role = Role.RadioButton, onClick = onChoose).row(), verticalAlignment = Alignment.CenterVertically,
    ) {
        RowWords(title, sign, detail)
        Box(Modifier.padding(start = 12.dp).size(20.dp)) { Fades(on) { Icon(Sign.Check, null, tint = LocalMine.current.line, across = 20.dp) } }
    }
}

/** A few things side by side, one of which shows. */
@Composable
fun Segments(names: List<String>, chosen: Int, modifier: Modifier = Modifier, onChoose: (Int) -> Unit) {
    Row(
        modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp))
            .background(if (LocalGround.current == Ground.Window) Shade.ground else Shade.up).padding(4.dp),
        Arrangement.spacedBy(2.dp),
    ) {
        names.forEachIndexed { at, name ->
            val on = at == chosen
            Box(
                Modifier.weight(1f).clip(RoundedCornerShape(9.dp)).melts(on).background(if (on) Shade.highest else Color.Transparent)
                    .selectable(on, role = Role.Tab) { onChoose(at) }.heightIn(min = 38.dp).padding(horizontal = 6.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    name, color = if (on) Shade.ink else Shade.dim, style = look(14.5, FontWeight.Medium), maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** Somebody, or a chat: on no ground of their own, their pictures in line with everything else. */
@Composable
fun PersonRow(
    name: String,
    picture: ImageBitmap?,
    modifier: Modifier = Modifier,
    /** Whose initials there are if there's no picture. */
    avatarName: String = name,
    detail: String? = null,
    detailColour: Color = Shade.dim,
    onClick: (() -> Unit)? = null,
    end: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier.padding(horizontal = 10.dp).clip(RoundedCornerShape(12.dp))
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier).person(),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Avatar(avatarName, 38.dp, picture)
        Column(Modifier.weight(1f)) {
            Text(name, Modifier.melts(name), style = look(16.0, FontWeight.Medium), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Eases { if (detail != null) Text(detail, Modifier.eased().melts(detail to detailColour), detailColour, style = noteWords) }
        }
        end?.invoke()
    }
}

private fun Modifier.person() = fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 8.dp, vertical = 6.dp)

/** Somebody, or a chat, to tick. */
@Composable
fun TickRow(name: String, picture: ImageBitmap?, on: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true, onChange: () -> Unit) {
    Row(
        modifier.padding(horizontal = 10.dp).clip(RoundedCornerShape(12.dp)).toggleable(on, enabled, Role.Checkbox) { onChange() }.person(),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Avatar(name, 38.dp, picture)
        Text(name, Modifier.weight(1f), style = look(16.0, FontWeight.Medium), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Tick(on, Hues.of(name), Modifier.padding(end = 6.dp))
    }
}

/** Ticked or not, in the colour of whoever it's for. */
@Composable
fun Tick(on: Boolean, hue: Hue, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(7.dp)
    Box(
        modifier.size(22.dp).melts(on).then(if (on) Modifier.background(hue.line, shape) else Modifier.border(1.8.dp, Shade.faint, shape)),
        contentAlignment = Alignment.Center,
    ) { if (on) Icon(Sign.Check, null, tint = hue.on, across = 15.dp) }
}
