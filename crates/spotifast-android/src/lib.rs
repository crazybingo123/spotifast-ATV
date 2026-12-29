//! Android TV native bridge for Spotifast.
//!
//! Milestone 0 + 1a + 1b provide:
//! - Early Android runtime initialization (`android_logger`, `ndk-context`,
//!   `rustls-platform-verifier`, `rustls` ring provider, hardware TEE
//!   `AndroidKeystoreSealer`).
//! - Lock-free zero-alloc C-ABI stereo PCM drain (`pcm_cabi`) for `milkdrop_jni.cpp`.
//! - Offline runtime TV Demo Mode (`demo_mode`) with synthetic beat/arpeggio audio.
//! - MilkDrop preset pack discovery and download (`presets`).
//! - Android-TV-only settings persistence (`tv_settings`).
//! - Hardened LAN Phone Companion HTTP server (`companion`, port 8990).
//! - Smoke probes callable from Kotlin for HTTPS TLS, AAudio output, and mDNS/LAN discovery.

pub mod actor;
#[cfg(target_os = "android")]
mod android_init;
pub mod companion;
pub mod demo_mode;
#[cfg(target_os = "android")]
mod keystore_sealer;
pub mod log_buffer;
pub mod pcm_cabi;
pub mod presets;
pub mod tv_settings;

/// Returns the Spotifast core version string.
pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Runs an HTTPS TLS smoke test against Spotify's public endpoint using
/// `reqwest` + `rustls-platform-verifier` (on Android).
pub fn probe_https_tls() -> Result<String, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio runtime: {e}"))?;

    rt.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| format!("reqwest client: {e}"))?;
        let resp = client
            .get("https://api.spotify.com/")
            .send()
            .await
            .map_err(|e| format!("request failed: {e}"))?;
        Ok(format!("HTTP {} (TLS verified)", resp.status().as_u16()))
    })
}

/// Lists non-loopback local network interface addresses and probes `mdns-sd` daemon startup.
pub fn probe_lan_and_mdns() -> Result<String, String> {
    let addrs: Vec<String> = if_addrs::get_if_addrs()
        .map_err(|e| format!("if_addrs: {e}"))?
        .into_iter()
        .filter(|iface| !iface.is_loopback())
        .map(|iface| format!("{}={}", iface.name, iface.ip()))
        .collect();

    let daemon = mdns_sd::ServiceDaemon::new().map_err(|e| format!("mdns-sd init: {e}"))?;
    let _ = daemon.shutdown();

    Ok(format!(
        "mDNS OK; interfaces: {}",
        if addrs.is_empty() {
            "none".to_string()
        } else {
            addrs.join(", ")
        }
    ))
}

/// Opens a short AAudio probe check via `fastframe-audio`'s `cpal` host.
pub fn probe_audio_output() -> Result<String, String> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let frames = Arc::new(AtomicUsize::new(0));
    let frames_cb = Arc::clone(&frames);

    struct SineProbe {
        phase: f32,
        sample_rate: u32,
        channels: u16,
        frames: Arc<AtomicUsize>,
    }

    impl fastframe_audio::Render for SineProbe {
        fn configure(&mut self, sample_rate: u32, channels: u16) {
            self.sample_rate = sample_rate.max(1);
            self.channels = channels.max(1);
        }

        fn render(&mut self, out: &mut [f32]) {
            let sr = self.sample_rate.max(1) as f32;
            let ch = self.channels.max(1) as usize;
            let count = out.len() / ch;
            for i in 0..count {
                let sample = (self.phase * std::f32::consts::TAU).sin() * 0.02;
                self.phase = (self.phase + 440.0 / sr).fract();
                for c in 0..ch {
                    out[i * ch + c] = sample;
                }
            }
            self.frames.fetch_add(count, Ordering::Relaxed);
        }
    }

    let output = fastframe_audio::Output::open(
        fastframe_audio::OutputOptions::default(),
        SineProbe {
            phase: 0.0,
            sample_rate: 48_000,
            channels: 2,
            frames: frames_cb,
        },
    )
    .map_err(|e| format!("audio open failed: {e}"))?;

    std::thread::sleep(std::time::Duration::from_millis(250));
    drop(output);

    let rendered = frames.load(Ordering::Relaxed);
    Ok(format!("AAudio OK ({rendered} frames rendered)"))
}
