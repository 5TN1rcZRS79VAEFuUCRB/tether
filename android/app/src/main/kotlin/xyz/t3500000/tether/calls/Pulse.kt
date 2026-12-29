package xyz.t3500000.tether.calls

/**
 * Whether a call is still alive. LiveKit notices when the connection breaks, and gets it back. But as long as it's busy with
 * that, until everything goes out again, it takes no notice if it breaks once more. The call seemed to go on then, and nobody
 * heard anybody any more. The time is in milliseconds.
 */
internal class Pulse(start: Long) {
    private var heard = 0L

    /** When something last came from the server, and when everything last went out. */
    private var came = start
    private var went = start

    /** Nothing has come for a moment. */
    var quiet = false
        private set

    /** It's no use to wait any longer. */
    var gone = false
        private set

    /**
     * LiveKit says that it's [connected], this much has been [heard] from the server so far, if that's known, and [everything]
     * that should go out does.
     */
    fun look(connected: Boolean, heard: Long?, everything: Boolean, now: Long) {
        // It gets less when WebRTC forgets a way that has stopped working, and begins anew with each connection.
        if (!connected || heard != null && heard > this.heard) came = now
        if (!connected || everything) went = now
        heard?.let { this.heard = it }
        quiet = now - came >= QUIET_AFTER
        gone = now - minOf(came, went) >= GONE_AFTER
    }

    private companion object {
        /** The server answers twice a second. */
        const val QUIET_AFTER = 3_000L

        /** LiveKit needs half as long to notice it itself. And on a slow connection it takes a while until everything goes out. */
        const val GONE_AFTER = 10_000L
    }
}
