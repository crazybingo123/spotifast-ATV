use std::ffi::c_void;
use std::sync::OnceLock;

use jni::objects::{Global, JClass, JObject, JString};
use jni::sys::{JNI_VERSION_1_6, jint, jobject};
use jni::{Env, JavaVM};

static APP_CONTEXT: OnceLock<Global<JObject<'static>>> = OnceLock::new();
static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();

struct NoopAndroidSealer;

impl spotifast::credentials::AndroidSealer for NoopAndroidSealer {
    fn seal(&self, secret: &[u8], _context: &[u8]) -> Result<Vec<u8>, spotifast::credentials::Error> {
        Ok(secret.to_vec())
    }

    fn open(&self, sealed: &[u8], _context: &[u8]) -> Result<Vec<u8>, spotifast::credentials::Error> {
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

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeInitAndroid(
    mut env: Env,
    _class: JClass,
    app_context: JObject,
) -> jint {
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

    if let Err(err) = rustls_platform_verifier::android::init_with_env(&mut env, app_context) {
        log::error!("rustls-platform-verifier init failed: {err}");
        return -1;
    }

    ensure_rustls_provider();
    spotifast::credentials::register_android_sealer(Box::new(NoopAndroidSealer));

    log::info!(
        "SpotifastATV native bridge initialized (version {})",
        crate::core_version()
    );
    0
}

fn to_jstring(env: &mut Env, s: &str) -> jobject {
    env.new_string(s)
        .map(JString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeCoreVersion(
    mut env: Env,
    _class: JClass,
) -> jobject {
    to_jstring(&mut env, crate::core_version())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeProbeHttpsTls(
    mut env: Env,
    _class: JClass,
) -> jobject {
    let msg = match crate::probe_https_tls() {
        Ok(ok) => format!("PASS: {ok}"),
        Err(err) => format!("FAIL: {err}"),
    };
    to_jstring(&mut env, &msg)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeProbeLanAndMdns(
    mut env: Env,
    _class: JClass,
) -> jobject {
    let msg = match crate::probe_lan_and_mdns() {
        Ok(ok) => format!("PASS: {ok}"),
        Err(err) => format!("FAIL: {err}"),
    };
    to_jstring(&mut env, &msg)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeProbeAudioOutput(
    mut env: Env,
    _class: JClass,
) -> jobject {
    let msg = match crate::probe_audio_output() {
        Ok(ok) => format!("PASS: {ok}"),
        Err(err) => format!("FAIL: {err}"),
    };
    to_jstring(&mut env, &msg)
}
