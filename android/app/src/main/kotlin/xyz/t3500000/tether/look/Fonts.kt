package xyz.t3500000.tether.look

import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import xyz.t3500000.tether.R

/** Tether's letters. (design/fonts makes them, for iPhones too: that's where the build takes them from.) */
val Letters = FontFamily(
    Font(R.font.bricolage_regular),
    Font(R.font.bricolage_italic, style = FontStyle.Italic),
    Font(R.font.bricolage_medium, FontWeight.Medium),
    Font(R.font.bricolage_semibold, FontWeight.SemiBold),
    Font(R.font.bricolage_bold, FontWeight.Bold),
    Font(R.font.bricolage_bolditalic, FontWeight.Bold, FontStyle.Italic),
)

/** Drawn for large sizes. */
private val TitleLetters = FontFamily(Font(R.font.bricolage_title, FontWeight.Bold))

/** That large, and that heavy. */
fun look(size: Double, heavy: FontWeight = FontWeight.Normal) =
    TextStyle(fontFamily = Letters, fontSize = size.sp, fontWeight = heavy, lineHeight = (size * 1.25).sp, lineHeightStyle = evenly)

/** What a page is called, and other large words. */
fun title(size: Double) =
    TextStyle(fontFamily = TitleLetters, fontSize = size.sp, fontWeight = FontWeight.Bold, lineHeight = (size * 1.15).sp, lineHeightStyle = evenly)

/** For what people write: every paragraph runs the way its own letters do, whichever way the app's own words run. */
val TextStyle.written: TextStyle get() = copy(textDirection = TextDirection.Content)

/** The same for a line of it among others: they all begin on the same side. */
val TextStyle.writtenInLine: TextStyle
    @Composable get() = written.copy(textAlign = if (LocalLayoutDirection.current == LayoutDirection.Rtl) TextAlign.Right else TextAlign.Left)

/** For a single line that has to fit where it is: as large as it says, or as much smaller as it takes. The least isn't one that
 *  grows with the letters you've set, or with large ones it wouldn't fit after all. */
@Composable
fun fits(least: Double, most: Double) = TextAutoSize.StepBased(with(LocalDensity.current) { least.dp.toSp() }, most.sp, 0.5.sp)

private val evenly = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None)
