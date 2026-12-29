use std::ffi::c_void;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use jni::objects::{Global, JClass, JObject, JString};
use jni::sys::{JNI_VERSION_1_6, jboolean, jint, jobject};
use jni::{Env, EnvUnowned, JavaVM};

use crate::companion::{CompanionCallbacks, CompanionHandle, start_companion};
use crate::keystore_sealer::KeystoreSealer;
use crate::tv_settings::TvSettings;

static APP_CONTEXT: OnceLock<Global<JObject<'static>>> = OnceLock::new();
static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();
static COMPANION: OnceLock<Mutex<Option<CompanionHandle>>> = OnceLock::new();
static AUTH_URL_WAITER: OnceLock<Mutex<Option<std::sync::mpsc::Sender<String>>>> = OnceLock::new();

fn companion_slot() -> &'static Mutex<Option<CompanionHandle>> {
    COMPANION.get_or_init(|| Mutex::new(None))
}

fn auth_waiter_slot() -> &'static Mutex<Option<std::sync::mpsc::Sender<String>>> {
    AUTH_URL_WAITER.get_or_init(|| Mutex::new(None))
}

fn summarize_redirect_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let (prefix, query) = trimmed.split_once('?').unwrap_or((trimmed, ""));
    let has_code = query.split('&').any(|p| p.starts_with("code="));
    let has_state = query.split('&').any(|p| p.starts_with("state="));
    let has_error = query.split('&').any(|p| p.starts_with("error="));
    let base = prefix.split('#').next().unwrap_or(prefix);
    format!("{base} (has_code={has_code}, has_state={has_state}, has_error={has_error})")
}

fn start_web_signin_and_wait_url(client_id: &str) -> Result<String, String> {
    let trimmed = client_id.trim();
    if !spotifast::auth::looks_like_client_id(trimmed) {
        log::warn!("start_web_signin rejected: invalid Client ID format (len={})", trimmed.len());
        return Err("Enter a valid 32-character hexadecimal Spotify Client ID.".to_string());
    }
    log::info!("start_web_signin: dispatching StartWebSignIn (client_id_len={})", trimmed.len());
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    *auth_waiter_slot().lock().unwrap_or_else(|p| p.into_inner()) = Some(tx);
    crate::actor::dispatch(crate::actor::ActorCommand::StartWebSignIn {
        client_id: trimmed.to_string(),
    })?;
    match rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(url) => {
            log::info!("start_web_signin: received auth URL ({} bytes)", url.len());
            Ok(url)
        }
        Err(err) => {
            log::warn!("start_web_signin: timed out waiting for auth URL: {err}");
            let _ = auth_waiter_slot()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            Err("timed out waiting for Spotify Web API authorization URL".to_string())
        }
    }
}

fn start_playback_signin_and_wait_url() -> Result<String, String> {
    log::info!("start_playback_signin: dispatching StartPlaybackSignIn");
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    *auth_waiter_slot().lock().unwrap_or_else(|p| p.into_inner()) = Some(tx);
    crate::actor::dispatch(crate::actor::ActorCommand::StartPlaybackSignIn)?;
    match rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(url) => {
            log::info!("start_playback_signin: received auth URL ({} bytes)", url.len());
            Ok(url)
        }
        Err(err) => {
            log::warn!("start_playback_signin: timed out waiting for playback auth URL: {err}");
            let _ = auth_waiter_slot()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            Err("timed out waiting for Spotify playback authorization URL".to_string())
        }
    }
}

struct BridgeCompanionCallbacks;

impl CompanionCallbacks for BridgeCompanionCallbacks {
    fn on_start_web_signin(&self, client_id: &str) -> Result<String, String> {
        start_web_signin_and_wait_url(client_id)
    }

    fn on_start_playback_signin(&self) -> Result<String, String> {
        start_playback_signin_and_wait_url()
    }

    fn on_submit_redirect(&self, url: &str) -> Result<(), String> {
        let trimmed = url.trim();
        if !trimmed.starts_with("http://127.0.0.1:") && !trimmed.starts_with("/login?") {
            log::warn!("on_submit_redirect rejected: unexpected URL prefix");
            return Err("Paste the full http://127.0.0.1:... redirect URL from Spotify.".into());
        }
        log::info!(
            "on_submit_redirect: forwarding {}",
            summarize_redirect_url(trimmed)
        );
        crate::actor::dispatch(crate::actor::ActorCommand::SubmitRedirect {
            url: trimmed.to_string(),
        })
    }

    fn on_theme_uploaded(&self, name: &str) -> Result<(), String> {
        log::info!("Custom theme uploaded via LAN companion: {name}");
        let _ = crate::actor::dispatch(crate::actor::ActorCommand::RefreshThemes);
        Ok(())
    }

    fn on_presets_uploaded(&self, count: usize) -> Result<(), String> {
        log::info!("MilkDrop presets uploaded via LAN companion: {count}");
        Ok(())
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

struct TeeLogger {
    inner: android_logger::AndroidLogger,
}

impl log::Log for TeeLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        self.inner.enabled(metadata)
            || crate::log_buffer::should_capture(metadata.level(), metadata.target())
    }

