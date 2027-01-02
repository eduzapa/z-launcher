mod engine;
mod gl;
mod math;
mod onboarding;
mod renderer;
mod shaders;
mod text;

use std::os::raw::c_void;

use jni::objects::{JByteArray, JClass, JFloatArray, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jfloat, jint, jlong, jobjectArray, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use log::{info, LevelFilter};

use crate::engine::Engine;

unsafe fn engine_ref<'a>(handle: jlong) -> Option<&'a Engine> {
    if handle == 0 {
        None
    } else {
        Some(&*(handle as *const Engine))
    }
}

fn read_string_array(env: &mut JNIEnv, arr: &JObjectArray) -> Vec<String> {
    let len = env.get_array_length(arr).unwrap_or(0);
    let mut out = Vec::with_capacity(len.max(0) as usize);
    for i in 0..len {
        if let Ok(obj) = env.get_object_array_element(arr, i) {
            let jstr = JString::from(obj);
            if let Ok(s) = env.get_string(&jstr) {
                out.push(s.into());
            } else {
                out.push(String::new());
            };
        }
    }
    out
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeCreate(
    _env: JNIEnv,
    _cls: JClass,
) -> jlong {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("ZLauncher")
            .with_max_level(LevelFilter::Info),
    );
    info!("Creating Z-Launcher Rust engine");
    Box::into_raw(Box::new(Engine::new())) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeDestroy(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    if handle != 0 {
        unsafe {
            let _ = Box::from_raw(handle as *mut Engine);
        }
        info!("Destroyed Z-Launcher Rust engine");
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetFonts(
    env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    medium: JByteArray,
    semibold: JByteArray,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return;
    };
    let (Ok(med), Ok(semi)) = (
        env.convert_byte_array(medium),
        env.convert_byte_array(semibold),
    ) else {
        log::error!("nativeSetFonts failed to read byte arrays");
        return;
    };
    engine.set_fonts(&med, &semi);
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetPrefs(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    glow_mode: jint,
    sounds_enabled: jboolean,
    aerial_interval_min: jint,
    screensaver_delay_sec: jint,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.set_prefs(
            glow_mode,
            sounds_enabled == JNI_TRUE,
            aerial_interval_min,
            screensaver_delay_sec,
        );
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetAerialInstalled(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    installed: jboolean,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.set_aerial_installed(installed == JNI_TRUE);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetOnboardingActive(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    active: jboolean,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.set_onboarding_active(active == JNI_TRUE);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetDeviceStatus(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    is_system_default: jboolean,
    accessibility_state: jint,
    display_hz: jint,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.set_device_status(
            is_system_default == JNI_TRUE,
            accessibility_state,
            display_hz,
        );
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetAppVersion(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    version_name: JString,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return;
    };
    let version: String = env.get_string(&version_name).map(Into::into).unwrap_or_default();
    engine.set_app_version(version);
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetUpdateStatus(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    state: jint,
    version_name: JString,
    subtitle: JString,
    progress: jfloat,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return;
    };
    let version: String = env.get_string(&version_name).map(Into::into).unwrap_or_default();
    let sub: String = env.get_string(&subtitle).map(Into::into).unwrap_or_default();
    engine.set_update_status(state, version, sub, progress);
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeGetAerialIntervalMin(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jint {
    unsafe { engine_ref(handle) }
        .map(|e| e.get_aerial_interval_min())
        .unwrap_or(5)
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeGetScreensaverDelaySec(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jint {
    unsafe { engine_ref(handle) }
        .map(|e| e.get_screensaver_delay_sec())
        .unwrap_or(30)
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeGetFocusPan(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jfloat {
    unsafe { engine_ref(handle) }
        .map(|e| e.get_focus_pan())
        .unwrap_or(0.0)
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeIsVideoActive(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jboolean {
    unsafe { engine_ref(handle) }
        .map(|e| if e.is_video_active() { JNI_TRUE } else { JNI_FALSE })
        .unwrap_or(JNI_TRUE)
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeExportState(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jobjectArray {
    let parts = unsafe { engine_ref(handle) }
        .map(|e| e.export_state())
        .unwrap_or_default();
    let Ok(str_cls) = env.find_class("java/lang/String") else {
        return std::ptr::null_mut();
    };
    let Ok(empty) = env.new_string("") else {
        return std::ptr::null_mut();
    };
    let Ok(arr) = env.new_object_array(3, str_cls, empty) else {
        return std::ptr::null_mut();
    };
    for (i, part) in parts.iter().enumerate() {
        if let Ok(jstr) = env.new_string(part) {
            let _ = env.set_object_array_element(&arr, i as i32, jstr);
        }
    }
    arr.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSurfaceCreated(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jboolean {
    let ok = unsafe { engine_ref(handle) }
        .map(|e| e.surface_created())
        .unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeIsLegacyGpu(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jboolean {
    let legacy = unsafe { engine_ref(handle) }
        .map(|e| e.is_legacy_gpu())
        .unwrap_or(false);
    if legacy { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeGetMaxTextureSize(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jint {
    unsafe { engine_ref(handle) }
        .map(|e| e.max_texture_size())
        .unwrap_or(2048)
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSupportsHardwareBufferBackdrop(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jboolean {
    let ok = unsafe { engine_ref(handle) }
        .map(|e| e.supports_hardware_buffer_backdrop())
        .unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeNeedsBackdropSample(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jboolean {
    let needed = unsafe { engine_ref(handle) }
        .map(|e| e.needs_backdrop_sample())
        .unwrap_or(false);
    if needed { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeHardwareBufferBackdrop(
    env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    buffer: JObject,
    crop_left: jint,
    crop_top: jint,
    crop_right: jint,
    crop_bottom: jint,
    buf_w: jint,
    buf_h: jint,
    now_ns: jlong,
    force_immediate: jboolean,
) -> jboolean {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return JNI_FALSE;
    };
    let ok = engine.hardware_buffer_backdrop(
        env.get_raw() as *mut c_void,
        buffer.as_raw() as *mut c_void,
        crop_left,
        crop_top,
        crop_right,
        crop_bottom,
        buf_w,
        buf_h,
        now_ns.max(0) as u64,
        force_immediate == JNI_TRUE,
    );
    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSurfaceChanged(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    width: jint,
    height: jint,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.surface_changed(width.max(1) as u32, height.max(1) as u32);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeRenderFrame(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    now_nanos: jlong,
) -> jboolean {
    let keep_going = unsafe { engine_ref(handle) }
        .map(|e| e.render_frame(now_nanos.max(0) as u64))
        .unwrap_or(false);
    if keep_going { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetApps(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    dock_packages: JObjectArray,
    dock_labels: JObjectArray,
    grid_packages: JObjectArray,
    grid_labels: JObjectArray,
    hidden_packages: JObjectArray,
    hidden_labels: JObjectArray,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return;
    };
    let dp = read_string_array(&mut env, &dock_packages);
    let dl = read_string_array(&mut env, &dock_labels);
    let gp = read_string_array(&mut env, &grid_packages);
    let gl = read_string_array(&mut env, &grid_labels);
    let hp = read_string_array(&mut env, &hidden_packages);
    let hl = read_string_array(&mut env, &hidden_labels);
    engine.set_apps(dp, dl, gp, gl, hp, hl);
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSubmitTileImage(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    package_name: JString,
    rgba: JByteArray,
    width: jint,
    height: jint,
    fill: jboolean,
    accent_argb: jint,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return;
    };
    let Ok(pkg) = env.get_string(&package_name) else {
        return;
    };
    let Ok(bytes) = env.convert_byte_array(rgba) else {
        return;
    };
    engine.submit_tile_image(
        pkg.into(),
        bytes,
        width.max(1) as u32,
        height.max(1) as u32,
        fill == JNI_TRUE,
        accent_argb,
    );
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetWallpaperMode(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    source_mode: jint,
    status_text: JString,
    static_pack_count: jint,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return;
    };
    let status: String = env.get_string(&status_text).map(Into::into).unwrap_or_default();
    engine.set_wallpaper_mode(source_mode, status, static_pack_count.max(1));
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSubmitStaticWallpaper(
    env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    rgba: JByteArray,
    width: jint,
    height: jint,
    crossfade: jboolean,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return;
    };
    if let Ok(bytes) = env.convert_byte_array(rgba) {
        engine.submit_static_wallpaper(
            bytes,
            width.max(1) as u32,
            height.max(1) as u32,
            crossfade == JNI_TRUE,
        );
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetVideoRenderMode(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    mode: jint,
    supported: jboolean,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.set_video_render_mode(mode, supported == JNI_TRUE);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetExternalVideoRendering(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    rendering: jboolean,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.set_external_video_rendering(rendering == JNI_TRUE);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeVideoFrame(
    env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    texture: jint,
    matrix: JFloatArray,
    now_ns: jlong,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else { return };
    let mut transform = [0.0; 16];
    if env.get_float_array_region(&matrix, 0, &mut transform).is_ok() {
        engine.video_frame(texture as u32, transform, now_ns as u64);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeSetClockText(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    time_text: JString,
    am_pm_text: JString,
    date_text: JString,
) {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return;
    };
    let t: String = env.get_string(&time_text).map(Into::into).unwrap_or_default();
    let a: String = env.get_string(&am_pm_text).map(Into::into).unwrap_or_default();
    let d: String = env.get_string(&date_text).map(Into::into).unwrap_or_default();
    engine.set_clock_text(t, a, d);
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeOnKeyEvent(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    key_code: jint,
    action: jint,
    repeat_count: jint,
    is_long_press: jboolean,
) -> jint {
    unsafe { engine_ref(handle) }
        .map(|e| e.on_key_event(key_code, action, repeat_count, is_long_press == JNI_TRUE))
        .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeTakePendingLaunch(
    env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jstring {
    let Some(engine) = (unsafe { engine_ref(handle) }) else {
        return std::ptr::null_mut();
    };
    let Some(pkg) = engine.take_pending_launch() else {
        return std::ptr::null_mut();
    };
    env.new_string(pkg)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeOnHomePressed(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.on_home_pressed();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeOnResume(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.on_resume();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_eduzapa_zlauncher_NativeBridge_nativeTrimMemory(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    if let Some(engine) = unsafe { engine_ref(handle) } {
        engine.trim_memory();
    }
}
