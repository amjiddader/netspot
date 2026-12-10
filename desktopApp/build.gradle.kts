plugins {
    alias(libs.plugins.kotlinJvm)
    alias(libs.plugins.kotlinSerialization)
    alias(libs.plugins.composeMultiplatform)
    alias(libs.plugins.composeCompiler)
}

dependencies {
    implementation(project(":shared"))
    implementation(compose.desktop.currentOs)
    implementation(libs.kotlinx.coroutines.swing)
    implementation(libs.kotlinx.serialization.json)
}

compose.desktop {
    application {
        mainClass = "com.wansaw.netapp.desktop.MainKt"
        jvmArgs += "-Dnetspot.version=${providers.gradleProperty("netspot.versionName").get()}"
        nativeDistributions {
            packageName = "netspot"
            packageVersion = providers.gradleProperty("netspot.versionName").get()
            description = "Share and use internet over Wi-Fi without any proxy setup"
            vendor = "Wansaw"
            linux { iconFile.set(rootProject.file("packaging/linux/netspot.png")) }
            // Only the app image is used on Windows (createDistributable). The installer is built by Inno Setup.
            windows { iconFile.set(rootProject.file("packaging/windows/netspot.ico")); menuGroup = "NetSpot" }
        }
    }
}
