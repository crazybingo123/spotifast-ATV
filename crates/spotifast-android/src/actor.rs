//! Headless application actor for Android TV.
//!
//! On Android, starts Spotifast's real `spotifast::backend::Backend` with
//! `AppDirs::from_android`, shares its `AudioTap` and `SharedEq` with
//! `pcm_cabi` (so MilkDrop GLES and the FFT spectrum analyser receive the
//! real post-EQ, pre-volume signal), routes OAuth PKCE sign-in and redirect
//! URLs directly through `Backend`, and keeps offline Demo Mode as the
//! signed-out fallback.
//!
//! Also loads Spotifast's default album-tinted palette plus any user-uploaded
//! JSON themes stored in `filesDir/themes/`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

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
    pub available_themes: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum ActorCommand {
    Play,
    Pause,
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
    StartWebSignIn { client_id: String },
    StartPlaybackSignIn,
    SubmitRedirect { url: String },
    SetDemoMode(bool),
    SetPalette(String),
    RefreshThemes,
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
static BOOT_INSTANT: OnceLock<Instant> = OnceLock::new();

fn monotonic_ms() -> u64 {
    let boot = BOOT_INSTANT.get_or_init(Instant::now);
    boot.elapsed().as_millis() as u64
}

fn default_palette() -> TvThemePalette {
    TvThemePalette {
        name: "Default (Album-Tinted)".into(),
        bg: "#121214".into(),
        surface: "#1E1E24".into(),
        accent: "#1DB954".into(),
        text: "#F5F5F7".into(),
        muted: "#A0A0AC".into(),
    }
}

fn rgb_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn load_theme_names(themes_dir: &Path) -> Vec<String> {
    let mut names = vec!["Default (Album-Tinted)".to_string()];
    if let Ok(entries) = std::fs::read_dir(themes_dir) {
        let mut custom: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("json") {
                    p.file_stem().and_then(|s| s.to_str()).map(str::to_string)
                } else {
                    None
                }
            })
            .collect();
        custom.sort();
        names.extend(custom);
    }
    names
}

fn load_custom_palette(themes_dir: &Path, name: &str) -> Option<TvThemePalette> {
    let path = themes_dir.join(format!("{name}.json"));
    let bytes = std::fs::read(path).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let pick = |keys: &[&str], fallback: &str| -> String {
        for key in keys {
            if let Some(s) = val.get(*key).and_then(|v| v.as_str())
                && s.starts_with('#')
                && (s.len() == 7 || s.len() == 9)
            {
                return s.to_string();
            }
        }
        fallback.to_string()
    };
    let d = default_palette();
    Some(TvThemePalette {
        name: name.to_string(),
        bg: pick(&["bg", "background"], &d.bg),
        surface: pick(&["surface", "card", "panel"], &d.surface),
        accent: pick(&["accent", "primary"], &d.accent),
        text: pick(&["text", "foreground"], &d.text),
        muted: pick(&["muted", "secondary"], &d.muted),
    })
}

fn demo_lyrics(track_id: &str) -> Vec<TvLyricLine> {
    match track_id {
        "demo-2" => vec![
            TvLyricLine {
                time_ms: 0,
                text: "Neon velocity rising across the screen".into(),
            },
            TvLyricLine {
                time_ms: 4500,
                text: "Shaders spinning faster in emerald and violet".into(),
            },
            TvLyricLine {
                time_ms: 9000,
                text: "Sixty frames a second on the living room wall".into(),
            },
            TvLyricLine {
                time_ms: 14000,
                text: "Post-EQ signal riding every bassline drop".into(),
            },
        ],
        _ => vec![
            TvLyricLine {
                time_ms: 0,
                text: "Phosphor horizon glowing in the dark".into(),
            },
            TvLyricLine {
                time_ms: 4000,
                text: "Warm sub-bass pulsing through the room".into(),
            },
            TvLyricLine {
                time_ms: 8500,
                text: "MilkDrop dreaming in sixty frames per second".into(),
            },
            TvLyricLine {
                time_ms: 13000,
                text: "Volume at zero, visuals still dance".into(),
            },
        ],
    }
}

