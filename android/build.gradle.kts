// Versions were NOT build-tested here; AGP 8.7 needs Gradle 8.9+ (the wrapper is set to 8.9).
plugins {
    id("com.android.application") version "8.7.3" apply false
    id("org.jetbrains.kotlin.android") version "2.0.21" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.0.21" apply false
    id("com.android.library") version "8.7.3" apply false
}

// Read by blackbox/Bcore/build.gradle through rootProject.ext
extra["compileSdkVersion"] = 35
extra["targetSdkVersion"] = 28
extra["minSdk"] = 26
