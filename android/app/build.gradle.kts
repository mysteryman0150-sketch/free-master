plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "dev.freemaster"
    compileSdk = 35

    defaultConfig {
        applicationId = "dev.freemaster.app"
        minSdk = 26
        // The engine only works for apps that target API 28 (it relies on the older, looser rules).
        targetSdk = 28
        versionCode = 1
        versionName = "0.1.0"
        // Only ship the ABIs the Rust core is built for (see ../build-android.sh).
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a") }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }
    kotlinOptions { jvmTarget = "21" }
    buildFeatures { compose = true }
    packaging {
        // The engine loads its native libraries from extracted files.
        jniLibs { useLegacyPackaging = true }
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2024.09.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation("androidx.core:core-ktx:1.13.1")
    implementation(project(":Bcore"))
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.6")
    // JNA calls the Rust C ABI directly, so no hand-written JNI glue is needed.
    implementation("net.java.dev.jna:jna:5.14.0@aar")
}