fn eq_preset(name: &str) -> TvEqState {
    if let Some(p) = spotifast::eq::PRESETS
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
    {
        return TvEqState {
            enabled: true,
            preset: p.name.into(),
            preamp_db: 0.0,
            bands_db: p.bands_db,
        };
    }
    let (preset, preamp_db, bands_db) = match name {
        "Bass Boost" => (
            "Bass Boost",
            -1.5,
            [6.0, 5.0, 3.5, 1.5, 0.0, 0.0, 0.5, 1.0, 1.5, 2.0],
        ),
        "Rock" => (
            "Rock",
            -1.0,
            [4.0, 3.0, 1.5, -1.0, -1.5, 0.0, 2.0, 3.5, 4.0, 4.0],
        ),
        "Electronic" => (
            "Electronic",
            -2.0,
            [5.0, 4.0, 1.5, 0.0, -1.5, 1.0, 1.5, 3.0, 4.5, 5.0],
        ),
        "Vocal" => (
            "Vocal",
            -0.5,
            [-2.0, -1.5, 0.0, 2.5, 4.0, 4.0, 2.5, 1.0, 0.0, -1.0],
        ),
        "Late Night" => (
            "Late Night",
            0.0,
            [2.5, 1.5, 0.0, 0.0, 0.5, 0.5, -0.5, -1.5, -2.5, -3.5],
        ),
        _ => ("Flat", 0.0, [0.0; 10]),
    };
    TvEqState {
        enabled: true,
        preset: preset.into(),
        preamp_db,
        bands_db,
    }
}

fn sync_shared_eq(shared_eq: &spotifast::eq::SharedEq, eq: &TvEqState) {
    let mut guard = shared_eq.lock().unwrap_or_else(|p| p.into_inner());
    guard.on = eq.enabled;
    guard.preamp_db = eq.preamp_db;
    guard.bands_db = eq.bands_db;
}

fn initial_snapshot(themes_dir: &Path) -> TvSnapshot {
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
        auth_status: "Demo Mode — sign in to connect your Spotify account".into(),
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
        friends: vec![TvFriend {
            name: "Living Room Demo".into(),
            track: "Phosphor Horizon".into(),
            artist: "Spotifast Demo Synth".into(),
            context: "Shield Sessions".into(),
        }],
        eq: eq_preset("Flat"),
        theme: default_palette(),
        available_themes: load_theme_names(themes_dir),
    }
}

pub fn ensure_started(files_dir: PathBuf, cache_dir: PathBuf) {
    let _ = BOOT_INSTANT.get_or_init(Instant::now);
    ACTOR.get_or_init(|| {
        let themes_dir = files_dir.join("themes");
        let (tx, rx) = mpsc::channel::<ActorCommand>();
        let snapshot = Arc::new(Mutex::new(initial_snapshot(&themes_dir)));
        let snap_worker = Arc::clone(&snapshot);

        std::thread::Builder::new()
            .name("spotifast-app".to_string())
            .spawn(move || run_actor(rx, snap_worker, files_dir, cache_dir))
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
        None => initial_snapshot(Path::new(".")),
    };
    serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into())
}

#[cfg(target_os = "android")]
fn spawn_backend(
    files_dir: &Path,
    cache_dir: &Path,
    shared_eq: spotifast::eq::SharedEq,
) -> spotifast::backend::Backend {
    let tap = spotifast::vis::AudioTap::new();
    crate::pcm_cabi::set_active_tap(Arc::clone(&tap));

    let tv_settings = crate::tv_settings::TvSettings::load(files_dir);
    crate::pcm_cabi::set_audio_offset_ms(tv_settings.visualizer_audio_offset_ms);

    let dirs =
        spotifast::paths::AppDirs::from_android(files_dir.to_path_buf(), cache_dir.to_path_buf());
    let engine_config = spotifast::player::EngineConfig {
        device_name: "Spotifast TV".to_string(),
        bitrate_kbps: 320,
        normalisation: false,
        autoplay: true,
        gapless: true,
        audio_device: None,
        initial_volume: 52_428, // ~80%
        volume_dir: dirs.state.join("volume"),
        audio_cache_dir: Some(dirs.cache.join("audio")),
        audio_cache_limit: Some(512 * 1024 * 1024),
        buffer_ms: 200,
        tap,
        eq: shared_eq,
        proxy: spotifast::settings::ProxyConfig::default(),
        local_files: tv_settings.local_files_path.map(PathBuf::from),
    };
    let waker = spotifast::backend::Waker::new();
    spotifast::backend::Backend::spawn(dirs, engine_config, None, waker, true)
}

