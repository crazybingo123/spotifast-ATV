use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::{Global, JClass, JObject, JString};
use jni::sys::{JNI_VERSION_1_6, jboolean, jint, jobject};
use jni::{Env, EnvUnowned, JavaVM};

static APP_CONTEXT: OnceLock<Global<JObject<'static>>> = OnceLock::new();
static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();

struct NoopAndroidSealer;

impl spotifast::credentials::AndroidSealer for NoopAndroidSealer {
    fn seal(
        &self,
        secret: &[u8],
        _context: &[u8],
    ) -> Result<Vec<u8>, spotifast::credentials::Error> {
        Ok(secret.to_vec())
    }

    fn open(
        &self,
        sealed: &[u8],
        _context: &[u8],
    ) -> Result<Vec<u8>, spotifast::credentials::Error> {
        Ok(sealed.to_vec())
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn JNI_OnLoad(vm: JavaVM, _reserved: *mut c_void) -> jint {
    let _ = JAVA_VM.set(vm);
    JNI_VERSION_1_6
}

fn ensure_rustls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn to_jstring(env: &mut Env, s: &str) -> jobject {
    env.new_string(s)
        .map(JString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

fn read_jstring(env: &mut Env, s: &JString) -> Option<String> {
    s.try_to_string(env).ok()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeInitAndroid(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    app_context: JObject,
) -> jint {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        android_logger::init_once(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Info)
                .with_tag("SpotifastATV"),
        );

        if let Ok(vm) = env.get_java_vm() {
            let vm_ptr = vm.get_raw().cast::<c_void>();
            let _ = JAVA_VM.set(vm);

            if let Ok(global_ctx) = env.new_global_ref(&app_context) {
                let ctx_ptr = global_ctx.as_raw().cast::<c_void>();
                if APP_CONTEXT.set(global_ctx).is_ok() {
                    unsafe {
                        ndk_context::initialize_android_context(vm_ptr, ctx_ptr);
                    }
                }
            }
        }

        if let Err(err) = rustls_platform_verifier::android::init_with_env(env, app_context) {
            log::error!("rustls-platform-verifier init failed: {err}");
            return Ok(-1);
        }

        ensure_rustls_provider();
        spotifast::credentials::register_android_sealer(Box::new(NoopAndroidSealer));

        log::info!(
            "SpotifastATV native bridge initialized (version {})",
            crate::core_version()
        );
        Ok(0)
    });

    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeCoreVersion(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| Ok::<jobject, jni::errors::Error>(to_jstring(env, crate::core_version())))
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeProbeHttpsTls(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let msg = match crate::probe_https_tls() {
                Ok(ok) => format!("PASS: {ok}"),
                Err(err) => format!("FAIL: {err}"),
            };
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &msg))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeProbeLanAndMdns(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let msg = match crate::probe_lan_and_mdns() {
                Ok(ok) => format!("PASS: {ok}"),
                Err(err) => format!("FAIL: {err}"),
            };
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &msg))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeProbeAudioOutput(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let msg = match crate::probe_audio_output() {
                Ok(ok) => format!("PASS: {ok}"),
                Err(err) => format!("FAIL: {err}"),
            };
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &msg))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

// --- Offline Demo Mode JNI ---

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeStartDemo(
    _unowned_env: EnvUnowned,
    _class: JClass,
    with_audio: jboolean,
) {
    crate::demo_mode::start(with_audio);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeStopDemo(
    _unowned_env: EnvUnowned,
    _class: JClass,
) {
    crate::demo_mode::stop();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeToggleDemoPlay(
    _unowned_env: EnvUnowned,
    _class: JClass,
) -> jboolean {
    crate::demo_mode::toggle_play()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeSetDemoMuted(
    _unowned_env: EnvUnowned,
    _class: JClass,
    muted: jboolean,
) {
    crate::demo_mode::set_muted(muted);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeNextDemoTrack(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let json = serde_json::to_string(&crate::demo_mode::next_track()).unwrap_or_default();
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativePrevDemoTrack(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let json = serde_json::to_string(&crate::demo_mode::prev_track()).unwrap_or_default();
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeGetDemoSnapshot(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let json =
                serde_json::to_string(&crate::demo_mode::current_snapshot()).unwrap_or_default();
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

// --- MilkDrop Presets JNI ---

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeListPresets(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    folder: JString,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let path = read_jstring(env, &folder)
                .map(PathBuf::from)
                .unwrap_or_default();
            let items: Vec<String> = crate::presets::list_installed_presets(&path)
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            let json = serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativePresetPacksJson(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let json = serde_json::to_string(&crate::presets::pack_descriptions())
                .unwrap_or_else(|_| "[]".to_string());
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeDownloadPresetPack(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    pack_index: jint,
    folder: JString,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let path = read_jstring(env, &folder)
                .map(PathBuf::from)
                .unwrap_or_default();
            let result = if pack_index < 0 {
                Err("invalid pack index".to_string())
            } else {
                crate::presets::download_pack(pack_index as usize, &path)
            };
            let json = match result {
                Ok(count) => serde_json::json!({ "ok": true, "count": count }),
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            };
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json.to_string()))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}
