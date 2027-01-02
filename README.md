<p align="center">
  <img src="app/src/main/res/drawable-xxxhdpi/banner.png" alt="Z-Launcher banner" width="640" />
</p>

# Z-Launcher

Ultra-light Apple TV (**tvOS 27 Liquid Glass**) launcher for **Android TV / Google TV**, built with a native **Rust + OpenGL ES 3.0** rendering engine and a minimal Kotlin shell — with zero Jetpack Compose, Material, or AppCompat overhead.

## Highlights

- **tvOS 27 Liquid Glass UI**: Continuous unified vertical Home + App Grid sheet (Dock glides smoothly from bottom to top while Grid rows scroll seamlessly underneath), luminous 4-pass Dual-Kawase frosted glass with subtle edge refraction, hairline specular rims, compact top-right clock pill, and soft cubic shadows.
- **4K HDR Aerial Views**: Full-bleed live video wallpapers from [Aerial Views](https://github.com/theothernt/AerialViews) via Media3 ExoPlayer (`SurfaceView`), with smooth crossfade veil between videos and automatic pause when covered by the Grid.
- **Ultra-fast & lightweight**: Locked **~60 FPS** (`avg ~16.7 ms`) on a **TCL C6** (`ARM Mali-G52`, 32-bit `armeabi-v7a`), dual-ABI universal APK (`armeabi-v7a` + `arm64-v8a`) at **~3.2 MB**, compatible with 64-bit boxes like **Xiaomi TV Box S (3rd Gen)**. Automatically requests the display's maximum supported refresh rate (`60 / 120 / 144 Hz`).
- **Full daily-driver controls**:
  - **Control Center** (`Up` from Dock or `Menu`): next Aerial, rotation interval (`5 / 15 / 30 min / Manual`), focus style (`tvOS 27 Glass / Brillo de color / Sin brillo`), UI sounds, Hidden Apps, Default Launcher shortcut, TV Settings, and live Hz indicator.
  - **Long-press `OK` Context Menu**: Add/Remove from Dock, Move, Hide/Unhide, App Info, and Uninstall — with a smooth spring scale-pop animation.
  - **Live Move Mode**: Reorder Dock and Grid tiles with live swaps (`OK` to save, `Back` to cancel).
  - **Google TV Home Button Support (no ADB required)**: Lightweight `HomeAccessibilityService` intercepts stock Google TV / Android TV launchers (`launcherx`, `setupwraith`, `mitv.tvhome`, etc.) without reading screen content.

## Screenshots

| Home (Liquid Glass Dock + Clock Pill) | App Grid (Unified Dock on Top) | Control Center |
|---|---|---|
| ![Home](docs/tvos27-home.png) | ![Grid](docs/tvos27-grid-row1.png) | ![Control Center](docs/tvos27-control-center.png) |

<p align="center">
  <img src="docs/brand-icon-preview.png" alt="Z-Launcher icon" width="96" />
</p>

## Installation

1. Download the universal APK from the [Releases](https://github.com/eduzapa/z-launcher/releases) page and install it on your TV / box using a file manager or ADB.
2. *(Optional, for live video wallpapers)* Install [Aerial Views](https://github.com/theothernt/AerialViews).
3. *(To make the remote's Home button open Z-Launcher on Google TV / Android TV)* Open **Z-Launcher** → press **Up** to open **Control Center** → use **Launcher por defecto** first. If the TV still opens the stock Home screen, use **Accesibilidad (Home)** and enable **Z-Launcher (Botón Home)** in Accessibility. Accessibility is optional when Z-Launcher is already the active system Home launcher.

### Sideloading on Android 13 / 14+ Google TV (e.g., Xiaomi TV Box S 3rd Gen)

Installing a local APK via a file manager, LocalSend, or browser triggers two Google protections on Android 13/14+:

1. **Google Play Protect**: Play Protect may warn about or block sideloaded APKs outside the Play Store (especially apps declaring an Accessibility Service and self-update install permission). Tap **Install anyway**, temporarily disable Play Protect during installation, or install via ADB.
2. **Restricted Settings (`ACCESS_RESTRICTED_SETTINGS`)**: Android marks local-file APKs (`PACKAGE_SOURCE_LOCAL_FILE`) as restricted, and many Google TV `TvSettings` builds silently bounce the Accessibility toggle back off without showing an **Allow restricted settings** option in App Info.

To avoid or fix Restricted Settings:

1. **Recommended**: Install over ADB instead of from a local file:
   ```bash
   adb install z-launcher-v<version>-universal.apk
   ```
2. **If already installed from a local file**: Unlock the app op via ADB:
   ```bash
   adb shell appops set com.eduzapa.zlauncher ACCESS_RESTRICTED_SETTINGS allow
   ```

The first release signed with the distribution key is `0.3.0-alpha`. If you installed `0.2.0-alpha` or an earlier debug-signed build, uninstall it before installing the distribution-signed APK. This one-time reinstall clears local settings. Later GitHub releases signed with the distribution key can be installed from the launcher's Control Center.

## Architecture

- **`rust/`**: Self-contained OpenGL ES 3.0 engine (`gl.rs`, `shaders.rs`, `renderer.rs`, `text.rs`, `math.rs`, `engine.rs`, `lib.rs`). Unidirectional JNI (Kotlin → Rust), premultiplied RGBA shaders, `fontdue` glyph atlas with startup prewarm, damped spring physics, and 4-pass Dual-Kawase blur FBOs.
- **`app/`**: Minimal Android shell (`MainActivity.kt`, `NativeBridge.kt`, `AppCatalog.kt`, `AerialVideoController.kt`, `HomeAccessibilityService.kt`, `StatePrefs.kt`, `SoundEngine.kt`) with only 3 Gradle dependencies: `media3-exoplayer:1.6.1`, `kotlinx-coroutines-android:1.7.3`, and `annotation:1.9.1`.
- **`docs/tcl-c6-profile.md`**: Hardware and display profiling notes for the reference TCL C6 (`MT9689`, `Mali-G52`, Android 14).

## Build from Source

Requirements: JDK 17, Android SDK (`platform 35`, `build-tools 35.0.0`, `NDK 27.3.13750724`), Rust toolchain with `aarch64-linux-android` & `armv7-linux-androideabi`, and `cargo-ndk`.

```bash
source scripts/env.sh
./gradlew :app:assembleRelease
```

The universal dual-ABI APK is generated under `app/build/outputs/apk/release/`. Without signing credentials the release build produces `app-release-unsigned.apk`.

### Sign a GitHub release

Gradle loads distribution signing credentials from `~/.config/z-launcher/signing/keystore.properties`. To use another location, pass `-PzLauncherSigningProperties=/path/to/keystore.properties`. The file needs `storeFile` (an absolute path or a path relative to the properties file), `keyAlias`, and `storePassword`. Gradle uses a PKCS#12 keystore and defaults `keyPassword` to `storePassword`.

Keep the keystore and credentials outside the repository and back them up securely. Sign every GitHub release with the same key. Verify the signed `app-release.apk` with `apksigner verify --print-certs` before uploading it as `z-launcher-v<version>-universal.apk`. Android requires a compatible signature to install an update over an existing copy.

## License & Credits

- Typography: **Inter** (see [INTER_LICENSE.txt](INTER_LICENSE.txt)).
- Inspired by Apple tvOS 27 Liquid Glass and [MonLauncher](https://github.com/eduzapa/MonLauncher).