#[cfg(target_os = "android")]
fn drain_backend_events(backend: &spotifast::backend::Backend, snapshot: &Arc<Mutex<TvSnapshot>>) {
    use spotifast::backend::{AuthStatus, Event, LocalPlayback};
    use spotifast::player::Playback;

    for event in backend.poll() {
        let mut st = snapshot.lock().unwrap_or_else(|p| p.into_inner());
        match event {
            Event::Auth(status) => match status {
                AuthStatus::Connected { username } => {
                    crate::demo_mode::stop();
                    st.signed_in = true;
                    st.demo_mode = false;
                    st.auth_status = format!("Signed in as {username}");
                }
                AuthStatus::WaitingForBrowser { .. } => {
                    st.auth_status = "Authorize Spotifast TV in your phone browser.".into();
                }
                AuthStatus::Connecting => {
                    st.auth_status = "Connecting to Spotify...".into();
                }
                AuthStatus::SignedOut => {
                    st.signed_in = false;
                    st.auth_status =
                        "Signed out — select Sign in to connect your Spotify account".into();
                }
                AuthStatus::Failed(err) => {
                    st.auth_status = format!("Sign-in failed: {err}");
                }
                AuthStatus::Refused(problem) => {
                    st.auth_status = format!("Sign-in refused: {problem:?}");
                }
                AuthStatus::Starting => {}
            },
            Event::Playback(local_pb) => match local_pb {
                LocalPlayback::Ready { .. } => {
                    st.active_device = "Spotifast TV".into();
                    if let Some(d) = st.devices.iter_mut().find(|d| d.id == "local-tv") {
                        d.active = true;
                    }
                }
                LocalPlayback::Authorizing => {
                    st.auth_status = "Step 2: Authorize playback in your phone browser.".into();
                }
                LocalPlayback::Connecting => {
                    st.auth_status = "Connecting playback engine...".into();
                }
                LocalPlayback::Failed(err) => {
                    st.auth_status = format!("Playback error: {err}");
                }
                _ => {}
            },
            Event::Local(local) => {
                if !st.demo_mode {
                    st.is_playing = matches!(local.playback, Playback::Playing | Playback::Loading);
                    st.shuffle = local.shuffle;
                    st.repeat_mode = local.repeat.api_name().to_string();
                    st.volume_percent = ((u32::from(local.volume) * 100) / 65_535).min(100) as u8;
                    st.anchor_position_ms = local.position_now();
                    st.anchor_monotonic_ms = monotonic_ms();
                    if let Some(t) = &local.track {
                        st.current_track = Some(TvTrack {
                            id: t.uri.clone(),
                            title: t.title.clone(),
                            artist: t.artist_names(),
                            album: t.album.clone(),
                            art_url: t.art_url.clone(),
                            duration_ms: t.duration_ms,
                        });
                    }
                }
            }
            Event::Accent {
                palette: Ok(colors),
                ..
            } => {
                if st.theme.name == "Default (Album-Tinted)"
                    && let Some(first) = colors.first()
                {
                    st.theme.accent = rgb_hex(*first);
                }
            }
            Event::Error(err) => {
                st.auth_status = err;
            }
            _ => {}
        }
    }
}

