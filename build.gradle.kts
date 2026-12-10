plugins {
    alias(libs.plugins.androidApplication) apply false
    alias(libs.plugins.androidMultiplatformLibrary) apply false
    alias(libs.plugins.kotlinMultiplatform) apply false
    alias(libs.plugins.kotlinJvm) apply false
    alias(libs.plugins.kotlinSerialization) apply false
    alias(libs.plugins.composeMultiplatform) apply false
    alias(libs.plugins.composeCompiler) apply false
}

// One version for every artifact. Same format the CI workflows and build-deb.sh accept.
val netspotVersion = providers.gradleProperty("netspot.versionName").get()
require(Regex("""\d+\.\d{1,3}\.\d{1,3}""").matches(netspotVersion)) {
    "netspot.versionName must look like 1.2.3 (got '$netspotVersion')"
}
