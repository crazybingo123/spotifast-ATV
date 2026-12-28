//! Offline runtime TV Demo Mode (independent of root `feature = "demo"`).
//!
//! Provides deterministic local tracks and a musical stereo synthesizer that
//! feeds `pcm_cabi::active_tap()` directly (and optionally opens AAudio output
//! when unmuted) so full-screen 60fps MilkDrop can be validated on Shield TV
//! Pro without Spotify credentials or internet access.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::pcm_cabi::active_tap;

pub const DEMO_SAMPLE_RATE: u32 = 44_100;

#[derive(Clone, Debug, Serialize)]
pub struct DemoTrack {
    pub id: &'static str,
    pub title: &'static str,
    pub artist: &'static str,
    pub album: &'static str,
    pub bpm: f32,
    pub root_hz: f32,
    pub duration_ms: u32,
}

pub const DEMO_TRACKS: &[DemoTrack] = &[
    DemoTrack {
        id: "demo-1",
        title: "Phosphor Horizon",
        artist: "Spotifast Demo Synth",
        album: "Shield Sessions",
        bpm: 122.0,
        root_hz: 110.0,
        duration_ms: 214_000,
    },
    DemoTrack {
        id: "demo-2",
        title: "Neon Velocity",
        artist: "Spotifast Demo Synth",
        album: "Shield Sessions",
        bpm: 132.0,
        root_hz: 130.81,
        duration_ms: 198_000,
    },
    DemoTrack {
        id: "demo-3",
        title: "Subwoofer Drift",
        artist: "Spotifast Demo Synth",
        album: "Late Night MilkDrop",
        bpm: 96.0,
        root_hz: 82.41,
        duration_ms: 245_000,
    },
    DemoTrack {
        id: "demo-4",
        title: "Fractal Pulse",
        artist: "Spotifast Demo Synth",
        album: "Late Night MilkDrop",
        bpm: 140.0,
        root_hz: 146.83,
        duration_ms: 186_000,
    },
];

struct DemoState {
    running: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    track_index: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

static DEMO_STATE: OnceLock<Mutex<Option<DemoState>>> = OnceLock::new();

fn state_slot() -> &'static Mutex<Option<DemoState>> {
    DEMO_STATE.get_or_init(|| Mutex::new(None))
}

#[derive(Clone, Debug, Serialize)]
pub struct DemoSnapshot {
    pub index: usize,
    pub playing: bool,
    pub muted: bool,
    pub track: DemoTrack,
}

pub fn current_snapshot() -> DemoSnapshot {
    let guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
    let (idx, playing, muted) = match guard.as_ref() {
        Some(s) => (
            s.track_index.load(Ordering::Relaxed) % DEMO_TRACKS.len(),
            s.playing.load(Ordering::Relaxed),
            s.muted.load(Ordering::Relaxed),
        ),
        None => (0, false, false),
    };
    DemoSnapshot {
        index: idx,
        playing,
        muted,
        track: DEMO_TRACKS[idx].clone(),
    }
}

fn ensure_started_with(
    initial_index: usize,
    playing_now: bool,
    with_audio: bool,
    override_mute: bool,
) {
    let mut guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(state) = guard.as_ref() {
        state
            .track_index
            .store(initial_index % DEMO_TRACKS.len(), Ordering::Relaxed);
        state.playing.store(playing_now, Ordering::Relaxed);
        if override_mute {
            state.muted.store(!with_audio, Ordering::Relaxed);
        }
        return;
    }

    let running = Arc::new(AtomicBool::new(true));
    let playing = Arc::new(AtomicBool::new(playing_now));
    let muted = Arc::new(AtomicBool::new(!with_audio));
    let track_index = Arc::new(AtomicUsize::new(initial_index % DEMO_TRACKS.len()));

    let r = Arc::clone(&running);
    let p = Arc::clone(&playing);
    let m = Arc::clone(&muted);
    let ti = Arc::clone(&track_index);

    let handle = std::thread::Builder::new()
        .name("spotifast-demo-synth".to_string())
        .spawn(move || run_synth(r, p, m, ti))
        .expect("spawn demo synth thread");

    *guard = Some(DemoState {
        running,
        playing,
        muted,
        track_index,
        thread: Some(handle),
    });
}

pub fn start(with_audio: bool) {
    let cur_idx = {
        let guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
        guard
            .as_ref()
            .map(|s| s.track_index.load(Ordering::Relaxed))
            .unwrap_or(0)
    };
    ensure_started_with(cur_idx, true, with_audio, true);
}

