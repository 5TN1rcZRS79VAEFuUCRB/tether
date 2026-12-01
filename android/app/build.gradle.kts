import org.gradle.api.tasks.Exec

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val ndk = "28.2.13676358"
val repo = rootDir.parentFile
val jniOut = layout.buildDirectory.dir("generated/jniLibs")
val bindingsOut = layout.buildDirectory.dir("generated/uniffi")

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
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    buildFeatures { compose = true }

    sourceSets["main"].jniLibs.directories.add(jniOut.get().asFile.path)
    sourceSets["main"].kotlin.directories.add(bindingsOut.get().asFile.path)
}

// The Rust core: build it for the phone's CPUs, then write its Kotlin bindings.
val buildCore by tasks.registering(Exec::class) {
    workingDir = repo
    val ndkDirectory = androidComponents.sdkComponents.ndkDirectory
    doFirst { environment("ANDROID_NDK_HOME", ndkDirectory.get().asFile.path) }
    commandLine(
        "cargo", "ndk", "-t", "arm64-v8a", "-t", "x86_64", "--platform", "26",
        "-o", jniOut.get().asFile.path, "build", "-p", "tether-ffi", "--release",
    )
}

val coreBindings by tasks.registering(Exec::class) {
    dependsOn(buildCore)
    workingDir = repo
    commandLine(
        "cargo", "run", "-q", "-p", "tether-ffi", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", "$repo/target/x86_64-linux-android/release/libtether_ffi.so",
        "--language", "kotlin", "--no-format", "--out-dir", bindingsOut.get().asFile.path,
    )
}

tasks.named("preBuild") { dependsOn(coreBindings) }

dependencies {
    val compose = platform("androidx.compose:compose-bom:2026.11.01")
    implementation(compose)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.core:core-ktx:1.18.0")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-process:2.11.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("io.livekit:livekit-android:2.31.0")
    // UniFFI's Kotlin calls into the Rust library through JNA.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
}
