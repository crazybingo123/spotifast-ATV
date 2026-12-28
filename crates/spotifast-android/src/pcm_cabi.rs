//! Zero-allocation C-ABI and JNI fast-path for Spotifast's lock-free
//! post-EQ, pre-volume, pre-normalisation `AudioTap`.

use std::sync::{Arc, OnceLock};

use spotifast::vis::{AudioTap, LAG};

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
        let dst = unsafe {
            std::slice::from_raw_parts_mut(out_interleaved.add(written * 2), got * 2)
        };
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
