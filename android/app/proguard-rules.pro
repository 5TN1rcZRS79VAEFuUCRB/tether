# The Rust core's Kotlin bindings reach native code through JNA, which finds
# classes, fields and callbacks by name.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class xyz.t3500000.tether.core.** { *; }
-dontwarn java.awt.**

# WebRTC calls into these from native code.
-keep class livekit.org.webrtc.** { *; }

# CallKeys moves this device's encryptors to the current key slot.
-keepclassmembers class io.livekit.android.e2ee.E2EEManager {
    private java.util.Map frameCryptors;
}
