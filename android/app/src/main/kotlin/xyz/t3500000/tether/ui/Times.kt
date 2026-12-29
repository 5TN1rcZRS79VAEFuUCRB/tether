package xyz.t3500000.tether.ui

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.text.format.DateUtils
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.text.DateFormat
import java.util.Calendar
import java.util.Date

/**
 * Which day it is here, and how clocks are read. Whatever says a time or names
 * a day asks this, so that it's written anew once that changes: in an app left
 * open over midnight, yesterday's messages went on looking like today's.
 */
object Today {
    /** A day is known by its noon, which is another moment in another time zone. Known by its midnight, one could be too short. */
    private data class Now(val noon: Long, val upTo24: Boolean)

    private var now by mutableStateOf(Now(noon(System.currentTimeMillis()), false))

    /** Before anything is drawn, for the same reason as [xyz.t3500000.tether.look.Looks.open]. */
    fun open(context: Context) {
        look(context)
        val changes = listOf(Intent.ACTION_DATE_CHANGED, Intent.ACTION_TIME_CHANGED, Intent.ACTION_TIMEZONE_CHANGED)
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) = look(context)
        }
        context.registerReceiver(receiver, IntentFilter().apply { changes.forEach(::addAction) })
    }

    /** Also whenever Tether comes back on the screen: Android may not have told it yet. */
    fun look(context: Context) =
        look(System.currentTimeMillis(), android.text.format.DateFormat.is24HourFormat(context))

    internal fun look(at: Long, upTo24: Boolean) {
        now = Now(noon(at), upTo24)
    }

    /** How many midnights ago that was; less than none for what's still to come. */
    fun since(milliseconds: Long): Int = Math.round((now.noon - noon(milliseconds)) / DateUtils.DAY_IN_MILLIS.toDouble()).toInt()

    fun sameYear(milliseconds: Long): Boolean = year(now.noon) == year(milliseconds)

    /** The format itself knows how clocks are read: [now] is only there so that it's asked again when that changes. */
    fun clock(milliseconds: Long): String = now.run { DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(milliseconds)) }

    private fun year(at: Long) = Calendar.getInstance().apply { timeInMillis = at }.get(Calendar.YEAR)

    private fun noon(at: Long) = Calendar.getInstance().apply {
        timeInMillis = at
        set(Calendar.HOUR_OF_DAY, 12)
        set(Calendar.MINUTE, 0)
        set(Calendar.SECOND, 0)
        set(Calendar.MILLISECOND, 0)
    }.timeInMillis
}

fun clockTime(milliseconds: Long): String = Today.clock(milliseconds)

/** For the list of chats, as short as it can be: the time, Yesterday, Mon, Dec 3 or the date. */
fun briefTime(context: Context, milliseconds: Long): String {
    val days = Today.since(milliseconds)
    return when {
        days <= 0 -> clockTime(milliseconds)
        days == 1 -> "Yesterday"
        days < 7 -> DateUtils.formatDateTime(context, milliseconds, DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_ABBREV_WEEKDAY)
        Today.sameYear(milliseconds) ->
            DateUtils.formatDateTime(context, milliseconds, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_NO_YEAR or DateUtils.FORMAT_ABBREV_MONTH)
        else -> DateFormat.getDateInstance(DateFormat.SHORT).format(Date(milliseconds))
    }
}

/** For the list of devices. */
fun lastUsed(context: Context, milliseconds: Long): String = when (Today.since(milliseconds)) {
    1 -> "Last used yesterday"
    in 2..Int.MAX_VALUE -> "Last used ${briefTime(context, milliseconds)}"
    else -> "Last used today"
}

/**
 * How long something has been going on by now, for a screen reader: "5
 * minutes", "1 hour 20 minutes"; `null` in the first minute. It reads out
 * whatever changes at the place it's at, so with seconds it would never stop.
 */
fun minutesSoFar(milliseconds: Long): String? {
    fun count(number: Long, what: String) = when (number) { 0L -> null; 1L -> "1 $what"; else -> "$number ${what}s" }
    val minutes = milliseconds / 60_000
    return listOfNotNull(count(minutes / 60, "hour"), count(minutes % 60, "minute")).joinToString(" ").ifEmpty { null }
}

/** For the list of chats: how long a call has been going on by now, like "4 min". */
fun goingFor(milliseconds: Long): String {
    val minutes = milliseconds / 60_000
    val (hours, more) = minutes / 60 to minutes % 60
    return if (minutes == 0L) "now" else listOfNotNull("$hours h".takeIf { hours > 0 }, "$more min".takeIf { more > 0 }).joinToString(" ")
}

/** For the line between days in a chat. */
fun dayName(context: Context, milliseconds: Long): String {
    val days = Today.since(milliseconds)
    return when {
        days <= 0 -> "Today"
        days == 1 -> "Yesterday"
        else -> DateUtils.formatDateTime(
            context, milliseconds,
            DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_SHOW_DATE or
                if (Today.sameYear(milliseconds)) DateUtils.FORMAT_NO_YEAR else DateUtils.FORMAT_SHOW_YEAR,
        )
    }
}

/** When something will be over: "9:30 PM", "tomorrow, 9:30 PM", "Mon, 9:30 PM", "Jan 3, 9:30 PM". */
fun timeAhead(context: Context, milliseconds: Long): String {
    val day = when (-Today.since(milliseconds)) {
        in Int.MIN_VALUE..0 -> return clockTime(milliseconds)
        1 -> "tomorrow"
        in 2..6 -> DateUtils.formatDateTime(context, milliseconds, DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_ABBREV_WEEKDAY)
        else -> DateUtils.formatDateTime(context, milliseconds, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_NO_YEAR or DateUtils.FORMAT_ABBREV_MONTH)
    }
    return "$day, ${clockTime(milliseconds)}"
}
