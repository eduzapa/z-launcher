plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.parcelize")
}

android {
    namespace = "com.eduzapa.zlauncher"
    compileSdk = 35
    ndkVersion = "27.3.13750724"

    defaultConfig {
        applicationId = "com.eduzapa.zlauncher"
        minSdk = 30
        targetSdk = 34
        versionCode = 2
        versionName = "0.2.0-alpha"
    }

    buildFeatures {
        aidl = true
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            signingConfig = signingConfigs.getByName("debug")
        }
        debug {
            isDebuggable = true
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

val cargoBin = "${System.getProperty("user.home")}/.cargo/bin"
val cargoExecutable = "$cargoBin/cargo"

val buildRustLibs = tasks.register<Exec>("buildRustLibs") {
    workingDir = rootProject.file("rust")
    inputs.dir(rootProject.file("rust/src"))
    inputs.file(rootProject.file("rust/Cargo.toml"))
    outputs.dir(layout.projectDirectory.dir("src/main/jniLibs"))
    doFirst {
        val ndkDir = android.ndkDirectory.absolutePath
        environment("ANDROID_NDK_HOME", ndkDir)
        environment("PATH", "$cargoBin:${System.getenv("PATH")}")
    }
    commandLine(
        cargoExecutable,
        "ndk",
        "-t", "armeabi-v7a",
        "-t", "arm64-v8a",
        "--platform", "30",
        "-o", layout.projectDirectory.dir("src/main/jniLibs").asFile.absolutePath,
        "build",
        "--release",
    )
}

tasks.named("preBuild").configure {
    dependsOn(buildRustLibs)
}

dependencies {
    implementation("androidx.media3:media3-exoplayer:1.6.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.7.3")
    implementation("androidx.annotation:annotation:1.9.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
}
