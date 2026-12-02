plugins {
    id("com.android.application") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.0.21"
}
android {
    namespace = "sh.aerofile"
    compileSdk = 35
    ndkVersion = "29.0.14206865"
    defaultConfig {
        applicationId = "sh.aerofile"
        minSdk = 34
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        manifestPlaceholders["appLabel"] = "AeroFile"
    }
    buildTypes {
        create("pilot") {
            initWith(getByName("release"))
            applicationIdSuffix = ".pilot"
            manifestPlaceholders["appLabel"] = "AeroFile Pilot"
            matchingFallbacks += "release"
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}
dependencies {
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    // ZXing's capture activity uses AndroidX Core, which its POM does not declare.
    implementation("androidx.core:core:1.16.0")
}
