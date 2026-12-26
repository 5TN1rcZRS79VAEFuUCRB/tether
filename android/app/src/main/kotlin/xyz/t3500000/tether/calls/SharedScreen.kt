package xyz.t3500000.tether.calls

import android.content.Context
import android.graphics.Point
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.view.Display
import io.livekit.android.room.Room
import io.livekit.android.room.participant.VideoTrackPublishDefaults
import io.livekit.android.room.track.CustomVideoPreset
import io.livekit.android.room.track.LocalVideoTrack
import io.livekit.android.room.track.LocalVideoTrackOptions
import io.livekit.android.room.track.Track
import io.livekit.android.room.track.VideoCaptureParameter
import io.livekit.android.room.track.VideoEncoding
import kotlin.math.max
import kotlin.math.min

/**
 * This phone's screen, as it goes out to a call.
 *
 * LiveKit alone sends it in full size only and with little to spare: as soon as
 * anything moves, it's blocky and jerky for everyone. This way it goes out half
 * as big, too, which is enough for a window on a computer; and as long as nobody
 * wants more, the phone doesn't make the full one at all.
 *
 * And LiveKit only finds out that the display has turned when the phone moves.
 * When a game turns it while the phone lies on a table, the picture would be a
 * small one between black bars.
 */
class SharedScreen(context: Context, private val room: Room) : DisplayManager.DisplayListener, AutoCloseable {
    private val displays = context.getSystemService(DisplayManager::class.java)
    private var display = displaySize()

    init {
        val full = sizeOf(display)
        // Two bits a second for each pixel.
        val most = 2 * full.width * full.height
        room.screenShareTrackCaptureDefaults = LocalVideoTrackOptions(isScreencast = true, captureParams = full)
        room.screenShareTrackPublishDefaults = VideoTrackPublishDefaults(
            videoEncoding = VideoEncoding(most, full.maxFps),
            simulcastLayers = listOf(
                CustomVideoPreset(
                    VideoCaptureParameter(full.width / 2, full.height / 2, full.maxFps),
                    VideoEncoding(most * 2 / 5, full.maxFps),
                ),
            ),
        )
        displays.registerDisplayListener(this, Handler(Looper.getMainLooper()))
    }

    /** It was turned or unfolded. */
    override fun onDisplayChanged(displayId: Int) {
        val now = displaySize()
        if (now == display) return
        display = now
        val track = room.localParticipant.getTrackPublication(Track.Source.SCREEN_SHARE)?.track as? LocalVideoTrack ?: return
        val size = sizeOf(now)
        track.options = track.options.copy(captureParams = size)
        val (width, height) = if (now.x > now.y) size.width to size.height else size.height to size.width
        // Unless it's over already.
        runCatching { track.capturer.changeCaptureFormat(width, height, size.maxFps) }
    }

    override fun onDisplayAdded(displayId: Int) = Unit

    override fun onDisplayRemoved(displayId: Int) = Unit

    override fun close() = displays.unregisterDisplayListener(this)

    /** As it's held now. */
    private fun displaySize() = Point().also {
        @Suppress("DEPRECATION") // What came after it only tells a window.
        displays.getDisplay(Display.DEFAULT_DISPLAY).getRealSize(it)
    }

    /**
     * What's captured of a display: all of it, with 1080 pixels at most on the
     * shorter side. LiveKit wants the longer one first, however it's held.
     */
    private fun sizeOf(display: Point): VideoCaptureParameter {
        val (longer, shorter) = max(display.x, display.y) to min(display.x, display.y)
        val height = min(shorter, 1080)
        return VideoCaptureParameter(longer * height / shorter / 4 * 4, height / 4 * 4, 30)
    }
}
