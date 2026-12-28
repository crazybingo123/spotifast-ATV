//! Zero-allocation C-ABI and JNI fast-path for Spotifast's lock-free
//! post-EQ, pre-volume, pre-normalisation `AudioTap`.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use spotifast::vis::{Analyser, AudioTap, BARS, FFT_SAMPLES, LAG, SCOPE_SAMPLES};

static ACTIVE_TAP: OnceLock<Arc<AudioTap>> = OnceLock::new();
static ANALYSER: OnceLock<Mutex<Analyser>> = OnceLock::new();
static AUDIO_OFFSET_MS: AtomicI32 = AtomicI32::new(0);

/// Binds the process-wide `AudioTap` before playback starts so the MilkDrop
/// GLES render thread and spectrum/oscilloscope visualizers share the exact
/// tap owned by Spotifast's headless `App` / playback engine.
pub fn set_active_tap(tap: Arc<AudioTap>) {
    let _ = ACTIVE_TAP.set(tap);
}

/// Returns the process-wide `AudioTap` shared between playback (or Demo Mode
/// synth), the MilkDrop GLES render thread, and spectrum/oscilloscope sampling.
pub fn active_tap() -> &'static Arc<AudioTap> {
    ACTIVE_TAP.get_or_init(AudioTap::new)
}

/// Updates the user fine-tuning audio-sync offset in milliseconds (`-300..=300`).
pub fn set_audio_offset_ms(offset_ms: i32) {
    AUDIO_OFFSET_MS.store(offset_ms.clamp(-300, 300), Ordering::Relaxed);
}

fn effective_lag_frames() -> usize {
    let offset_ms = AUDIO_OFFSET_MS.load(Ordering::Relaxed);
    let offset_frames = (offset_ms as i64 * 44_100) / 1000;
    (LAG as i64 + offset_frames).max(0) as usize
}

/// Returns the newest monotonic frame index currently in the stereo ring.
/// Called when the MilkDrop `SurfaceView` resumes so stale buffered audio is
/// skipped cleanly.
#[unsafe(no_mangle)]
pub extern "C" fn spotifast_tap_latest_cursor() -> u64 {
    active_tap().latest_stereo_cursor()
}

/// Returns the default visualizer lag in frames (44.1 kHz baseline).
#[unsafe(no_mangle)]
pub extern "C" fn spotifast_tap_default_lag_frames() -> u32 {
    effective_lag_frames() as u32
}

/// Drains up to `max_frames` interleaved stereo `f32` frames (`L, R, L, R...`)
/// ending at least `lag_frames` behind the newest written frame into
/// `out_interleaved`.
///
/// Zero heap allocations and lock-free — safe to call every frame from the GL
/// render thread. Returns the number of stereo frames written.
///
/// # Safety
/// - `cursor` must be a valid, uniquely accessed pointer to a `u64`.
/// - `out_interleaved` must be valid for writes of `max_frames * 2` `f32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spotifast_tap_drain_stereo(
    cursor: *mut u64,
    lag_frames: u32,
    out_interleaved: *mut f32,
    max_frames: u32,
) -> u32 {
    if cursor.is_null() || out_interleaved.is_null() || max_frames == 0 {
        return 0;
    }
    let tap = active_tap();
    let mut scratch = [[0.0f32; 2]; 256];
    let mut cur = unsafe { *cursor };
    let mut written = 0usize;
    let total_max = max_frames as usize;

    while written < total_max {
        let want = (total_max - written).min(scratch.len());
        let got = tap.drain_stereo_into(&mut cur, lag_frames as usize, &mut scratch[..want]);
        if got == 0 {
            break;
        }
        let dst =
            unsafe { std::slice::from_raw_parts_mut(out_interleaved.add(written * 2), got * 2) };
        for (i, frame) in scratch[..got].iter().enumerate() {
            dst[i * 2] = frame[0];
            dst[i * 2 + 1] = frame[1];
        }
        written += got;
        if got < want {
            break;
        }
    }

    unsafe {
        *cursor = cur;
    }
    written as u32
}

/// Samples normalized Winamp-style 512-point FFT spectrum bars (`0.0..=1.0`)
/// and oscilloscope waveform samples (`-1.0..=1.0`) from the active `AudioTap`.
/// Returns `true` if non-silent signal or active bars are present.
pub fn sample_visualizer(out_bars: &mut [f32], out_scope: &mut [f32]) -> bool {
    let tap = active_tap();
    let lag = effective_lag_frames();
    let mut mono = [0.0f32; SCOPE_SAMPLES];
    tap.sample_mono_into(lag, &mut mono);

    let mut active = false;

    // Copy/downsample oscilloscope waveform.
    if !out_scope.is_empty() {
        let n = out_scope.len();
        for (i, dst) in out_scope.iter_mut().enumerate() {
            let src_idx = (i * (SCOPE_SAMPLES - 1)) / n.max(1);
            let sample = mono[src_idx].clamp(-1.0, 1.0);
            if sample.abs() > 0.002 {
                active = true;
            }
            *dst = sample;
        }
    }

    // Run Spotifast's real Winamp 512-point FFT spectrum analyser.
    if !out_bars.is_empty() {
        let fft_start = SCOPE_SAMPLES.saturating_sub(FFT_SAMPLES);
        let bars = {
            let analyser = ANALYSER.get_or_init(|| Mutex::new(Analyser::default()));
            let mut guard = analyser.lock().unwrap_or_else(|p| p.into_inner());
            guard.step(&mono[fft_start..], Instant::now())
        };
        let out_len = out_bars.len();
        for (i, dst) in out_bars.iter_mut().enumerate() {
            let src = (i * BARS) / out_len.max(1);
            let norm = (bars[src.min(BARS - 1)].height as f32 / 15.0).clamp(0.0, 1.0);
            if norm > 0.002 {
                active = true;
            }
            *dst = norm;
        }
    }

    active
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_visualizer_fills_bars_and_scope() {
        let tap = active_tap();
        let data: Vec<f32> = (0..(LAG + SCOPE_SAMPLES))
            .flat_map(|i| {
                let v = (i as f32 * 0.08).sin() * 0.6;
                [v, v]
            })
            .collect();
        tap.push_stereo_f32(&data);

        let mut bars = [0.0f32; 19];
        let mut scope = [0.0f32; 64];
        let active = sample_visualizer(&mut bars, &mut scope);
        assert!(active);
        assert!(bars.iter().any(|&v| v > 0.05));
        assert!(scope.iter().any(|&v| v.abs() > 0.05));
    }
}
