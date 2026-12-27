package xyz.t3500000.tether.look

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

// What pages and sheets are made of: a head, rows in bunches on a ground of
// their own, and at the bottom what there is to do.

/** What something is painted with, and what lies on it a shade lighter. */
enum class Ground(val under: Color, val row: Color, val button: Color, val edge: Color) {
    /** A page by itself. */
    Page(Shade.side, Shade.up, Shade.higher, Shade.highest),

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
    foot: (@Composable ColumnScope.() -> Unit)? = null,
    content: @Composable (PaddingValues) -> Unit,
) {
    Column(Modifier.fillMaxSize().background(Shade.side).imePadding()) {
        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .padding(start = 6.dp, end = 8.dp, top = 8.dp, bottom = 6.dp).heightIn(min = 44.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SignButton("Back", Sign.ArrowLeft, onClick = onBack)
            Text(
                title, Modifier.weight(1f).padding(horizontal = 4.dp).semantics { heading() },
                style = title(19.0), maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            actions()
        }
        val edges = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom).exclude(WindowInsets.ime)
        Box(Modifier.weight(1f).fillMaxWidth(), Alignment.TopCenter) {
            content(if (foot == null) edges.asPaddingValues() else edges.only(WindowInsetsSides.Horizontal).asPaddingValues())
        }
        if (foot != null) {
            Column(
                Modifier.align(Alignment.CenterHorizontally).widthIn(max = widest).fillMaxWidth().windowInsetsPadding(edges)
                    .padding(start = 18.dp, end = 18.dp, top = 10.dp, bottom = 12.dp),
                Arrangement.spacedBy(8.dp),
                content = foot,
            )
        }
    }
}

/** Bunches of rows, one under the other. */
@Composable
fun Rows(padding: PaddingValues, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(padding), horizontalAlignment = Alignment.CenterHorizontally) {
        Column(
            Modifier.widthIn(max = widest).fillMaxWidth().padding(start = 18.dp, end = 18.dp, top = 8.dp, bottom = 24.dp),
            Arrangement.spacedBy(24.dp),
            content = content,
        )
    }
}

/** Rows that belong together, with what they're about above, and what there's to say about them below. */
@Composable
fun Bunch(title: String? = null, note: String? = null, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(9.dp)) {
        if (title != null) Heading(title)
        // The ground between them is the line.
        Column(Modifier.clip(RoundedCornerShape(14.dp)), Arrangement.spacedBy(1.5.dp), content = content)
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
    Text(text, modifier.padding(horizontal = 2.dp), colour, style = noteWords)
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
        Text(title, color = colour, style = rowWords)
        if (detail != null) Text(detail, color = Shade.dim, style = noteWords)
    }
    if (value != null) {
        Text(value, Modifier.padding(start = 10.dp), Shade.dim, style = look(15.0), maxLines = 1, overflow = TextOverflow.Ellipsis)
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
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    Row(
        Modifier.clickable(enabled = enabled, role = Role.Button, onClick = onClick).row().alpha(if (enabled) 1f else 0.45f),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RowWords(title, sign, detail, value, colour)
        if (goes) Icon(Sign.ChevronRight, null, Modifier.padding(start = 10.dp), Shade.faint, 18.dp)
    }
}

/** What a bunch of rows is about, to tap. */
@Composable
fun MainRow(title: String, sign: Sign? = null, onClick: () -> Unit) {
    val mine = LocalMine.current
    Row(
        Modifier.clickable(role = Role.Button, onClick = onClick).row(mine.middle),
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
fun Choice(title: String, on: Boolean, detail: String? = null, onChoose: () -> Unit) {
    Row(
        Modifier.selectable(on, role = Role.RadioButton, onClick = onChoose).row(), verticalAlignment = Alignment.CenterVertically,
    ) {
        RowWords(title, detail = detail)
        Box(Modifier.padding(start = 12.dp).size(20.dp)) { if (on) Icon(Sign.Check, null, tint = LocalMine.current.line, across = 20.dp) }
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
                Modifier.weight(1f).clip(RoundedCornerShape(9.dp)).background(if (on) Shade.highest else Color.Transparent)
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
            Text(name, style = look(16.0, FontWeight.Medium), maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (detail != null) Text(detail, color = detailColour, style = noteWords)
        }
        end?.invoke()
    }
}

private fun Modifier.person() = fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 8.dp, vertical = 6.dp)

/** Somebody, or a chat, to tick. */
@Composable
fun TickRow(name: String, picture: ImageBitmap?, on: Boolean, enabled: Boolean = true, onChange: () -> Unit) {
    Row(
        Modifier.padding(horizontal = 10.dp).clip(RoundedCornerShape(12.dp)).toggleable(on, enabled, Role.Checkbox) { onChange() }.person(),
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
        modifier.size(22.dp).then(if (on) Modifier.background(hue.line, shape) else Modifier.border(1.8.dp, Shade.faint, shape)),
        contentAlignment = Alignment.Center,
    ) { if (on) Icon(Sign.Check, null, tint = hue.on, across = 15.dp) }
}