fn run_actor(
    rx: mpsc::Receiver<ActorCommand>,
    snapshot: Arc<Mutex<TvSnapshot>>,
    files_dir: PathBuf,
    _cache_dir: PathBuf,
) {
    let themes_dir = files_dir.join("themes");
    let shared_eq = spotifast::eq::shared();

    #[cfg(target_os = "android")]
    let backend = spawn_backend(&files_dir, &_cache_dir, Arc::clone(&shared_eq));

    let mut auth_request_id: u64 = 1;
    let mut track_start = Instant::now();
    let mut track_base_ms: u32 = 0;

    loop {
        #[cfg(target_os = "android")]
        drain_backend_events(&backend, &snapshot);

        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(cmd) => {
                let mut st = snapshot.lock().unwrap_or_else(|p| p.into_inner());
                match cmd {
                    ActorCommand::Play => {
                        if st.demo_mode {
                            crate::demo_mode::start(true);
                            track_start = Instant::now();
                            st.is_playing = true;
                            st.anchor_position_ms = track_base_ms;
                            st.anchor_monotonic_ms = monotonic_ms();
                        } else {
                            #[cfg(target_os = "android")]
                            if !st.is_playing {
                                backend.player(spotifast::player::PlayerCommand::Toggle);
                            }
                            st.is_playing = true;
                        }
                    }
                    ActorCommand::Pause => {
                        if st.demo_mode {
                            if st.is_playing {
                                track_base_ms = track_base_ms
                                    .saturating_add(track_start.elapsed().as_millis() as u32);
                                crate::demo_mode::toggle_play();
                            }
                            st.is_playing = false;
                            st.anchor_position_ms = track_base_ms;
                            st.anchor_monotonic_ms = monotonic_ms();
                        } else {
                            #[cfg(target_os = "android")]
                            if st.is_playing {
                                backend.player(spotifast::player::PlayerCommand::Toggle);
                            }
                            st.is_playing = false;
                        }
                    }
                    ActorCommand::PlayPause => {
                        if st.demo_mode {
                            let playing = crate::demo_mode::toggle_play();
                            if playing {
                                track_start = Instant::now();
                            } else {
                                track_base_ms = track_base_ms
                                    .saturating_add(track_start.elapsed().as_millis() as u32);
                            }
                            st.is_playing = playing;
                            st.anchor_position_ms = track_base_ms;
                            st.anchor_monotonic_ms = monotonic_ms();
                        } else {
                            #[cfg(target_os = "android")]
                            backend.player(spotifast::player::PlayerCommand::Toggle);
                        }
                    }
                    ActorCommand::Next => {
                        if st.demo_mode {
                            let ds = crate::demo_mode::next_track();
                            track_base_ms = 0;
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
                        } else {
                            #[cfg(target_os = "android")]
                            backend.player(spotifast::player::PlayerCommand::Next);
                        }
                    }
                    ActorCommand::Previous => {
                        if st.demo_mode {
                            let ds = crate::demo_mode::prev_track();
                            track_base_ms = 0;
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
                        } else {
                            #[cfg(target_os = "android")]
                            backend.player(spotifast::player::PlayerCommand::Previous);
                        }
                    }
                    ActorCommand::SeekMs(ms) => {
                        track_base_ms = ms;
                        track_start = Instant::now();
                        st.anchor_position_ms = ms;
                        st.anchor_monotonic_ms = monotonic_ms();
                        #[cfg(target_os = "android")]
                        if !st.demo_mode {
                            backend.player(spotifast::player::PlayerCommand::Seek(ms));
                        }
                    }
                    ActorCommand::SetVolume(vol) => {
                        let clamped = vol.min(100);
                        st.volume_percent = clamped;
                        #[cfg(target_os = "android")]
                        if !st.demo_mode {
                            let raw = ((u32::from(clamped) * 65_535) / 100) as u16;
                            backend.player(spotifast::player::PlayerCommand::Volume(raw));
                        }
                    }
                    ActorCommand::ToggleShuffle => {
                        st.shuffle = !st.shuffle;
                        #[cfg(target_os = "android")]
                        if !st.demo_mode {
                            backend.player(spotifast::player::PlayerCommand::Shuffle(st.shuffle));
                        }
                    }
                    ActorCommand::CycleRepeat => {
                        let next = match st.repeat_mode.as_str() {
                            "off" => spotifast::player::RepeatMode::Context,
                            "context" => spotifast::player::RepeatMode::Track,
                            _ => spotifast::player::RepeatMode::Off,
                        };
                        st.repeat_mode = next.api_name().into();
                        #[cfg(target_os = "android")]
                        if !st.demo_mode {
                            backend.player(spotifast::player::PlayerCommand::Repeat(next));
                        }
                    }
                    ActorCommand::PlayUri(uri) => {
                        if let Some(id) = uri.strip_prefix("spotifast:demo:")
                            && let Some(ds) = crate::demo_mode::select_track_by_id(id)
                        {
                            let t = &ds.track;
                            track_base_ms = 0;
                            track_start = Instant::now();
                            st.demo_mode = true;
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
                    ActorCommand::StartWebSignIn { client_id } => {
                        auth_request_id = auth_request_id.wrapping_add(1);
                        st.auth_status = "Starting Web API PKCE sign-in...".into();
                        #[cfg(target_os = "android")]
                        backend.send(spotifast::backend::Command::SignIn {
                            request: auth_request_id,
                            config: spotifast::settings::ProxyConfig::default(),
                            client_id: Some(client_id),
                        });
                        #[cfg(not(target_os = "android"))]
                        let _ = client_id;
                    }
                    ActorCommand::StartPlaybackSignIn => {
                        st.auth_status = "Starting playback authorization...".into();
                        #[cfg(target_os = "android")]
                        backend.send(spotifast::backend::Command::AuthorizePlayback);
                    }
                    ActorCommand::SubmitRedirect { url } => {
                        let ok = url.starts_with("http://127.0.0.1:") || url.starts_with("/login?");
                        if ok {
                            st.auth_status = "Exchanging OAuth code with Spotify...".into();
                            #[cfg(target_os = "android")]
                            backend.send(spotifast::backend::Command::SubmitRedirect { url });
                        } else {
                            st.auth_status = "Invalid redirect URL received.".into();
                        }
                    }
                    ActorCommand::SetDemoMode(enabled) => {
                        st.demo_mode = enabled;
                        if enabled {
                            crate::demo_mode::start(true);
                        }
                    }
                    ActorCommand::SetPalette(name) => {
                        st.available_themes = load_theme_names(&themes_dir);
                        st.theme = if name == "Default (Album-Tinted)" {
                            default_palette()
                        } else {
                            load_custom_palette(&themes_dir, &name).unwrap_or_else(default_palette)
                        };
                    }
                    ActorCommand::RefreshThemes => {
                        st.available_themes = load_theme_names(&themes_dir);
                    }
                    ActorCommand::SetEqPreset(name) => {
                        st.eq = eq_preset(&name);
                        sync_shared_eq(&shared_eq, &st.eq);
                    }
                    ActorCommand::SetEqBand { band, db } => {
                        if band < st.eq.bands_db.len() {
                            st.eq.bands_db[band] = db.clamp(-12.0, 12.0);
                            st.eq.preset = "Custom".into();
                            sync_shared_eq(&shared_eq, &st.eq);
                        }
                    }
                    ActorCommand::ToggleEq => {
                        st.eq.enabled = !st.eq.enabled;
                        sync_shared_eq(&shared_eq, &st.eq);
                    }
                    ActorCommand::ResetEq => {
                        st.eq = eq_preset("Flat");
                        sync_shared_eq(&shared_eq, &st.eq);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let mut st = snapshot.lock().unwrap_or_else(|p| p.into_inner());
                if st.demo_mode
                    && st.is_playing
                    && let Some(track) = &st.current_track
                {
                    let elapsed =
                        track_base_ms.saturating_add(track_start.elapsed().as_millis() as u32);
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
    fn initial_snapshot_contains_demo_shelves_lyrics_and_default_theme() {
        let snap = initial_snapshot(Path::new("/nonexistent-themes-dir"));
        assert!(snap.demo_mode);
        assert!(!snap.home_shelves.is_empty());
        assert!(!snap.lyrics.is_empty());
        assert_eq!(snap.active_device, "Spotifast TV");
        assert_eq!(snap.theme.name, "Default (Album-Tinted)");
        assert_eq!(snap.available_themes, vec!["Default (Album-Tinted)"]);
    }

    #[test]
    fn eq_preset_reuses_spotifast_presets() {
        let eq = eq_preset("Dance");
        assert_eq!(eq.preset, "Dance");
        assert!(eq.bands_db[0] > 5.0);
    }

    #[test]
    fn custom_palette_loads_uploaded_json() {
        let dir = std::env::temp_dir().join(format!("spotifast-theme-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("cinema.json"),
            r##"{"bg":"#08080A","surface":"#141418","accent":"#FF5500","text":"#FFFFFF","muted":"#9999AA"}"##,
        )
        .unwrap();
        let names = load_theme_names(&dir);
        assert!(names.contains(&"cinema".to_string()));
        let p = load_custom_palette(&dir, "cinema").unwrap();
        assert_eq!(p.accent, "#FF5500");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
