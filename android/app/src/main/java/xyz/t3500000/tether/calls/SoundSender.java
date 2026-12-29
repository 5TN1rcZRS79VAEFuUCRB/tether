package xyz.t3500000.tether.calls;

import android.util.Log;
import io.livekit.android.room.track.LocalAudioTrack;
import io.livekit.android.webrtc.peerconnection.RTCThreadUtilsKt;
import kotlin.Unit;
import livekit.org.webrtc.RtpParameters;
import livekit.org.webrtc.RtpSender;

/** What sends a sound of one's own. LiveKit keeps it from Kotlin, but not from Java. */
final class SoundSender {
    private SoundSender() {
    }

    /**
     * It gets so many bits a second from now on. WebRTC may take a while to take notice, so it's told on the thread that
     * LiveKit has for that, where the sender can't be gone in the middle of it either.
     */
    static void resize(LocalAudioTrack track, int bits) {
        RTCThreadUtilsKt.executeOnRTCThread(track.getRtcThreadToken(), () -> {
            try {
                RtpSender sender = track.getSender$livekit_android_sdk_release();
                if (sender == null) return Unit.INSTANCE;
                RtpParameters parameters = sender.getParameters();
                for (RtpParameters.Encoding encoding : parameters.encodings) encoding.maxBitrateBps = bits;
                if (!sender.setParameters(parameters)) Log.w("Tether", "WebRTC doesn't take " + bits + " bit/s for the own sound");
            } catch (RuntimeException error) {
                Log.w("Tether", "couldn't give the own sound " + bits + " bit/s", error);
            }
            return Unit.INSTANCE;
        });
    }
}