/// Resumes demo playback (or starts it unmuted if not running yet) without
/// overriding an explicit mute choice when already running.
pub fn resume_or_start() {
    let cur_idx = {
        let guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
        guard
            .as_ref()
            .map(|s| s.track_index.load(Ordering::Relaxed))
            .unwrap_or(0)
    };
    ensure_started_with(cur_idx, true, true, false);
}

pub fn select_track_by_id(id: &str) -> Option<DemoSnapshot> {
    let idx = DEMO_TRACKS.iter().position(|t| t.id == id)?;
    ensure_started_with(idx, true, true, false);
    Some(current_snapshot())
}

pub fn stop() {
    let prev = {
        let mut guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
        guard.take()
    };
    if let Some(mut state) = prev {
        state.running.store(false, Ordering::Relaxed);
        if let Some(handle) = state.thread.take() {
            let _ = handle.join();
        }
    }
}

pub fn toggle_play() -> bool {
    let guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(state) = guard.as_ref() {
        let was = state.playing.load(Ordering::Relaxed);
        state.playing.store(!was, Ordering::Relaxed);
        !was
    } else {
        drop(guard);
        start(true);
        true
    }
}

pub fn set_muted(muted: bool) {
    let guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(state) = guard.as_ref() {
        state.muted.store(muted, Ordering::Relaxed);
    }
}

pub fn next_track() -> DemoSnapshot {
    {
        let guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
        if let Some(state) = guard.as_ref() {
            let cur = state.track_index.load(Ordering::Relaxed);
            state
                .track_index
                .store((cur + 1) % DEMO_TRACKS.len(), Ordering::Relaxed);
        }
    }
    current_snapshot()
}

pub fn prev_track() -> DemoSnapshot {
    {
        let guard = state_slot().lock().unwrap_or_else(|p| p.into_inner());
        if let Some(state) = guard.as_ref() {
            let cur = state.track_index.load(Ordering::Relaxed);
            state.track_index.store(
                (cur + DEMO_TRACKS.len() - 1) % DEMO_TRACKS.len(),
                Ordering::Relaxed,
            );
        }
    }
    current_snapshot()
}

/// Simple deterministic musical synth state shared between the tap feeder and
/// optional AAudio renderer.
struct SynthVoice {
    sample_idx: u64,
    noise_state: u32,
}

impl SynthVoice {
    fn new() -> Self {
        Self {
            sample_idx: 0,
            noise_state: 0x1234_5678,
        }
    }

    fn next_noise(&mut self) -> f32 {
        // xorshift32
        let mut x = self.noise_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.noise_state = x;
        ((x as f32) / (u32::MAX as f32)) * 2.0 - 1.0
    }

    fn fill_stereo(&mut self, out: &mut [f32], track: &DemoTrack, playing: bool, sample_rate: u32) {
        if !playing {
            out.fill(0.0);
            return;
        }
        let sr = sample_rate.max(1) as f32;
        let beat_len = sr * 60.0 / track.bpm;
        let step_len = beat_len * 0.25; // 16th note
        const SCALE: [f32; 8] = [1.0, 1.189, 1.335, 1.498, 1.782, 2.0, 1.498, 1.335];

        for frame in out.as_chunks_mut::<2>().0 {
            let t = self.sample_idx as f32 / sr;
            let beat_phase = (self.sample_idx as f32 % beat_len) / beat_len;
            let step_idx = ((self.sample_idx as f32 / step_len) as usize) % SCALE.len();
            let step_phase = (self.sample_idx as f32 % step_len) / step_len;

            // Punchy kick on every beat.
            let kick_env = (-beat_phase * 14.0).exp();
            let kick_freq = 48.0 + 110.0 * (-beat_phase * 28.0).exp();
            let kick = (t * std::f32::consts::TAU * kick_freq).sin() * kick_env * 0.55;

            // Warm pulsing bass.
            let bass_env = (1.0 - beat_phase).powf(0.5);
            let bass = (t * std::f32::consts::TAU * track.root_hz).sin() * 0.22 * bass_env
                + (t * std::f32::consts::TAU * track.root_hz * 0.5).sin() * 0.14 * bass_env;

            // Stereo arpeggio shimmer.
            let arp_hz = track.root_hz * 2.0 * SCALE[step_idx];
            let arp_env = (-step_phase * 6.5).exp();
            let arp_l = (t * std::f32::consts::TAU * arp_hz).sin() * arp_env * 0.20;
            let arp_r = (t * std::f32::consts::TAU * (arp_hz * 1.003)).sin() * arp_env * 0.20;

            // Crisp off-beat hi-hat noise.
            let hat_phase = ((self.sample_idx as f32 + beat_len * 0.5) % beat_len) / beat_len;
            let hat_env = (-hat_phase * 36.0).exp();
            let hat = self.next_noise() * hat_env * 0.14;

            let l = (kick + bass + arp_l + hat * 0.85).clamp(-0.98, 0.98);
            let r = (kick + bass + arp_r + hat * 1.15).clamp(-0.98, 0.98);
            frame[0] = l;
            frame[1] = r;
            self.sample_idx = self.sample_idx.wrapping_add(1);
        }
    }
}

