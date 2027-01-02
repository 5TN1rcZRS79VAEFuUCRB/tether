package xyz.t3500000.tether

import android.annotation.SuppressLint
import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Log
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.IntentCompat
import androidx.core.content.edit
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.core.Release
import xyz.t3500000.tether.core.TetherException

/** Said behind the version: nothing. */
const val VERSION_FROM = ""

/**
 * Finding, getting and installing a newer Tether. A banner offers it, and from
 * Android 12 on it also comes by itself ([QuietUpdate]).
 */
class Updates(private val app: Application, private val scope: CoroutineScope, private val tether: Tether) {
    /** @property percent how much of it is here, while it's coming
     *  @property file the whole of it
     *  @property installing Android is at it */
    data class State(
        val release: Release,
        val percent: Int? = null,
        val file: File? = null,
        val installing: Boolean = false,
        val problem: String? = null,
    )

    private val found = MutableStateFlow<State?>(null)
    val state: StateFlow<State?> = found
    private var checked = 0L
    /** Off in Android's settings, to let Tether install things. */
    private var allowing = false
    /** The one that Android is to install, as it calls it. None yet: whatever it says is about the last one, from before Tether was closed. */
    @Volatile private var session: Int? = null
    private var patience: Job? = null
    private val folder get() = File(app.cacheDir, "update")
    private val settings get() = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
    private val version: String get() = app.packageManager.getPackageInfo(app.packageName, 0).versionName.orEmpty()

    init {
        if (Build.VERSION.SDK_INT >= 31) QuietUpdate.schedule(app)
    }

    /**
     * Look for one, once an hour at most. Asked of the Tether server,
     * which watches the releases: the phone never contacts GitHub just to check.
     */
    fun check() {
        NotificationManagerCompat.from(app).cancel(ID)
        if (allowing) {
            allowing = false
            if (app.packageManager.canRequestPackageInstalls()) return go()
        }
        val client = tether.client.value ?: return
        val now = System.currentTimeMillis()
        if (now - checked < EVERY || found.value.let { it?.percent != null || it?.file != null }) return
        checked = now
        scope.launch {
            runCatching { client.newerRelease(version) }
                .onSuccess { release ->
                    found.value = release?.let { State(it) }
                    if (release == null) withContext(Dispatchers.IO) { folder.deleteRecursively() }
                }
                .onFailure { checked = 0 }
        }
    }

    /** The banner's button: get it, or install it once it's here. */
    fun go() {
        val now = found.value ?: return
        if (now.percent != null || now.installing) return
        scope.launch {
            val file = now.file ?: get(now.release) ?: return@launch
            // Installing closes Tether: only right away if nothing else has been started meanwhile.
            val busy = !tether.foreground || tether.visibleConversation.value != null || tether.calls.active.value != null
            if (now.file == null && busy) return@launch
            if (tether.calls.active.value != null) {
                return@launch Toast.makeText(app, "Installing closes Tether. Hang up first.", Toast.LENGTH_LONG).show()
            }
            if (app.packageManager.canRequestPackageInstalls()) install(now.release, file) else allow()
        }
    }

    /**
     * Get a newer one and put it in place, all without a word, while nobody's
     * using the phone. Android only lets Tether do that if it may install
     * things at all, which the banner asks for the first time.
     */
    suspend fun quietly() {
        if (Build.VERSION.SDK_INT < 31 || !app.packageManager.canRequestPackageInstalls()) return
        val client = tether.awaitClient() ?: return
        val release = runCatching { client.newerRelease(version) }.getOrNull() ?: return
        // It didn't work then, so it won't now. There's still the banner.
        if (settings.getString(TRIED, null) == release.version) return
        val known = found.value
        if (known?.percent != null || known?.installing == true) return
        val file = known?.file?.takeIf { known.release == release } ?: get(release, quiet = true) ?: return
        // Installing it ends Tether, and its notifications go. In the end that's worth it.
        val unseen = tether.notifications.any() && System.currentTimeMillis() - file.lastModified() < UNSEEN
        if (tether.foreground || tether.calls.active.value != null || tether.calls.ringing.value != null || unseen) return
        Log.i("Tether", "installing ${release.version} while nobody's looking")
        settings.edit(commit = true) { putString(TRIED, release.version) }
        install(release, file, quiet = true)
    }

