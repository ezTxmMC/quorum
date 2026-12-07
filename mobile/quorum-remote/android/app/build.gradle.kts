plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "dev.quorum.remote"
    compileSdk = 35
    buildToolsVersion = "35.0.0"

    defaultConfig {
        applicationId = "dev.quorum.remote"
        minSdk = 26
        targetSdk = 35
        versionCode = System.getenv("QUORUM_VERSION_CODE")?.toIntOrNull()?.coerceAtLeast(1) ?: 1
        versionName = System.getenv("QUORUM_VERSION_NAME")?.takeIf { it.isNotBlank() } ?: "1.0.0"

        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    val keystorePath = System.getenv("QUORUM_KEYSTORE_PATH")
    val keystorePassword = System.getenv("QUORUM_KEYSTORE_PASSWORD")
    val keyAliasName = System.getenv("QUORUM_KEY_ALIAS")
    val keyPasswordValue = System.getenv("QUORUM_KEY_PASSWORD")
    val hasReleaseKeystore = !keystorePath.isNullOrBlank()
        && !keystorePassword.isNullOrBlank()
        && !keyAliasName.isNullOrBlank()
        && !keyPasswordValue.isNullOrBlank()

    signingConfigs {
        if (hasReleaseKeystore) {
            create("release") {
                storeFile = file(keystorePath!!)
                storePassword = keystorePassword
                keyAlias = keyAliasName
                keyPassword = keyPasswordValue
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Sign with custom release keystore when provided, otherwise debug keystore so CI APKs remain directly installable.
            signingConfig = if (hasReleaseKeystore) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}
