package xyz.t3500000.tether

import java.util.zip.ZipInputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class CompiledTest {
    /** Android refuses the whole update if this isn't as it expects it. */
    @Test
    fun whatGoesAlongWithAnUpdateIsAsAndroidWantsIt() {
        val profile = ByteArray(5000) { (it * 7).toByte() }
        val inside = ZipInputStream(Compiled.zipped(profile, "xyz.t3500000.tether", 66).inputStream()).use { zip ->
            generateSequence(zip::getNextEntry).associate { it.name to zip.readBytes() }
        }
        assertEquals(setOf("primary.prof", "manifest.json"), inside.keys)
        assertArrayEquals(profile, inside["primary.prof"])
        assertEquals("""{"packageName":"xyz.t3500000.tether","versionCode":66}""", inside["manifest.json"]?.decodeToString())
    }
}
