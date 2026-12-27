package xyz.t3500000.tether.ui

import androidx.compose.ui.text.AnnotatedString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AccountTest {
    @Test fun aLicenceFitsANarrowPage() = assertEquals(
        "PREAMBLE\nThe goals of the Open Font License (OFL) are to stimulate worldwide development.\n\nThe end.",
        unbroken("---\nPREAMBLE\nThe goals of the Open Font License (OFL) are to stimulate worldwide\ndevelopment.\n\nThe end."),
    )

    @Test fun aCodeStandsInFours() {
        for ((typed, shown) in listOf("" to "", "123" to "123", "1234" to "1234", "12345" to "1234-5", "123456789012" to "1234-5678-9012")) {
            val code = InFours.filter(AnnotatedString(typed))
            assertEquals(shown, code.text.text)
            for (place in 0..typed.length) {
                val there = code.offsetMapping.originalToTransformed(place)
                assertTrue("$place of $typed", there in 0..shown.length)
                // The cursor stands behind the same digits as before, and comes back to where it was.
                assertEquals(typed.take(place), shown.take(there).replace("-", ""))
                assertEquals(place, code.offsetMapping.transformedToOriginal(there))
            }
            for (place in 0..shown.length) assertEquals(shown.take(place).replace("-", "").length, code.offsetMapping.transformedToOriginal(place))
        }
    }
}