    /** Android has every app allowed by hand to install things, once. It goes on from there when you're back. */
    private fun allow() {
        val page = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.fromParts("package", app.packageName, null))
        runCatching { app.startActivity(page.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.onSuccess {
            allowing = true
            Toast.makeText(app, "Allow Tether to install its update, then go back.", Toast.LENGTH_LONG).show()
        }.onFailure { failed(it.message) }
    }

    private suspend fun get(release: Release, quiet: Boolean = false): File? {
        val client = tether.client.value ?: return null
        found.value = State(release, percent = 0)
        val watching = scope.launch {
            while (true) {
                delay(250)
                val percent = client.releaseDownloaded()?.toInt() ?: continue
                if (found.value?.percent != null) found.value = State(release, percent = percent)
            }
        }
        val got = runCatching { File(client.downloadRelease(release, folder.path)) }
        watching.cancel()
        found.value = got.fold({ State(release, file = it) }) { error ->
            if (error !is CancellationException) Log.w("Tether", "couldn't get the new version", error)
            if (quiet) return@fold State(release)
            when (error) {
                // Not signed for this: by hand, then.
                is TetherException.Server, is TetherException.NotFound -> {
                    val page = Uri.parse(release.androidUrl ?: release.pageUrl)
                    runCatching { app.startActivity(Intent(Intent.ACTION_VIEW, page).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                    State(release)
                }
                is TetherException.Network -> State(release, problem = "Couldn't get Tether ${release.version}.")
                else -> State(release, problem = error.message)
            }
        }
        return got.getOrNull()
    }

    /**
     * Until it closes Tether, Android shows nothing of it, and it may take half a minute: Google Play Protect looks at it
     * first. Asked again meanwhile, it would start over. If it never answers, you can do that after all.
     */
    private fun installing() {
        found.value = found.value?.copy(installing = true, problem = null)
        patience?.cancel()
        patience = scope.launch {
            // Anew when you're back from what Android asks.
            ProcessLifecycleOwner.get().lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                delay(PATIENCE)
                found.value = found.value?.copy(installing = false)
                this@launch.cancel()
            }
        }
    }

    private suspend fun install(release: Release, file: File, quiet: Boolean = false) {
        if (!quiet) installing()
        // Only the app itself, if it didn't work with what makes it fast from the start.
        val plain = settings.getBoolean(PLAIN, false)
        runCatching {
            withContext(Dispatchers.IO) {
                val installer = app.packageManager.packageInstaller
                session = NONE
                // Any that weren't finished.
                installer.mySessions.forEach { runCatching { installer.abandonSession(it.sessionId) } }
                val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
                params.setAppPackageName(app.packageName)
                // Once Tether has installed itself, Android needn't ask again.
                if (Build.VERSION.SDK_INT >= 31) {
                    params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
                }
                val compiled = if (plain) null else runCatching { Compiled.beside(app, file) }.getOrNull()
                val id = installer.createSession(params)
                session = id
                installer.openSession(id).use { session ->
                    // Android goes by these names: the second one belongs to the first.
                    session.openWrite("base.apk", 0, file.length()).use { out ->
                        file.inputStream().use { it.copyTo(out) }
                        session.fsync(out)
                    }
                    if (compiled != null) session.openWrite("base.dm", 0, compiled.size.toLong()).use { out ->
                        out.write(compiled)
                        session.fsync(out)
                    }
                    if (!quiet) settings.edit(commit = true) { putString(INSTALLING, release.version) }
                    // Android fills in how it went.
                    val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                    val answer = Intent(app, UpdateReceiver::class.java).setAction(UpdateReceiver.ANSWER)
                        .putExtra(UpdateReceiver.QUIET, quiet).putExtra(UpdateReceiver.PLAIN, plain)
                    session.commit(
                        PendingIntent.getBroadcast(app, 0, answer, PendingIntent.FLAG_UPDATE_CURRENT or mutable).intentSender,
                    )
                }
            }
        }.onFailure {
            if (!plain && it !is CancellationException) {
                settings.edit(commit = true) { putBoolean(PLAIN, true) }
                return install(release, file, quiet)
            }
            if (quiet) Log.w("Tether", "couldn't install the new version", it) else failed(it.message)
        }
    }

    /** What Android says about installing it. Nothing once it's done: that ends Tether. */
    fun answered(intent: Intent) {
        // One that was given up for another try.
        if (session.let { it != null && it != intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, it) }) return
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        val why = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
        val quiet = intent.getBooleanExtra(UpdateReceiver.QUIET, false)
        Log.i("Tether", "installing it: $status $why")
        val refused = status !in listOf(PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_PENDING_USER_ACTION, PackageInstaller.STATUS_FAILURE_ABORTED)
        if (refused && !intent.getBooleanExtra(UpdateReceiver.PLAIN, true)) {
            // It may be what went along with it. So the app alone: right away, or the next
            // time nobody's looking, as Android asks when two follow each other that fast.
            settings.edit(commit = true) {
                putBoolean(PLAIN, true)
                remove(TRIED)
            }
            if (quiet) return
            found.value?.let { known -> known.file?.let { file -> scope.launch { install(known.release, file) }; return } }
        }
        // If Android wants to ask first, that's for when somebody's there.
        if (quiet) return
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val ask = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java) ?: return
                runCatching { app.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.onFailure { failed(it.message) }
            }
            PackageInstaller.STATUS_SUCCESS -> Unit
            // You said no, and it's still there for later. Or Play Protect did, which Android only tells apart in its message.
            PackageInstaller.STATUS_FAILURE_ABORTED ->
                if ("VERIFICATION" in why.orEmpty()) failed(why, "Google Play Protect stopped it.") else failed(why, null)
            PackageInstaller.STATUS_FAILURE_STORAGE -> failed(why, "There isn't enough space for it.")
            PackageInstaller.STATUS_FAILURE_BLOCKED -> failed(why, "This phone's settings don't allow it.")
            else -> failed(why)
        }
    }

    private fun failed(why: String?, problem: String? = "Android couldn't install it.") {
        Log.w("Tether", "couldn't install the new version: $why")
        patience?.cancel()
        settings.edit { remove(INSTALLING) }
        found.value = found.value?.copy(installing = false, problem = problem)
    }

    /** This is the new version. Android has closed Tether for it, so say that it's done. */
    @SuppressLint("MissingPermission") // Without it, nothing is said.
    fun installed() {
        settings.edit { remove(PLAIN) }
        if (settings.getString(INSTALLING, null) == null) return
        settings.edit { remove(INSTALLING) }
        val manager = NotificationManagerCompat.from(app)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, "Updates", NotificationManager.IMPORTANCE_DEFAULT).apply { setSound(null, null) },
        )
        val open = Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val notification = NotificationCompat.Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(Notifications.COLOR)
            .setContentTitle("Tether $version is installed")
            .setContentText("Tap to open it again.")
            .setAutoCancel(true)
            .setContentIntent(PendingIntent.getActivity(app, 9, open, PendingIntent.FLAG_IMMUTABLE))
            .build()
        runCatching { manager.notify(ID, notification) }
    }

    private companion object {
        const val EVERY = 60 * 60 * 1000L
        /** How long Android may take to install one without a word. */
        const val PATIENCE = 60 * 1000L
        /** No session of Android's has this number. */
        const val NONE = -1
        /** How long notifications nobody has looked at keep it from being installed quietly. */
        const val UNSEEN = 3 * 24 * 60 * 60 * 1000L
        const val INSTALLING = "installing"
        const val TRIED = "tried"
        const val PLAIN = "plain"
        const val CHANNEL = "updates"
        const val ID = 3
    }
}