struct DemoAudioOut {
    voice: SynthVoice,
    playing: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    track_index: Arc<AtomicUsize>,
    sample_rate: u32,
    channels: u16,
}

impl fastframe_audio::Render for DemoAudioOut {
    fn configure(&mut self, sample_rate: u32, channels: u16) {
        self.sample_rate = sample_rate.max(1);
        self.channels = channels.max(1);
    }

    fn render(&mut self, out: &mut [f32]) {
        if self.muted.load(Ordering::Relaxed) || !self.playing.load(Ordering::Relaxed) {
            out.fill(0.0);
            return;
        }
        let track = &DEMO_TRACKS[self.track_index.load(Ordering::Relaxed) % DEMO_TRACKS.len()];
        let ch = self.channels.max(1) as usize;
        if ch == 2 {
            self.voice.fill_stereo(out, track, true, self.sample_rate);
            for s in out.iter_mut() {
                *s *= 0.55;
            }
        } else {
            let frames = out.len() / ch;
            let mut tmp = [0.0f32; 2];
            for i in 0..frames {
                self.voice
                    .fill_stereo(&mut tmp, track, true, self.sample_rate);
                let mono = (tmp[0] + tmp[1]) * 0.275;
                for c in 0..ch {
                    out[i * ch + c] = mono;
                }
            }
        }
    }
}

fn run_synth(
    running: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    track_index: Arc<AtomicUsize>,
) {
    // Try opening AAudio output for audible demo playback when unmuted.
    // Visual-only mode still works seamlessly even if audio device open fails.
    let _audio_out = match fastframe_audio::Output::open(
        fastframe_audio::OutputOptions::default(),
        DemoAudioOut {
            voice: SynthVoice::new(),
            playing: Arc::clone(&playing),
            muted: Arc::clone(&muted),
            track_index: Arc::clone(&track_index),
            sample_rate: DEMO_SAMPLE_RATE,
            channels: 2,
        },
    ) {
        Ok(out) => Some(out),
        Err(err) => {
            log::warn!("Demo AAudio output open failed: {err}");
            None
        }
    };

    let tap = active_tap();
    let mut voice = SynthVoice::new();
    const CHUNK_FRAMES: usize = 512;
    let mut buf = [0.0f32; CHUNK_FRAMES * 2];
    let chunk_dur = Duration::from_secs_f64(CHUNK_FRAMES as f64 / DEMO_SAMPLE_RATE as f64);
    let mut next_tick = Instant::now();

    while running.load(Ordering::Relaxed) {
        let is_playing = playing.load(Ordering::Relaxed);
        let track = &DEMO_TRACKS[track_index.load(Ordering::Relaxed) % DEMO_TRACKS.len()];
        voice.fill_stereo(&mut buf, track, is_playing, DEMO_SAMPLE_RATE);
        tap.push_stereo_f32(&buf);

        next_tick += chunk_dur;
        let now = Instant::now();
        if next_tick > now {
            std::thread::sleep(next_tick - now);
        } else {
            next_tick = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_synth_produces_nonzero_stereo_signal() {
        let mut voice = SynthVoice::new();
        let mut buf = [0.0f32; 512 * 2];
        voice.fill_stereo(&mut buf, &DEMO_TRACKS[0], true, DEMO_SAMPLE_RATE);
        let peak = buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(peak > 0.1, "expected audible demo beat peak, got {peak}");
    }

    #[test]
    fn demo_synth_outputs_silence_when_paused() {
        let mut voice = SynthVoice::new();
        let mut buf = [1.0f32; 128];
        voice.fill_stereo(&mut buf, &DEMO_TRACKS[0], false, DEMO_SAMPLE_RATE);
        assert!(buf.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn demo_select_track_switches_id_and_stays_audible() {
        stop();
        let snap = select_track_by_id("demo-3").expect("demo-3 should exist");
        assert_eq!(snap.track.id, "demo-3");
        assert!(snap.playing);
        assert!(!snap.muted, "demo tracks should be audible by default");
        stop();
    }
}
