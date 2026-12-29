import com.android.build.api.instrumentation.AsmClassVisitorFactory
import com.android.build.api.instrumentation.ClassContext
import com.android.build.api.instrumentation.ClassData
import com.android.build.api.instrumentation.InstrumentationParameters
import com.android.build.api.instrumentation.InstrumentationScope
import groovy.json.JsonSlurper
import java.util.Properties
import org.gradle.api.tasks.Exec
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val ndk = "28.2.13676358"
val repo = rootDir.parentFile
val jniOut = layout.buildDirectory.dir("generated/jniLibs")
val bindingsOut = layout.buildDirectory.dir("generated/uniffi")
val lettersOut = layout.buildDirectory.dir("generated/letters")
val forEmulator = providers.gradleProperty("forEmulator").isPresent

// The release key stays outside the repo. Without it, release builds are unsigned.
val signing = Properties().apply {
    val path = providers.gradleProperty("tetherSigning")
        .getOrElse(System.getProperty("user.home") + "/.config/tether-release/signing.properties")
    file(path).takeIf { it.exists() }?.inputStream()?.use(::load)
}

// The Firebase project's settings for push, from the console's
// google-services.json. They identify the project, so they stay out of the
// public repo; without them Tether builds without push. Beside the signing key
// too, so a release from a fresh checkout has them.
val firebase: Map<String, String> = listOf(
    file("google-services.json"),
    file(System.getProperty("user.home") + "/.config/tether-release/google-services.json"),
).firstOrNull { it.exists() }?.let { json ->
    @Suppress("UNCHECKED_CAST")
    val root = JsonSlurper().parse(json) as Map<String, Any?>
    val project = root["project_info"] as Map<String, Any?>
    val client = (root["client"] as List<Map<String, Any?>>).first {
        ((it["client_info"] as Map<String, Any?>)["android_client_info"] as Map<String, Any?>)["package_name"] ==
            "xyz.t3500000.tether"
    }
    mapOf(
        "google_app_id" to (client["client_info"] as Map<String, Any?>)["mobilesdk_app_id"] as String,
        "gcm_defaultSenderId" to project["project_number"] as String,
        "google_api_key" to ((client["api_key"] as List<Map<String, Any?>>).first()["current_key"] as String),
        "project_id" to project["project_id"] as String,
    )
} ?: emptyMap()

