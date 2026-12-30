package xyz.t3500000.tether

import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import androidx.profileinstaller.DeviceProfileWriter
import androidx.profileinstaller.ProfileInstaller
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/**
 * What goes along with an update so that Android compiles what matters of it
 * while it's installed. Without, that only happens once the phone has been
 * charging for a night, and until then everything moves in jerks.
 *
 * Android takes it as a second file beside the APK: a zip that names the parts
 * (app/src/main/baseline-prof.txt). The APK has those in it, in the way
 * of one Android version. It's only made of the APK, which was checked before.
 */
internal object Compiled {
    /** That file for this APK. None where Android wouldn't know what it is. */
    @SuppressLint("RestrictedApi") // Nothing else knows how each Android version wants it.
    fun beside(context: Context, apk: File): ByteArray? {
        // An older one would take it for a broken APK.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return null
        val packages = context.packageManager
        val info = packages.getPackageArchiveInfo(apk.path, 0) ?: return null
        val inside = info.applicationInfo ?: return null
        inside.sourceDir = apk.path
        inside.publicSourceDir = apk.path
        val made = File.createTempFile("compiled", null, context.cacheDir)
        try {
            val writer = DeviceProfileWriter(
                packages.getResourcesForApplication(inside).assets, Runnable::run, Quiet, "base.apk", "dexopt/baseline.prof", "dexopt/baseline.profm", made,
            )
            if (!writer.deviceAllowsProfileInstallerAotWrites() || !writer.read().transcodeIfNeeded().write()) return null
            return zipped(made.readBytes(), info.packageName, info.longVersionCode)
        } finally {
            made.delete()
        }
    }

    /** Some phones want to know what it belongs to. */
    internal fun zipped(profile: ByteArray, name: String, version: Long): ByteArray {
        val all = ByteArrayOutputStream()
        ZipOutputStream(all).use { zip ->
            zip.putNextEntry(ZipEntry("primary.prof"))
            zip.write(profile)
            zip.putNextEntry(ZipEntry("manifest.json"))
            zip.write("""{"packageName":"$name","versionCode":$version}""".toByteArray())
        }
        return all.toByteArray()
    }

    private object Quiet : ProfileInstaller.DiagnosticsCallback {
        override fun onDiagnosticReceived(code: Int, data: Any?) = Unit
        override fun onResultReceived(code: Int, data: Any?) = Unit
    }
}
