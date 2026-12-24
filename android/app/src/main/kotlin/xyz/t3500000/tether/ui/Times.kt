package xyz.t3500000.tether.ui

import android.content.Context
import android.text.format.DateUtils
import java.text.DateFormat
import java.util.Calendar
import java.util.Date

/** How many midnights ago that was. */
private fun daysAgo(milliseconds: Long): Int {
    fun midnight(at: Long) = Calendar.getInstance().apply {
        timeInMillis = at
        // Noon, so a change of the clocks can't make a day too short.
        set(Calendar.HOUR_OF_DAY, 12)
        set(Calendar.MINUTE, 0)
        set(Calendar.SECOND, 0)
        set(Calendar.MILLISECOND, 0)
    }.timeInMillis
    return Math.round((midnight(System.currentTimeMillis()) - midnight(milliseconds)) / DateUtils.DAY_IN_MILLIS.toDouble()).toInt()
}

private fun thisYear(milliseconds: Long): Boolean =
    Calendar.getInstance().get(Calendar.YEAR) == Calendar.getInstance().apply { timeInMillis = milliseconds }.get(Calendar.YEAR)

fun clockTime(milliseconds: Long): String = DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(milliseconds))

/** For the list of chats, as short as it can be: the time, Yesterday, Mon, Dec 3 or the date. */
fun briefTime(context: Context, milliseconds: Long): String {
    val days = daysAgo(milliseconds)
    return when {
        days <= 0 -> clockTime(milliseconds)
        days == 1 -> "Yesterday"
        days < 7 -> DateUtils.formatDateTime(context, milliseconds, DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_ABBREV_WEEKDAY)
        thisYear(milliseconds) ->
            DateUtils.formatDateTime(context, milliseconds, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_NO_YEAR or DateUtils.FORMAT_ABBREV_MONTH)
        else -> DateFormat.getDateInstance(DateFormat.SHORT).format(Date(milliseconds))
    }
}

/** For the list of devices. */
fun lastUsed(context: Context, milliseconds: Long): String = when (daysAgo(milliseconds)) {
    1 -> "Last used yesterday"
    in 2..Int.MAX_VALUE -> "Last used ${briefTime(context, milliseconds)}"
    else -> "Last used today"
}

/** For the line between days in a chat. */
fun dayName(context: Context, milliseconds: Long): String {
    val days = daysAgo(milliseconds)
    return when {
        days <= 0 -> "Today"
        days == 1 -> "Yesterday"
        else -> DateUtils.formatDateTime(
            context, milliseconds,
            DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_SHOW_DATE or
                if (thisYear(milliseconds)) DateUtils.FORMAT_NO_YEAR else DateUtils.FORMAT_SHOW_YEAR,
        )
    }
}
