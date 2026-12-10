plugins {
    alias(libs.plugins.androidApplication)
    alias(libs.plugins.kotlinSerialization)
    alias(libs.plugins.composeMultiplatform)
    alias(libs.plugins.composeCompiler)
}

// The signing key is public on purpose (open source project). See README.md.
val keystoreFile = file("netspot.jks")
val keystorePassword = "netspot123"

// Builds the Rust engine once per CPU into src/main/jniLibs/<abi>/libnetspot_core.so (git-ignored).
val buildRust = tasks.register("buildRust") {
    val coreDir = rootProject.file("core")
    val libsDir = layout.projectDirectory.dir("src/main/jniLibs")
    inputs.files(fileTree(coreDir) { include("**/*.rs", "**/Cargo.toml", "Cargo.lock"); exclude("target/**") })
    outputs.dir(libsDir)
    doLast {
        val rustTargets = listOf(
            Triple("aarch64-linux-android", "arm64-v8a", "aarch64-linux-android26-clang"),
            Triple("armv7-linux-androideabi", "armeabi-v7a", "armv7a-linux-androideabi26-clang"),
            Triple("x86_64-linux-android", "x86_64", "x86_64-linux-android26-clang"),
        )
        val sdk = System.getenv("ANDROID_HOME") ?: System.getenv("ANDROID_SDK_ROOT") ?: "${System.getProperty("user.home")}/.android/sdk"
        val ndk = File(sdk, "ndk").listFiles()?.maxByOrNull { it.name }
            ?: throw GradleException("Android NDK not found in $sdk/ndk. Install it from Android Studio: SDK Manager > SDK Tools > NDK.")
        val toolchain = File(ndk, "toolchains/llvm/prebuilt/linux-x86_64/bin")
        val cargo = System.getenv("CARGO_HOME")?.let { File(it, "bin/cargo").path } ?: "cargo"
        rustTargets.forEach { (triple, abi, clang) ->
            val env = triple.uppercase().replace('-', '_')
            val result = ProcessBuilder(cargo, "build", "--release", "-p", "netspot-core", "--features", "jni", "--target", triple)
                .directory(coreDir).redirectErrorStream(true)
                .also {
                    it.environment()["CARGO_TARGET_${env}_LINKER"] = File(toolchain, clang).path
                    it.environment()["CC_${triple.replace('-', '_')}"] = File(toolchain, clang).path
                    it.environment()["AR_${triple.replace('-', '_')}"] = File(toolchain, "llvm-ar").path
                }.start()
            val log = result.inputStream.bufferedReader().readText()
            if (result.waitFor() != 0) throw GradleException("cargo build failed for $triple:\n$log")
            val dst = libsDir.dir(abi).asFile.apply { mkdirs() }
            File(coreDir, "target/$triple/release/libnetspot_core.so").copyTo(File(dst, "libnetspot_core.so"), overwrite = true)
        }
    }
}

android {
    namespace = "com.wansaw.netapp"
    compileSdk = libs.versions.compileSdk.get().toInt()
    defaultConfig {
        applicationId = "com.wansaw.netapp"
        minSdk = libs.versions.minSdk.get().toInt()
        targetSdk = libs.versions.targetSdk.get().toInt()
        versionName = providers.gradleProperty("netspot.versionName").get()
        versionCode = versionName!!.split('.').let { (a, b, c) -> a.toInt() * 1_000_000 + b.toInt() * 1_000 + c.toInt() }
        // The engine is built for these three CPUs only.
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }
    signingConfigs {
        create("netspot") {
            storeFile = keystoreFile
            storePassword = keystorePassword
            keyAlias = "netspot"
            keyPassword = keystorePassword
        }
    }
    buildTypes {
        debug { signingConfig = signingConfigs.getByName("netspot") }
        release {
            signingConfig = signingConfigs.getByName("netspot")
            // Not minified in v1: nobody has run the shrunk build on a device yet.
            isMinifyEnabled = false
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    // One universal APK with all three CPUs.
    splits { abi { isEnable = false } }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging { resources.excludes += "/META-INF/{AL2.0,LGPL2.1}" }
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

tasks.matching { it.name.startsWith("merge") && it.name.endsWith("JniLibFolders") }.configureEach { dependsOn(buildRust) }

dependencies {
    implementation(project(":shared"))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.core.ktx)
    implementation(libs.compose.foundation)
    implementation(libs.compose.ui)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.kotlinx.serialization.json)
}