/** How installing went, and the first thing the new version hears. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val updates = (context.applicationContext as TetherApp).tether.updates
        when (intent.action) {
            ANSWER -> updates.answered(intent)
            Intent.ACTION_MY_PACKAGE_REPLACED -> updates.installed()
        }
    }

    companion object {
        const val ANSWER = "xyz.t3500000.tether.INSTALLED"
        const val QUIET = "quiet"
        const val PLAIN = "plain"
    }
}

/**
 * Has Android look for a newer Tether a few times a day, and install it. Only
 * over Wi-Fi, and while nobody has used the phone for an hour or so.
 */
class QuietUpdate : JobService() {
    private var work: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        val updates = (application as TetherApp).tether.updates
        work = CoroutineScope(Dispatchers.Main).launch {
            updates.quietly()
            jobFinished(params, false)
        }
        return true
    }

    /** Someone's back, or the Wi-Fi is gone: another time. */
    override fun onStopJob(params: JobParameters): Boolean {
        work?.cancel()
        return false
    }

    companion object {
        private const val ID = 2
        private const val EVERY = 6 * 60 * 60 * 1000L

        fun schedule(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java)
            if (scheduler.getPendingJob(ID) != null) return
            scheduler.schedule(
                JobInfo.Builder(ID, ComponentName(context, QuietUpdate::class.java))
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                    .setRequiresDeviceIdle(true)
                    .setRequiresBatteryNotLow(true)
                    .setPeriodic(EVERY)
                    .build(),
            )
        }
    }
}
