//! Zero-allocation C-ABI and JNI fast-path for Spotifast's lock-free
//! post-EQ, pre-volume, pre-normalisation `AudioTap`.

use std::sync::{Arc, OnceLock};

use spotifast::vis::{AudioTap, LAG, SCOPE_SAMPLES};

static ACTIVE_TAP: OnceLock<Arc<AudioTap>> = OnceLock::new();

/// Returns the process-wide `AudioTap` shared between playback (or Demo Mode
/// synth), the MilkDrop GLES render thread, and spectrum/oscilloscope sampling.
pub fn active_tap() -> &'static Arc<AudioTap> {
    ACTIVE_TAP.get_or_init(AudioTap::new)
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
    LAG as u32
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

/// Samples normalized spectrum bars (`0.0..=1.0`) and oscilloscope waveform
/// samples (`-1.0..=1.0`) from the active `AudioTap` using zero-allocation
/// mono windowing. Returns `true` if non-silent signal was sampled.
pub fn sample_visualizer(out_bars: &mut [f32], out_scope: &mut [f32]) -> bool {
    let tap = active_tap();
    let mut mono = [0.0f32; SCOPE_SAMPLES];
    tap.sample_mono_into(LAG, &mut mono);

    // Copy/downsample oscilloscope waveform.
    if !out_scope.is_empty() {
        let n = out_scope.len();
        for (i, dst) in out_scope.iter_mut().enumerate() {
            let src_idx = (i * (SCOPE_SAMPLES - 1)) / n.max(1);
            *dst = mono[src_idx].clamp(-1.0, 1.0);
        }
    }

    // Compute smooth per-band energy bars across log-like frequency windows.
    let mut peak = 0.0f32;
    if !out_bars.is_empty() {
        let bands = out_bars.len();
        for (b, dst) in out_bars.iter_mut().enumerate() {
            let start = (b * SCOPE_SAMPLES) / bands;
            let end = (((b + 1) * SCOPE_SAMPLES) / bands).max(start + 1);
            let mut sum_sq = 0.0f32;
            let mut max_abs = 0.0f32;
            for &s in &mono[start..end.min(SCOPE_SAMPLES)] {
                let a = s.abs();
                sum_sq += s * s;
                if a > max_abs {
                    max_abs = a;
                }
            }
            let rms = (sum_sq / (end - start).max(1) as f32).sqrt();
            // Blend RMS and peak for lively Winamp-like responsiveness.
            let val = (rms * 1.45 + max_abs * 0.35).clamp(0.0, 1.0);
            *dst = val;
            if val > peak {
                peak = val;
            }
        }
    }

    peak > 0.002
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
