# TCL C6 Hardware & Software Profile

Captured via ADB (`192.168.1.33:5555`, read-only) on `2026-12-30`.

## Identity & OS

| Property | Value |
|---|---|
| Brand / Manufacturer | `TCL` |
| Model (`ro.product.model`) | `Smart TV Pro` |
| Device / Product | `G08` / `G08_4K_GB` |
| Board / Hardware | `merak` / `mt5896` |
| SoC | `Mediatek` `MT9689` |
| Android Version / SDK | `14` (API `34`) |
| Build Fingerprint | `TCL/G08_4K_GB/G08:14/UTT2.250416.001/AU02:user/release-keys` |
| Kernel | `Linux 5.15.180-android14-11 #1 SMP PREEMPT` (`armv8l`) |
| CPU Cores (`nproc`) | `4` |
| Userspace ABIs (`ro.product.cpu.abilist`) | `armeabi-v7a,armeabi` (**32-bit only**) |
| `ro.product.cpu.abilist64` | *(empty)* |
| `ro.config.low_ram` | *(empty — `android.hardware.ram.normal`)* |

> **Implication for `z-launcher`**: Must ship `armeabi-v7a` for the TCL C6 and `arm64-v8a` for 64-bit devices like the Xiaomi TV Box S (3rd Gen).

## Memory

| Metric | Value |
|---|---|
| `MemTotal` | `2,451,284 kB` (~2.34 GiB usable) |
| `MemFree` (at capture) | `163,032 kB` (~159 MiB) |
| `MemAvailable` (at capture) | `455,076 kB` (~444 MiB) |
| `Cached` | `514,868 kB` (~503 MiB) |
| `Inactive(anon)` | `573,904 kB` (~560 MiB) |

Baseline of `mon.launcher.aerial` (`0.4.0-beta.1`, `versionCode=6`, while in background behind `dreamx` screensaver):

| Metric | Value |
|---|---|
| `TOTAL PSS` | `49,058 KB` (~47.9 MiB) |
| `TOTAL RSS` | `129,740 KB` (~126.7 MiB) |
| `TOTAL SWAP PSS` | `3,544 KB` |
| `Native Heap` (PSS / RSS) | `15,026 KB` / `15,720 KB` |
| `Dalvik Heap` (PSS / RSS) | `6,181 KB` / `6,672 KB` |
| `Code` (PSS / RSS) | `11,828 KB` / `88,848 KB` |
| `Graphics` | `0 KB` (launcher not actively rendering; GPU/DMA-BUF excluded from PSS) |

## Display & Graphics

| Property | Value |
|---|---|
| Physical Size | `3840x2160` @ `60.000004 Hz` |
| Logical / Override Size (`wm size`) | `1920x1080` |
| Physical Density | `320` (base display reports `640` at 4K) |
| HDR Capabilities | `supportedHdrTypes=[1, 2, 3, 4]` (Dolby Vision, HDR10, HLG, HDR10+) |
| Display Color Mode | `ColorMode::NATIVE (0)` (`DisplayColorSetting: Managed`) |
| `ro.opengles.version` | `196610` (OpenGL ES 3.2) |
| GPU / GLES Renderer | `ARM, Mali-G52, OpenGL ES 3.2 v1.r44p1-01eac0.179200695d2e75bb7b5413075447c7ed` |
| OpenGL ES Features | `android.hardware.opengles.aep`, `deqp.level=132580097` |
| Vulkan Features | `vulkan.version=4206592` (1.3), `vulkan.level=1`, `vulkan.compute`, `deqp.level=132580097` |
| `NUM_FRAMEBUFFER_SURFACE_BUFFERS` | `3` |

> **Implication for `z-launcher`**: The UI layer runs at `1920x1080` override over a `3840x2160` display panel, while `SurfaceView` can present 4K HDR/Dolby Vision video directly on the hardware composer layer. GLES 3.0/3.2 on Mali-G52 is fully supported.

## Hardware Video Decoders (MediaTek C2)

- **AV1**: `c2.mtk.av1.decoder`, `c2.mtk.av1.decoder.secure`
- **H.264 / AVC**: `c2.mtk.avc.decoder`, `c2.mtk.avc.decoder.secure`
- **HEVC / H.265**: `c2.mtk.hevc.decoder`, `c2.mtk.hevc.decoder.secure`
- **VP9**: `c2.mtk.vp9.decoder`, `c2.mtk.vp9.decoder.secure`
- **Dolby Vision**: `c2.mtk.dvav1.10.decoder`, `c2.mtk.dvav1.10.decoder.secure`

## Relevant Installed Packages

| Package | Version / Notes |
|---|---|
| `mon.launcher.aerial` | `0.4.0-beta.1` (`versionCode=6`, minSdk 30, targetSdk 34) |
| `mon.launcher` | Upstream MonLauncher also installed |
| `com.neilturner.aerialviews` | `1.9.1` (`versionCode=159`, exposes `.services.projectivy.WallpaperProviderService`) |
| `tv.projectivy.plugin.wallpaperprovider.overflight` | Installed wallpaper provider plugin |
| `com.google.android.apps.tv.launcherx` | Stock Google TV launcher |
| `com.google.android.apps.tv.dreamx` | Google TV screensaver (was foreground `DreamActivity` at capture) |
| Icon packs | None matching `*iconpack*` found |
