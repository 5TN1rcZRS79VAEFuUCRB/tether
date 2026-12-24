package xyz.t3500000.tether

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.RemoteInput
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Decline from the notification without opening Tether. */
class DeclineReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val conversation = intent.getStringExtra(Notifications.EXTRA_CONVERSATION) ?: return
        val call = intent.getStringExtra(Notifications.EXTRA_CALL) ?: return
        val tether = (context.applicationContext as TetherApp).tether
        val done = goAsync()
        CoroutineScope(Dispatchers.Main).launch {
            try {
                tether.calls.decline(conversation, call)
            } finally {
                done.finish()
            }
        }
    }
}

/** Reply and Mark as Read, from a notification without opening Tether, and the notification being swiped away. */
class MessageReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val tether = (context.applicationContext as TetherApp).tether
        if (intent.action == Notifications.ACTION_DISMISSED) return tether.notifications.dismissed()
        val conversation = intent.getStringExtra(Notifications.EXTRA_CONVERSATION) ?: return
        val done = goAsync()
        CoroutineScope(Dispatchers.Main).launch {
            try {
                // Android allows about ten seconds. What isn't sent by then waits, and goes later.
                withTimeoutOrNull(9_000) {
                    when (intent.action) {
                        Notifications.ACTION_REPLY -> {
                            val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(Notifications.EXTRA_TEXT)?.trim()
                            if (!text.isNullOrEmpty()) tether.reply(conversation, text.toString())
                        }
                        Notifications.ACTION_READ -> {
                            tether.notifications.clearMessages(conversation)
                            tether.read(conversation)
                        }
                    }
                }
            } finally {
                done.finish()
            }
        }
    }
}

/**
 * A push came, but what it was about couldn't be fetched then; or Tether was
 * left with something still to send. Android runs this once there's a
 * connection (at once, if there is), and keeps Tether going meanwhile.
 */
class CatchUp : JobService() {
    private var work: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        val tether = (application as TetherApp).tether
        work = CoroutineScope(Dispatchers.Main).launch {
            val done = tether.finish()
            tether.notifications.settled()
            jobFinished(params, !done)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        work?.cancel()
        return true
    }

    companion object {
        private const val ID = 1

        fun schedule(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java)
            fun job() = JobInfo.Builder(ID, ComponentName(context, CatchUp::class.java))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setBackoffCriteria(30_000, JobInfo.BACKOFF_POLICY_EXPONENTIAL)
            val soon = if (Build.VERSION.SDK_INT >= 31) runCatching { scheduler.schedule(job().setExpedited(true).build()) }.getOrNull() else null
            // Android only runs so many of those a day.
            if (soon != JobScheduler.RESULT_SUCCESS) scheduler.schedule(job().build())
        }
    }
}