android {
    namespace = "xyz.t3500000.tether"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    ndkVersion = ndk

    defaultConfig {
        applicationId = "xyz.t3500000.tether"
        minSdk = 26
        targetSdk = 36
        versionCode = 64
        versionName = "0.3.4"
        // Firebase starts itself from these.
        firebase.forEach { (name, value) -> resValue("string", name, value) }
    }

    signingConfigs {
        if (signing.isNotEmpty()) {
            create("release") {
                storeFile = file(signing.getProperty("storeFile"))
                storePassword = signing.getProperty("storePassword")
                keyAlias = signing.getProperty("keyAlias")
                keyPassword = signing.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release")
        }
    }

    buildFeatures {
        compose = true
        resValues = true
    }

    // One APK per kind of phone CPU, instead of one carrying both.
    splits {
        abi {
            isEnable = true
            reset()
            if (forEmulator) include("x86_64") else include("arm64-v8a", "x86_64")
            isUniversalApk = false
        }
    }

    sourceSets["main"].jniLibs.directories.add(jniOut.get().asFile.path)
    sourceSets["main"].kotlin.directories.add(bindingsOut.get().asFile.path)
    sourceSets["main"].res.directories.add(lettersOut.get().asFile.path)
}

// The Rust core: build it for the phone's CPUs, then write the Kotlin bindings of
// what goes into the APK.
// With -PforEmulator only for the emulator, which takes far less time.
val buildCore by tasks.registering(Exec::class) {
    workingDir = repo
    val ndkDirectory = androidComponents.sdkComponents.ndkDirectory
    doFirst { environment("ANDROID_NDK_HOME", ndkDirectory.get().asFile.path) }
    // Smaller and faster on phones; the desktop builds keep their own settings.
    if (!forEmulator) {
        environment("CARGO_PROFILE_RELEASE_LTO", "fat")
        environment("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1")
    }
    val cpus = if (forEmulator) listOf("-t", "x86_64") else listOf("-t", "arm64-v8a", "-t", "x86_64")
    commandLine(
        listOf("cargo", "ndk") + cpus + listOf(
            "--platform", "26", "-o", jniOut.get().asFile.path, "build", "-p", "tether-ffi", "--release",
        ),
    )
}

val coreBindings by tasks.registering(Exec::class) {
    dependsOn(buildCore)
    workingDir = repo
    commandLine(
        "cargo", "run", "-q", "-p", "tether-ffi", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", jniOut.get().file("x86_64/libtether_ffi.so").asFile.path,
        "--language", "kotlin", "--no-format", "--out-dir", bindingsOut.get().asFile.path,
    )
}

// The letters are the iPhone app's (design/fonts makes them), under names that Android takes.
// Their licence and the signs' come along, for the page that shows them.
val letters by tasks.registering(Copy::class) {
    into(lettersOut)
    from(repo.resolve("ios/Tether/Look/Fonts")) {
        include("*.ttf")
        into("font")
        rename { it.replace("BricolageGrotesque-", "bricolage_").lowercase() }
    }
    from(repo.resolve("ios/Tether/Look/Fonts/OFL.txt")) {
        into("raw")
        rename { "ofl.txt" }
    }
    from(repo.resolve("design/icons/LICENSE-Lucide.txt")) {
        into("raw")
        rename { "license_lucide.txt" }
    }
}

tasks.named("preBuild") { dependsOn(coreBindings, letters) }

// LiveKit sends a video in several sizes and lists them from big to small,
// which WebRTC doesn't expect. In place of turning the list over, it calls
// orderSizes (calls/VideoSizes.kt).
abstract class OrderSizes : AsmClassVisitorFactory<InstrumentationParameters.None> {
    override fun isInstrumentable(classData: ClassData) =
        classData.className == "io.livekit.android.room.participant.LocalParticipant"

    override fun createClassVisitor(classContext: ClassContext, nextClassVisitor: ClassVisitor): ClassVisitor =
        object : ClassVisitor(Opcodes.ASM9, nextClassVisitor) {
            private var replaced = 0

            override fun visitMethod(
                access: Int, name: String, descriptor: String, signature: String?, exceptions: Array<out String>?,
            ): MethodVisitor {
                val method = super.visitMethod(access, name, descriptor, signature, exceptions)
                // Its first parameter says whether it's a shared screen.
                if (name != "computeVideoEncodings" || !descriptor.startsWith("(Z")) return method
                return object : MethodVisitor(Opcodes.ASM9, method) {
                    override fun visitMethodInsn(
                        opcode: Int, owner: String, name: String, descriptor: String, isInterface: Boolean,
                    ) {
                        if (owner != "kotlin/collections/CollectionsKt" || name != "reverse") {
                            return super.visitMethodInsn(opcode, owner, name, descriptor, isInterface)
                        }
                        replaced++
                        super.visitVarInsn(Opcodes.ILOAD, 1)
                        super.visitMethodInsn(
                            opcode, "xyz/t3500000/tether/calls/VideoSizesKt", "orderSizes", "(Ljava/util/List;Z)V", false,
                        )
                    }
                }
            }

            override fun visitEnd() {
                check(replaced == 1) { "LiveKit lists a video's sizes in another way now: look at OrderSizes again" }
                super.visitEnd()
            }
        }
}

// LiveKit tells calls/Arriving.kt of whatever is about to come in, and gets
// what decrypts it from there.
abstract class DecryptEarly : AsmClassVisitorFactory<InstrumentationParameters.None> {
    override fun isInstrumentable(classData: ClassData) =
        classData.className == "io.livekit.android.room.Room" || classData.className == "io.livekit.android.e2ee.E2EEManager"

    override fun createClassVisitor(classContext: ClassContext, nextClassVisitor: ClassVisitor): ClassVisitor =
        object : ClassVisitor(Opcodes.ASM9, nextClassVisitor) {
            private val arriving = "xyz/t3500000/tether/calls/Arriving"
            private var changed = 0

            override fun visitMethod(
                access: Int, name: String, descriptor: String, signature: String?, exceptions: Array<out String>?,
            ): MethodVisitor =
                object : MethodVisitor(Opcodes.ASM9, super.visitMethod(access, name, descriptor, signature, exceptions)) {
                    override fun visitCode() {
                        super.visitCode()
                        if (name != "onAddTrack") return
                        changed++
                        super.visitVarInsn(Opcodes.ALOAD, 0)
                        super.visitVarInsn(Opcodes.ALOAD, 1)
                        super.visitMethodInsn(
                            Opcodes.INVOKESTATIC, arriving, "begins",
                            "(Lio/livekit/android/room/Room;Llivekit/org/webrtc/RtpReceiver;)V", false,
                        )
                    }

                    override fun visitMethodInsn(
                        opcode: Int, owner: String, name: String, descriptor: String, isInterface: Boolean,
                    ) {
                        if (name != "createFrameCryptorForRtpReceiver") {
                            return super.visitMethodInsn(opcode, owner, name, descriptor, isInterface)
                        }
                        changed++
                        super.visitMethodInsn(opcode, arriving, "decryptor", descriptor, false)
                    }
                }

            override fun visitEnd() {
                check(changed == 1) { "LiveKit decrypts what arrives in another way now: look at DecryptEarly again" }
                super.visitEnd()
            }
        }
}

androidComponents.onVariants { variant ->
    variant.instrumentation.transformClassesWith(OrderSizes::class.java, InstrumentationScope.ALL) {}
    variant.instrumentation.transformClassesWith(DecryptEarly::class.java, InstrumentationScope.ALL) {}
}

dependencies {
    val compose = platform("androidx.compose:compose-bom:2026.11.01")
    implementation(compose)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.core:core-ktx:1.18.0")
    implementation("androidx.emoji2:emoji2-emojipicker:1.7.0")
    implementation(platform("com.google.firebase:firebase-bom:35.2.0"))
    implementation("com.google.firebase:firebase-messaging")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-process:2.11.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-play-services:1.11.0")
    implementation("io.livekit:livekit-android:2.31.0")
    // Makes videos small enough to send.
    implementation("androidx.media3:media3-transformer:1.11.2")
    implementation("androidx.media3:media3-effect:1.11.2")
    // UniFFI's Kotlin calls into the Rust library through JNA.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    testImplementation("junit:junit:4.13.2")
}
