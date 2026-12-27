package xyz.t3500000.tether.look

import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.interaction.FocusInteraction
import androidx.compose.foundation.interaction.HoverInteraction
import androidx.compose.foundation.interaction.Interaction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalRippleConfiguration
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/** What's behind a window that's open. */
val Behind = Color(0x99030306)

private val typography = Typography(
    displayLarge = title(34.0), displayMedium = title(30.0), displaySmall = title(27.0),
    headlineLarge = title(25.0), headlineMedium = title(23.0), headlineSmall = title(21.0),
    titleLarge = title(19.0), titleMedium = look(16.0, FontWeight.SemiBold), titleSmall = look(14.5, FontWeight.Bold),
    bodyLarge = look(16.0), bodyMedium = look(15.0), bodySmall = look(13.5),
    labelLarge = look(15.0, FontWeight.SemiBold), labelMedium = look(13.0, FontWeight.Medium), labelSmall = look(12.0, FontWeight.Medium),
)

private val shapes = Shapes(
    extraSmall = RoundedCornerShape(9.dp), small = RoundedCornerShape(11.dp), medium = RoundedCornerShape(14.dp),
    large = RoundedCornerShape(16.dp), extraLarge = RoundedCornerShape(20.dp),
)

/** What everything in here looks like: dark, in Tether's letters, with what's yours in your colour. */
@Composable
fun TetherTheme(mine: Hue, content: @Composable () -> Unit) {
    val dim = Shade.dim
    // For what's still the system's own kind: switches, menus, questions.
    val colours = remember(mine, dim) {
        darkColorScheme(
            primary = mine.line, onPrimary = mine.on, primaryContainer = mine.middle, onPrimaryContainer = Shade.ink,
            inversePrimary = mine.on,
            secondary = mine.line, onSecondary = mine.on, secondaryContainer = mine.middle, onSecondaryContainer = Shade.ink,
            tertiary = mine.count, onTertiary = mine.on, tertiaryContainer = mine.middle, onTertiaryContainer = Shade.ink,
            background = Shade.side, onBackground = Shade.ink, surface = Shade.side, onSurface = Shade.ink,
            surfaceVariant = Shade.higher, onSurfaceVariant = dim, surfaceTint = Color.Transparent,
            inverseSurface = Shade.paper, inverseOnSurface = Shade.print,
            error = Shade.bad, onError = Shade.side, errorContainer = Shade.higher, onErrorContainer = Shade.bad,
            outline = Shade.faint, outlineVariant = Shade.rule, scrim = Behind,
            surfaceBright = Shade.higher, surfaceDim = Shade.side, surfaceContainerLowest = Shade.side,
            surfaceContainerLow = Shade.up, surfaceContainer = Shade.up, surfaceContainerHigh = Shade.up,
            surfaceContainerHighest = Shade.higher,
        )
    }
    MaterialTheme(colours, shapes = shapes, typography = typography) {
        CompositionLocalProvider(
            LocalMine provides mine,
            LocalContentColor provides Shade.ink,
            LocalTextStyle provides typography.bodyLarge,
            LocalTextSelectionColors provides TextSelectionColors(mine.line, mine.line.copy(alpha = 0.35f)),
            LocalIndication provides Pressed,
            LocalRippleConfiguration provides null,
            content = content,
        )
    }
}

/** What's pressed gets a shade lighter, at once, in place of circles that spread. With a keyboard, so does where one is. */
object Pressed : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = Lighter(interactionSource, 0.08f)
    override fun equals(other: Any?) = other === this
    override fun hashCode() = 1
}

/** For what shows by itself that it was pressed. */
object Focused : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = Lighter(interactionSource, 0f)
    override fun equals(other: Any?) = other === this
    override fun hashCode() = 2
}

private class Lighter(private val source: InteractionSource, private val pressed: Float) : Modifier.Node(), DrawModifierNode {
    private val now = mutableListOf<Interaction>()

    override fun onAttach() {
        coroutineScope.launch {
            source.interactions.collect {
                when (it) {
                    is PressInteraction.Press, is HoverInteraction.Enter, is FocusInteraction.Focus -> now += it
                    is PressInteraction.Release -> now -= it.press
                    is PressInteraction.Cancel -> now -= it.press
                    is HoverInteraction.Exit -> now -= it.enter
                    is FocusInteraction.Unfocus -> now -= it.focus
                }
                invalidateDraw()
            }
        }
    }

    override fun onDetach() = now.clear()

    override fun ContentDrawScope.draw() {
        drawContent()
        val strong = when {
            now.any { it is PressInteraction.Press } -> pressed
            now.any { it is FocusInteraction.Focus } -> 0.12f
            now.isNotEmpty() -> pressed / 2
            else -> 0f
        }
        if (strong > 0) drawRect(Shade.ink.copy(alpha = strong))
    }
}
