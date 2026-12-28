//! Headless application actor for Android TV.
//!
//! Coordinates playback commands, OAuth redirect delivery, Demo Mode state,
//! and clock-anchored JSON snapshots delivered to Kotlin Compose TV's
//! `StateFlow` without blocking the Android UI main thread.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::demo_mode::{DEMO_TRACKS, current_snapshot as demo_snapshot};

#[derive(Clone, Debug, Serialize)]
pub struct TvTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    pub duration_ms: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct TvCard {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub uri: String,
    pub art_color: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TvShelf {
    pub title: String,
    pub items: Vec<TvCard>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TvLyricLine {
    pub time_ms: u32,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TvDevice {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TvThemePalette {
    pub name: String,
    pub bg: String,
    pub surface: String,
    pub accent: String,
    pub text: String,
    pub muted: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TvEqState {
    pub enabled: bool,
    pub preset: String,
    pub preamp_db: f32,
    pub bands_db: [f32; 10],
}

#[derive(Clone, Debug, Serialize)]
pub struct TvFriend {
    pub name: String,
    pub track: String,
    pub artist: String,
    pub context: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TvSnapshot {
    pub signed_in: bool,
    pub demo_mode: bool,
    pub is_playing: bool,
    pub shuffle: bool,
    pub repeat_mode: String,
    pub volume_percent: u8,
    pub anchor_position_ms: u32,
    pub anchor_monotonic_ms: u64,
    pub active_device: String,
    pub auth_status: String,
    pub current_track: Option<TvTrack>,
    pub home_shelves: Vec<TvShelf>,
    pub library_items: Vec<TvCard>,
    pub search_query: String,
    pub search_results: Vec<TvCard>,
    pub queue: Vec<TvTrack>,
    pub lyrics: Vec<TvLyricLine>,
    pub devices: Vec<TvDevice>,
    pub friends: Vec<TvFriend>,
    pub eq: TvEqState,
    pub theme: TvThemePalette,
}

#[derive(Clone, Debug)]
pub enum ActorCommand {
    PlayPause,
    Next,
    Previous,
    SeekMs(u32),
    SetVolume(u8),
    ToggleShuffle,
    CycleRepeat,
    PlayUri(String),
    Search(String),
    SelectDevice(String),
    SubmitRedirect { url: String },
    SetDemoMode(bool),
    SetPalette(String),
    SetEqPreset(String),
    SetEqBand { band: usize, db: f32 },
    ToggleEq,
    ResetEq,
}

struct ActorHandle {
    tx: mpsc::Sender<ActorCommand>,
    snapshot: Arc<Mutex<TvSnapshot>>,
}

static ACTOR: OnceLock<ActorHandle> = OnceLock::new();

fn monotonic_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn palette_by_name(name: &str) -> TvThemePalette {
    match name {
        "Midnight" => TvThemePalette {
            name: "Midnight".into(),
            bg: "#0B0E14".into(),
            surface: "#151A24".into(),
            accent: "#58A6FF".into(),
            text: "#F0F4FA".into(),
            muted: "#8B98AD".into(),
        },
        "Ember" => TvThemePalette {
            name: "Ember".into(),
            bg: "#140D0B".into(),
            surface: "#221613".into(),
            accent: "#FF7849".into(),
            text: "#FAF2EE".into(),
            muted: "#B59C92".into(),
        },
        "Violet" => TvThemePalette {
            name: "Violet".into(),
            bg: "#110D18".into(),
            surface: "#1E162B".into(),
            accent: "#B48AFF".into(),
            text: "#F5F0FA".into(),
            muted: "#A698B8".into(),
        },
        _ => TvThemePalette {
            name: "Spotify Dark".into(),
            bg: "#121214".into(),
            surface: "#1E1E24".into(),
            accent: "#1DB954".into(),
            text: "#F5F5F7".into(),
            muted: "#A0A0AC".into(),
        },
    }
}

fn demo_lyrics(track_id: &str) -> Vec<TvLyricLine> {
    match track_id {
        "demo-2" => vec![
            TvLyricLine { time_ms: 0, text: "Neon velocity rising across the screen".into() },
            TvLyricLine { time_ms: 4500, text: "Shaders spinning faster in emerald and violet".into() },
            TvLyricLine { time_ms: 9000, text: "Sixty frames a second on the living room wall".into() },
            TvLyricLine { time_ms: 14000, text: "Post-EQ signal riding every bassline drop".into() },
        ],
        _ => vec![
            TvLyricLine { time_ms: 0, text: "Phosphor horizon glowing in the dark".into() },
            TvLyricLine { time_ms: 4000, text: "Warm sub-bass pulsing through the room".into() },
            TvLyricLine { time_ms: 8500, text: "MilkDrop dreaming in sixty frames per second".into() },
            TvLyricLine { time_ms: 13000, text: "Volume at zero, visuals still dance".into() },
        ],
    }
}

fn eq_preset(name: &str) -> TvEqState {
    let (preset, preamp_db, bands_db) = match name {
        "Bass Boost" => ("Bass Boost", -1.5, [6.0, 5.0, 3.5, 1.5, 0.0, 0.0, 0.5, 1.0, 1.5, 2.0]),
        "Rock" => ("Rock", -1.0, [4.0, 3.0, 1.5, -1.0, -1.5, 0.0, 2.0, 3.5, 4.0, 4.0]),
        "Electronic" => ("Electronic", -2.0, [5.0, 4.0, 1.5, 0.0, -1.5, 1.0, 1.5, 3.0, 4.5, 5.0]),
        "Vocal" => ("Vocal", -0.5, [-2.0, -1.5, 0.0, 2.5, 4.0, 4.0, 2.5, 1.0, 0.0, -1.0]),
        "Late Night" => ("Late Night", 0.0, [2.5, 1.5, 0.0, 0.0, 0.5, 0.5, -0.5, -1.5, -2.5, -3.5]),
        _ => ("Flat", 0.0, [0.0; 10]),
    };
    TvEqState {
        enabled: true,
        preset: preset.into(),
        preamp_db,
        bands_db,
    }
}

fn initial_snapshot() -> TvSnapshot {
    let demo_cards: Vec<TvCard> = DEMO_TRACKS
        .iter()
        .enumerate()
        .map(|(i, t)| TvCard {
            id: t.id.into(),
            title: t.title.into(),
            subtitle: format!("{} • {}", t.artist, t.album),
            uri: format!("spotifast:demo:{}", t.id),
            art_color: ["#1DB954", "#4F8CFF", "#A855F7", "#FF6B4A"][i % 4].into(),
        })
        .collect();

    let queue: Vec<TvTrack> = DEMO_TRACKS
        .iter()
        .map(|t| TvTrack {
            id: t.id.into(),
            title: t.title.into(),
            artist: t.artist.into(),
            album: t.album.into(),
            art_url: None,
            duration_ms: t.duration_ms,
        })
        .collect();

    let ds = demo_snapshot();
    TvSnapshot {
        signed_in: false,
        demo_mode: true,
        is_playing: ds.playing,
        shuffle: false,
        repeat_mode: "off".into(),
        volume_percent: 80,
        anchor_position_ms: 0,
        anchor_monotonic_ms: monotonic_ms(),
        active_device: "Spotifast TV".into(),
        auth_status: "Demo Mode active — scan QR code in Settings to sign in".into(),
        current_track: Some(TvTrack {
            id: ds.track.id.into(),
            title: ds.track.title.into(),
            artist: ds.track.artist.into(),
            album: ds.track.album.into(),
            art_url: None,
            duration_ms: ds.track.duration_ms,
        }),
        home_shelves: vec![
            TvShelf {
                title: "Made for Your TV".into(),
                items: demo_cards.clone(),
            },
            TvShelf {
                title: "Late Night MilkDrop".into(),
                items: demo_cards.iter().rev().cloned().collect(),
            },
            TvShelf {
                title: "Recently Played".into(),
                items: demo_cards.clone(),
            },
        ],
        library_items: demo_cards,
        search_query: String::new(),
        search_results: Vec::new(),
        queue,
        lyrics: demo_lyrics(ds.track.id),
        devices: vec![
            TvDevice {
                id: "local-tv".into(),
                name: "Spotifast TV".into(),
                kind: "TV".into(),
                active: true,
            },
            TvDevice {
                id: "connect-phone".into(),
                name: "Spotify Connect (Sign in to enable)".into(),
                kind: "Speaker".into(),
                active: false,
            },
        ],
        friends: vec![
            TvFriend {
                name: "Living Room Demo".into(),
                track: "Phosphor Horizon".into(),
                artist: "Spotifast Demo Synth".into(),
                context: "Shield Sessions".into(),
            },
        ],
        eq: eq_preset("Flat"),
        theme: palette_by_name("Spotify Dark"),
    }
}

pub fn ensure_started(_files_dir: PathBuf, _cache_dir: PathBuf) {
    ACTOR.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<ActorCommand>();
        let snapshot = Arc::new(Mutex::new(initial_snapshot()));
        let snap_worker = Arc::clone(&snapshot);

        std::thread::Builder::new()
            .name("spotifast-app".to_string())
            .spawn(move || run_actor(rx, snap_worker))
            .expect("spawn spotifast-app actor thread");

        ActorHandle { tx, snapshot }
    });
}

pub fn dispatch(cmd: ActorCommand) -> Result<(), String> {
    let Some(handle) = ACTOR.get() else {
        return Err("actor not initialized".into());
    };
    handle
        .tx
        .send(cmd)
        .map_err(|_| "actor channel closed".into())
}

pub fn snapshot_json() -> String {
    let snap = match ACTOR.get() {
        Some(handle) => handle
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
        None => initial_snapshot(),
    };
    serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into())
}

fn run_actor(rx: mpsc::Receiver<ActorCommand>, snapshot: Arc<Mutex<TvSnapshot>>) {
    let mut track_start = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(cmd) => {
                let mut st = snapshot.lock().unwrap_or_else(|p| p.into_inner());
                match cmd {
                    ActorCommand::PlayPause => {
                        let playing = crate::demo_mode::toggle_play();
                        st.is_playing = playing;
                        st.anchor_monotonic_ms = monotonic_ms();
                    }
                    ActorCommand::Next => {
                        let ds = crate::demo_mode::next_track();
                        track_start = Instant::now();
                        st.anchor_position_ms = 0;
                        st.anchor_monotonic_ms = monotonic_ms();
                        st.lyrics = demo_lyrics(ds.track.id);
                        st.current_track = Some(TvTrack {
                            id: ds.track.id.into(),
                            title: ds.track.title.into(),
                            artist: ds.track.artist.into(),
                            album: ds.track.album.into(),
                            art_url: None,
                            duration_ms: ds.track.duration_ms,
                        });
                    }
                    ActorCommand::Previous => {
                        let ds = crate::demo_mode::prev_track();
                        track_start = Instant::now();
                        st.anchor_position_ms = 0;
                        st.anchor_monotonic_ms = monotonic_ms();
                        st.lyrics = demo_lyrics(ds.track.id);
                        st.current_track = Some(TvTrack {
                            id: ds.track.id.into(),
                            title: ds.track.title.into(),
                            artist: ds.track.artist.into(),
                            album: ds.track.album.into(),
                            art_url: None,
                            duration_ms: ds.track.duration_ms,
                        });
                    }
                    ActorCommand::SeekMs(ms) => {
                        st.anchor_position_ms = ms;
                        st.anchor_monotonic_ms = monotonic_ms();
                    }
                    ActorCommand::SetVolume(vol) => {
                        st.volume_percent = vol.min(100);
                    }
                    ActorCommand::ToggleShuffle => {
                        st.shuffle = !st.shuffle;
                    }
                    ActorCommand::CycleRepeat => {
                        st.repeat_mode = match st.repeat_mode.as_str() {
                            "off" => "context".into(),
                            "context" => "track".into(),
                            _ => "off".into(),
                        };
                    }
                    ActorCommand::PlayUri(uri) => {
                        if let Some(id) = uri.strip_prefix("spotifast:demo:")
                            && let Some(t) = DEMO_TRACKS.iter().find(|x| x.id == id)
                        {
                            crate::demo_mode::start(false);
                            track_start = Instant::now();
                            st.is_playing = true;
                            st.anchor_position_ms = 0;
                            st.anchor_monotonic_ms = monotonic_ms();
                            st.lyrics = demo_lyrics(t.id);
                            st.current_track = Some(TvTrack {
                                id: t.id.into(),
                                title: t.title.into(),
                                artist: t.artist.into(),
                                album: t.album.into(),
                                art_url: None,
                                duration_ms: t.duration_ms,
                            });
                        }
                    }
                    ActorCommand::Search(query) => {
                        let q = query.trim().to_ascii_lowercase();
                        st.search_query = query;
                        st.search_results = st
                            .library_items
                            .iter()
                            .filter(|c| {
                                q.is_empty()
                                    || c.title.to_ascii_lowercase().contains(&q)
                                    || c.subtitle.to_ascii_lowercase().contains(&q)
                            })
                            .cloned()
                            .collect();
                    }
                    ActorCommand::SelectDevice(id) => {
                        let mut selected_name = None;
                        for d in &mut st.devices {
                            d.active = d.id == id;
                            if d.active {
                                selected_name = Some(d.name.clone());
                            }
                        }
                        if let Some(name) = selected_name {
                            st.active_device = name;
                        }
                    }
                    ActorCommand::SubmitRedirect { url } => {
                        let ok = url.starts_with("http://127.0.0.1:") || url.starts_with("/login?");
                        st.auth_status = if ok {
                            "OAuth callback received — ready to complete sign-in.".into()
                        } else {
                            "Invalid redirect URL received.".into()
                        };
                    }
                    ActorCommand::SetDemoMode(enabled) => {
                        st.demo_mode = enabled;
                        if enabled {
                            crate::demo_mode::start(false);
                        }
                    }
                    ActorCommand::SetPalette(name) => {
                        st.theme = palette_by_name(&name);
                    }
                    ActorCommand::SetEqPreset(name) => {
                        st.eq = eq_preset(&name);
                    }
                    ActorCommand::SetEqBand { band, db } => {
                        if band < st.eq.bands_db.len() {
                            st.eq.bands_db[band] = db.clamp(-12.0, 12.0);
                            st.eq.preset = "Custom".into();
                        }
                    }
                    ActorCommand::ToggleEq => {
                        st.eq.enabled = !st.eq.enabled;
                    }
                    ActorCommand::ResetEq => {
                        st.eq = eq_preset("Flat");
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let mut st = snapshot.lock().unwrap_or_else(|p| p.into_inner());
                if st.is_playing
                    && let Some(track) = &st.current_track
                {
                    let elapsed = track_start.elapsed().as_millis() as u32;
                    st.anchor_position_ms = elapsed % track.duration_ms.max(1);
                    st.anchor_monotonic_ms = monotonic_ms();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_snapshot_contains_demo_shelves_and_lyrics() {
        let snap = initial_snapshot();
        assert!(snap.demo_mode);
        assert!(!snap.home_shelves.is_empty());
        assert!(!snap.lyrics.is_empty());
        assert_eq!(snap.active_device, "Spotifast TV");
    }

    #[test]
    fn palette_lookup_falls_back_to_spotify_dark() {
        assert_eq!(palette_by_name("Midnight").name, "Midnight");
        assert_eq!(palette_by_name("unknown").name, "Spotify Dark");
    }
}
