package xyz.t3500000.tether.look

import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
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

private val evenly = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None)