    fn log(&self, record: &log::Record) {
        if self.inner.enabled(record.metadata()) {
            self.inner.log(record);
        }
        let msg = format!("{}", record.args());
        crate::log_buffer::record(record.level(), record.target(), &msg);
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

static LOGGER_INIT: OnceLock<()> = OnceLock::new();

fn init_logging() {
    LOGGER_INIT.get_or_init(|| {
        let inner = android_logger::AndroidLogger::new(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Debug)
                .with_tag("SpotifastATV"),
        );
        let logger = TeeLogger { inner };
        let _ = log::set_boxed_logger(Box::new(logger));
        log::set_max_level(log::LevelFilter::Debug);
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeInitAndroid(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    app_context: JObject,
    sealer: JObject,
) -> jint {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        init_logging();

        let vm_opt = env.get_java_vm().ok();
        if let Some(vm) = vm_opt {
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

            if !sealer.is_null()
                && let Ok(global_sealer) = env.new_global_ref(&sealer)
                && let Ok(vm_for_sealer) = env.get_java_vm()
            {
                let _ = spotifast::credentials::register_android_sealer(Box::new(
                    KeystoreSealer::new(vm_for_sealer, global_sealer),
                ));
            }
        }

        if let Err(err) = rustls_platform_verifier::android::init_with_env(env, app_context) {
            log::error!("rustls-platform-verifier init failed: {err}");
            return Ok(-1);
        }

        ensure_rustls_provider();
        spotifast::backend::set_android_auth_url_sink(|url, playback| {
            let waiter_present = {
                let waiter = auth_waiter_slot()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .take();
                if let Some(tx) = waiter {
                    let sent = tx.send(url.clone()).is_ok();
                    log::info!(
                        "android_auth_url_sink: playback={playback}, waiter_sent={sent}, url_len={}",
                        url.len()
                    );
                    true
                } else {
                    log::info!(
                        "android_auth_url_sink: playback={playback}, no waiter present, url_len={}",
                        url.len()
                    );
                    false
                }
            };
            let _ = waiter_present;
            if let Some(handle) = companion_slot()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
            {
                handle.set_auth_url(url, playback);
            }
        });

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

// --- TV Settings JNI ---

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeLoadTvSettings(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    files_dir: JString,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let dir = read_jstring(env, &files_dir)
                .map(PathBuf::from)
                .unwrap_or_default();
            let settings = TvSettings::load(&dir);
            let json = serde_json::to_string(&settings).unwrap_or_else(|_| "{}".to_string());
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeSaveTvSettings(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    files_dir: JString,
    json: JString,
) -> jboolean {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jboolean> {
            let Some(dir_str) = read_jstring(env, &files_dir) else {
                return Ok(false);
            };
            let Some(raw) = read_jstring(env, &json) else {
                return Ok(false);
            };
            let Ok(settings) = serde_json::from_str::<TvSettings>(&raw) else {
                return Ok(false);
            };
            Ok(settings.save(&PathBuf::from(dir_str)).is_ok())
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

// --- LAN Phone Companion JNI ---

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeStartCompanion(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    lan_ip: JString,
    files_dir: JString,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let ip_str = read_jstring(env, &lan_ip).unwrap_or_default();
            let dir = read_jstring(env, &files_dir)
                .map(PathBuf::from)
                .unwrap_or_default();

            let Ok(ip) = ip_str.parse::<IpAddr>() else {
                let err = serde_json::json!({ "ok": false, "error": "invalid LAN IP" });
                return Ok::<jobject, jni::errors::Error>(to_jstring(env, &err.to_string()));
            };

            if let Some(prev) = companion_slot()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take()
            {
                prev.stop();
            }

            let result = start_companion(
                ip,
                dir.join("themes"),
                dir.join("milkdrop"),
                Arc::new(BridgeCompanionCallbacks),
            );
            let json = match result {
                Ok(handle) => {
                    let info = handle.info.clone();
                    *companion_slot().lock().unwrap_or_else(|p| p.into_inner()) = Some(handle);
                    serde_json::json!({ "ok": true, "info": info })
                }
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            };
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json.to_string()))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeStopCompanion(
    _unowned_env: EnvUnowned,
    _class: JClass,
) {
    if let Some(handle) = companion_slot()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
    {
        handle.stop();
    }
}

// --- Direct Same-Device OAuth Sign-In JNI ---

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeStartWebSignIn(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    client_id: JString,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let id = read_jstring(env, &client_id).unwrap_or_default();
            let json = match start_web_signin_and_wait_url(&id) {
                Ok(url) => serde_json::json!({ "ok": true, "url": url }),
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            };
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json.to_string()))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeStartPlaybackSignIn(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let json = match start_playback_signin_and_wait_url() {
                Ok(url) => serde_json::json!({ "ok": true, "url": url }),
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            };
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json.to_string()))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

// --- Diagnostic Log Export JNI ---

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeExportLogs(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let text = crate::log_buffer::export_text();
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &text))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeClearLogs(
    _unowned_env: EnvUnowned,
    _class: JClass,
) {
    crate::log_buffer::clear();
    log::info!("Diagnostic log buffer cleared by user");
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeLogEvent(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    tag: JString,
    message: JString,
) {
    let _ = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let t = read_jstring(env, &tag).unwrap_or_else(|| "UI".to_string());
        let m = read_jstring(env, &message).unwrap_or_default();
        log::info!("[UI:{t}] {m}");
        crate::log_buffer::append_external(&t, &m);
        Ok(())
    });
}

// --- Headless TV App Actor JNI ---

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeStartActor(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    files_dir: JString,
    cache_dir: JString,
) {
    let _ = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let files = read_jstring(env, &files_dir)
            .map(PathBuf::from)
            .unwrap_or_default();
        let cache = read_jstring(env, &cache_dir)
            .map(PathBuf::from)
            .unwrap_or_default();
        crate::actor::ensure_started(files, cache);
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeGetSnapshotJson(
    mut unowned_env: EnvUnowned,
    _class: JClass,
) -> jobject {
    unowned_env
        .with_env(|env| {
            let json = crate::actor::snapshot_json();
            Ok::<jobject, jni::errors::Error>(to_jstring(env, &json))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeDispatchCommand(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    command: JString,
    arg: JString,
) -> jboolean {
    use crate::actor::{ActorCommand, dispatch};
    unowned_env
        .with_env(|env| -> jni::errors::Result<jboolean> {
            let Some(cmd_name) = read_jstring(env, &command) else {
                return Ok(false);
            };
            let arg_val = read_jstring(env, &arg).unwrap_or_default();
            let cmd = match cmd_name.as_str() {
                "play" => ActorCommand::Play,
                "pause" => ActorCommand::Pause,
                "play_pause" => ActorCommand::PlayPause,
                "next" => ActorCommand::Next,
                "previous" => ActorCommand::Previous,
                "seek_ms" => match arg_val.parse::<u32>() {
                    Ok(ms) => ActorCommand::SeekMs(ms),
                    Err(_) => return Ok(false),
                },
                "set_volume" => match arg_val.parse::<u8>() {
                    Ok(v) => ActorCommand::SetVolume(v),
                    Err(_) => return Ok(false),
                },
                "toggle_shuffle" => ActorCommand::ToggleShuffle,
                "cycle_repeat" => ActorCommand::CycleRepeat,
                "play_uri" => ActorCommand::PlayUri(arg_val),
                "search" => ActorCommand::Search(arg_val),
                "select_device" => ActorCommand::SelectDevice(arg_val),
                "submit_redirect" => ActorCommand::SubmitRedirect { url: arg_val },
                "sign_out" => ActorCommand::SignOut,
                "refresh_data" => ActorCommand::RefreshData,
                "demo_mode" => ActorCommand::SetDemoMode(arg_val == "true"),
                "set_palette" => ActorCommand::SetPalette(arg_val),
                "refresh_themes" => ActorCommand::RefreshThemes,
                "set_audio_offset_ms" => {
                    let Ok(ms) = arg_val.parse::<i32>() else {
                        return Ok(false);
                    };
                    crate::pcm_cabi::set_audio_offset_ms(ms);
                    return Ok(true);
                }
                "eq_preset" => ActorCommand::SetEqPreset(arg_val),
                "eq_toggle" => ActorCommand::ToggleEq,
                "eq_reset" => ActorCommand::ResetEq,
                "eq_band" => {
                    let Some((idx_s, db_s)) = arg_val.split_once(':') else {
                        return Ok(false);
                    };
                    let (Ok(band), Ok(db)) = (idx_s.parse::<usize>(), db_s.parse::<f32>()) else {
                        return Ok(false);
                    };
                    ActorCommand::SetEqBand { band, db }
                }
                _ => return Ok(false),
            };
            Ok(dispatch(cmd).is_ok())
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_rocks_spotifast_atv_NativeBridge_nativeSampleVisualizer(
    mut unowned_env: EnvUnowned,
    _class: JClass,
    out_bars: jni::objects::JFloatArray,
    out_scope: jni::objects::JFloatArray,
) -> jboolean {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jboolean> {
            let mut bars = [0.0f32; 32];
            let mut scope = [0.0f32; 128];
            let bar_len = env.get_array_length(&out_bars).unwrap_or(0).clamp(0, 32) as usize;
            let scope_len = env.get_array_length(&out_scope).unwrap_or(0).clamp(0, 128) as usize;
            let active =
                crate::pcm_cabi::sample_visualizer(&mut bars[..bar_len], &mut scope[..scope_len]);
            if bar_len > 0 {
                let _ = env.set_float_array_region(&out_bars, 0, &bars[..bar_len]);
            }
            if scope_len > 0 {
                let _ = env.set_float_array_region(&out_scope, 0, &scope[..scope_len]);
            }
            Ok(active)
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}
