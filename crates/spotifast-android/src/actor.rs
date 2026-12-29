//! Headless application actor for Android TV.
//!
//! On Android, starts Spotifast's real `spotifast::backend::Backend` with
//! `AppDirs::from_android`, shares its `AudioTap` and `SharedEq` with
//! `pcm_cabi` (so MilkDrop GLES and the FFT spectrum analyser receive the
//! real post-EQ, pre-volume signal), routes OAuth PKCE sign-in, Home/Library/
//! Search/Devices/Queue/Lyrics/Friends data, and playback commands directly
//! through `Backend`, and keeps offline Demo Mode as the signed-out fallback.
//!
//! Also loads Spotifast's default album-tinted palette plus any user-uploaded
//! JSON themes stored in `filesDir/themes/`.

#[cfg(any(target_os = "android", test))]
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use serde::Serialize;
#[cfg(any(target_os = "android", test))]
use spotifast::api::models::{Album, PlayableItem, Playlist, Track, join_names, pick_image};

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
    pub art_url: Option<String>,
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
    pub playback_ready: bool,
    pub demo_mode: bool,
    pub demo_muted: bool,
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
    SignOut,
    RefreshData,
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

#[cfg(any(target_os = "android", test))]
#[derive(Default)]
struct HomeBuckets {
    made_for_you: Vec<TvCard>,
    top_mixes: Vec<TvCard>,
    recently_played: Vec<TvCard>,
    new_releases: Vec<TvCard>,
}

#[cfg(any(target_os = "android", test))]
impl HomeBuckets {
    #[cfg(target_os = "android")]
    fn clear(&mut self) {
        self.made_for_you.clear();
        self.top_mixes.clear();
        self.recently_played.clear();
        self.new_releases.clear();
    }

    fn build_shelves(&self) -> Vec<TvShelf> {
        let mut shelves = Vec::new();
        if !self.made_for_you.is_empty() {
            shelves.push(TvShelf {
                title: "Made for you".into(),
                items: self.made_for_you.clone(),
            });
        }
        if !self.recently_played.is_empty() {
            shelves.push(TvShelf {
                title: "Recently played".into(),
                items: self.recently_played.clone(),
            });
        }
        if !self.top_mixes.is_empty() {
            shelves.push(TvShelf {
                title: "Your top mixes".into(),
                items: self.top_mixes.clone(),
            });
        }
        if !self.new_releases.is_empty() {
            shelves.push(TvShelf {
                title: "New releases".into(),
                items: self.new_releases.clone(),
            });
        }
        shelves
    }
}

#[cfg(target_os = "android")]
#[derive(Default)]
struct SyncState {
    generation: u64,
    search_serial: u64,
    queue_seq: u64,
    playback_seq: u64,
    local_device_id: Option<String>,
    local_active: bool,
    last_lyrics_uri: Option<String>,
    last_accent_url: Option<String>,
    home: HomeBuckets,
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

#[cfg(any(target_os = "android", test))]
fn rgb_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

#[cfg(any(target_os = "android", test))]
fn card_color(seed: &str) -> String {
    const PALETTE: [&str; 6] = [
        "#1DB954", "#3B82F6", "#8B5CF6", "#EC4899", "#F97316", "#14B8A6",
    ];
    let hash = seed.bytes().fold(0usize, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(b as usize)
    });
    PALETTE[hash % PALETTE.len()].to_string()
}

#[cfg(any(target_os = "android", test))]
fn playlist_to_card(p: &Playlist) -> TvCard {
    let owner = p
        .owner
        .display_name
        .as_deref()
        .or(p.owner.id.as_deref())
        .filter(|s| !s.is_empty())
        .unwrap_or("Playlist");
    TvCard {
        id: p.id.clone(),
        title: p.name.clone(),
        subtitle: owner.to_string(),
        uri: if p.uri.is_empty() {
            format!("spotify:playlist:{}", p.id)
        } else {
            p.uri.clone()
        },
        art_color: card_color(&p.name),
        art_url: pick_image(&p.images, 300).map(str::to_string),
    }
}

#[cfg(any(target_os = "android", test))]
fn album_to_card(a: &Album) -> TvCard {
    let artists = join_names(a.artists.iter().map(|ar| ar.name.as_str()));
    TvCard {
        id: a.id.clone(),
        title: a.name.clone(),
        subtitle: if artists.is_empty() {
            "Album".to_string()
        } else {
            artists
        },
        uri: if a.uri.is_empty() {
            format!("spotify:album:{}", a.id)
        } else {
            a.uri.clone()
        },
        art_color: card_color(&a.name),
        art_url: pick_image(&a.images, 300).map(str::to_string),
    }
}

#[cfg(any(target_os = "android", test))]
fn track_to_card(t: &Track) -> TvCard {
    TvCard {
        id: t.id.clone().unwrap_or_else(|| t.uri.clone()),
        title: t.name.clone(),
        subtitle: t.artist_names(),
        uri: t.uri.clone(),
        art_color: card_color(&t.name),
        art_url: t.image(300).map(str::to_string),
    }
}

#[cfg(any(target_os = "android", test))]
fn playable_to_track(item: &PlayableItem) -> TvTrack {
    let album = match item {
        PlayableItem::Track(t) => t.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
        PlayableItem::Episode(e) => e.show.as_ref().map(|s| s.name.clone()).unwrap_or_default(),
    };
    TvTrack {
        id: item.uri().to_string(),
        title: item.name().to_string(),
        artist: item.subtitle(),
        album,
        art_url: item.image(300).map(str::to_string),
        duration_ms: item.duration_ms(),
    }
}

#[cfg(any(target_os = "android", test))]
fn dedup_track_cards(tracks: &[Track]) -> Vec<TvCard> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in tracks {
        if !t.uri.is_empty() && seen.insert(t.uri.clone()) {
            out.push(track_to_card(t));
        }
    }
    out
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
            art_url: None,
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
        playback_ready: false,
        demo_mode: true,
        demo_muted: ds.muted,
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
fn request_initial_spotify_data(backend: &spotifast::backend::Backend, sync: &mut SyncState) {
    use spotifast::backend::{ApiRequest, Command, RecentsFor};

    sync.generation = sync.generation.wrapping_add(1);
    sync.playback_seq = sync.playback_seq.wrapping_add(1);
    sync.queue_seq = sync.queue_seq.wrapping_add(1);
    let generation = sync.generation;

    backend.api(ApiRequest::MadeForYou {
        generation,
        force: false,
    });
    backend.api(ApiRequest::RecentlyPlayed {
        who: RecentsFor::Home,
        generation,
        before: None,
        limit: 20,
    });
    backend.api(ApiRequest::NewReleases { generation });
    backend.api(ApiRequest::MyPlaylists {
        offset: 0,
        generation,
    });
    backend.api(ApiRequest::Devices);
    backend.api(ApiRequest::PlaybackState {
        seq: sync.playback_seq,
    });
    backend.api(ApiRequest::Queue {
        seq: sync.queue_seq,
    });
    backend.send(Command::FriendActivity(generation));
}

#[cfg(target_os = "android")]
fn request_track_extras(
    backend: &spotifast::backend::Backend,
    sync: &mut SyncState,
    track: &TvTrack,
) {
    use spotifast::backend::{Command, LyricsRequest};

    if sync.last_lyrics_uri.as_deref() != Some(track.id.as_str())
        && track.id.starts_with("spotify:track:")
    {
        sync.last_lyrics_uri = Some(track.id.clone());
        backend.send(Command::Lyrics(Box::new(LyricsRequest {
            uri: track.id.clone(),
            query: spotifast::lyrics::Query {
                artist: track.artist.clone(),
                title: track.title.clone(),
                album: track.album.clone(),
                duration_ms: track.duration_ms,
            },
            local_file: None,
        })));
    }
    if let Some(url) = &track.art_url
        && sync.last_accent_url.as_deref() != Some(url.as_str())
    {
        sync.last_accent_url = Some(url.clone());
        backend.send(Command::Accent { url: url.clone() });
    }
}

#[cfg(target_os = "android")]
fn drain_backend_events(
    backend: &spotifast::backend::Backend,
    snapshot: &Arc<Mutex<TvSnapshot>>,
    sync: &mut SyncState,
    themes_dir: &Path,
) {
    use spotifast::backend::{ApiRequest, ApiResponse, AuthStatus, Command, Event, LocalPlayback};
    use spotifast::player::Playback;

    for event in backend.poll() {
        let mut st = snapshot.lock().unwrap_or_else(|p| p.into_inner());
        match event {
            Event::Auth(status) => match status {
                AuthStatus::Connected { username } => {
                    log::info!("actor: Event::Auth(Connected)");
                    crate::demo_mode::stop();
                    st.signed_in = true;
                    st.demo_mode = false;
                    st.is_playing = false;
                    st.current_track = None;
                    st.home_shelves.clear();
                    st.library_items.clear();
                    st.search_results.clear();
                    st.queue.clear();
                    st.lyrics.clear();
                    st.friends.clear();
                    st.devices.clear();
                    sync.home.clear();
                    sync.last_lyrics_uri = None;
                    sync.last_accent_url = None;
                    st.auth_status = format!("Signed in as {username}");
                    request_initial_spotify_data(backend, sync);
                }
                AuthStatus::WaitingForBrowser { .. } => {
                    log::info!("actor: Event::Auth(WaitingForBrowser)");
                    st.auth_status = "Authorize Spotifast in your browser.".into();
                }
                AuthStatus::Connecting => {
                    log::info!("actor: Event::Auth(Connecting)");
                    st.auth_status = "Connecting to Spotify...".into();
                }
                AuthStatus::SignedOut => {
                    log::info!("actor: Event::Auth(SignedOut)");
                    let reset = initial_snapshot(themes_dir);
                    *st = reset;
                    sync.local_device_id = None;
                    sync.local_active = false;
                    sync.home.clear();
                    st.auth_status =
                        "Signed out — select Sign in to connect your Spotify account".into();
                }
                AuthStatus::Failed(err) => {
                    log::warn!("actor: Event::Auth(Failed): {err}");
                    st.auth_status = format!("Sign-in failed: {err}");
                }
                AuthStatus::Refused(problem) => {
                    log::warn!("actor: Event::Auth(Refused): {problem:?}");
                    st.auth_status = format!("Sign-in refused: {problem:?}");
                }
                AuthStatus::Starting => {
                    log::info!("actor: Event::Auth(Starting)");
                }
            },
            Event::Playback(local_pb) => match local_pb {
                LocalPlayback::Ready { device_id } => {
                    log::info!("actor: Event::Playback(Ready device_id={device_id})");
                    st.playback_ready = true;
                    sync.local_device_id = Some(device_id.clone());
                    st.active_device = "Spotifast TV".into();
                    st.auth_status = "Spotify connected — ready to play".into();
                    if st.signed_in {
                        sync.generation = sync.generation.wrapping_add(1);
                        backend.api(ApiRequest::MadeForYou {
                            generation: sync.generation,
                            force: false,
                        });
                        backend.api(ApiRequest::Devices);
                        backend.send(Command::FriendActivity(sync.generation));
                    }
                }
                LocalPlayback::Authorizing => {
                    log::info!("actor: Event::Playback(Authorizing)");
                    st.playback_ready = false;
                    st.auth_status = "Step 2: Authorize playback in your browser.".into();
                }
                LocalPlayback::Connecting => {
                    log::info!("actor: Event::Playback(Connecting)");
                    st.auth_status = "Connecting playback engine...".into();
                }
                LocalPlayback::Failed(err) => {
                    log::warn!("actor: Event::Playback(Failed): {err}");
                    st.playback_ready = false;
                    st.auth_status = format!("Playback error: {err}");
                }
                LocalPlayback::Unavailable | LocalPlayback::WaitingForNetwork => {
                    log::info!("actor: Event::Playback({local_pb:?})");
                    st.playback_ready = false;
                }
            },
            Event::Local(local) => {
                if !st.demo_mode {
                    sync.local_active = local.is_active();
                    if sync.local_active {
                        st.active_device = "Spotifast TV".into();
                    }
                    st.is_playing = matches!(local.playback, Playback::Playing | Playback::Loading);
                    st.shuffle = local.shuffle;
                    st.repeat_mode = local.repeat.api_name().to_string();
                    st.volume_percent = ((u32::from(local.volume) * 100) / 65_535).min(100) as u8;
                    st.anchor_position_ms = local.position_now();
                    st.anchor_monotonic_ms = monotonic_ms();
                    if let Some(t) = &local.track {
                        let tv_track = TvTrack {
                            id: t.uri.clone(),
                            title: t.title.clone(),
                            artist: t.artist_names(),
                            album: t.album.clone(),
                            art_url: t.art_url.clone(),
                            duration_ms: t.duration_ms,
                        };
                        let changed = st
                            .current_track
                            .as_ref()
                            .is_none_or(|prev| prev.id != tv_track.id);
                        if changed {
                            st.lyrics.clear();
                            sync.queue_seq = sync.queue_seq.wrapping_add(1);
                            backend.api(ApiRequest::Queue {
                                seq: sync.queue_seq,
                            });
                        }
                        request_track_extras(backend, sync, &tv_track);
                        st.current_track = Some(tv_track);
                    }
                }
            }
            Event::RemoteChanged => {
                if st.signed_in {
                    sync.playback_seq = sync.playback_seq.wrapping_add(1);
                    sync.queue_seq = sync.queue_seq.wrapping_add(1);
                    backend.api(ApiRequest::PlaybackState {
                        seq: sync.playback_seq,
                    });
                    backend.api(ApiRequest::Queue {
                        seq: sync.queue_seq,
                    });
                    backend.api(ApiRequest::Devices);
                }
            }
            Event::Api(resp) => match *resp {
                ApiResponse::MadeForYou {
                    result, top_mixes, ..
                } => {
                    if let Ok(playlists) = result {
                        sync.home.made_for_you =
                            playlists.iter().take(16).map(playlist_to_card).collect();
                    }
                    if let Ok(mixes) = top_mixes {
                        sync.home.top_mixes = mixes.iter().take(16).map(playlist_to_card).collect();
                    }
                    if st.signed_in {
                        st.home_shelves = sync.home.build_shelves();
                    }
                }
                ApiResponse::RecentlyPlayed {
                    result: Ok(page), ..
                } => {
                    let tracks: Vec<Track> = page.items.into_iter().map(|h| h.track).collect();
                    sync.home.recently_played = dedup_track_cards(&tracks);
                    if st.signed_in {
                        st.home_shelves = sync.home.build_shelves();
                    }
                }
                ApiResponse::NewReleases {
                    result: Ok(albums), ..
                } => {
                    sync.home.new_releases = albums.iter().take(16).map(album_to_card).collect();
                    if st.signed_in {
                        st.home_shelves = sync.home.build_shelves();
                    }
                }
                ApiResponse::MyPlaylists {
                    offset,
                    result: Ok(page),
                    ..
                } => {
                    if st.signed_in {
                        let cards: Vec<TvCard> = page.items.iter().map(playlist_to_card).collect();
                        if offset == 0 {
                            st.library_items = cards;
                        } else {
                            st.library_items.extend(cards);
                        }
                    }
                }
                ApiResponse::Search {
                    serial,
                    result: Ok(res),
                    ..
                } => {
                    if st.signed_in && serial == sync.search_serial {
                        let mut cards = Vec::new();
                        if let Some(tracks) = res.tracks {
                            cards.extend(tracks.items.iter().take(10).map(track_to_card));
                        }
                        if let Some(albums) = res.albums {
                            cards.extend(albums.items.iter().take(6).map(album_to_card));
                        }
                        if let Some(playlists) = res.playlists {
                            cards.extend(playlists.items.iter().take(6).map(playlist_to_card));
                        }
                        st.search_results = cards;
                    }
                }
                ApiResponse::Devices(Ok(devs)) => {
                    if st.signed_in {
                        let mut mapped: Vec<TvDevice> = devs
                            .into_iter()
                            .filter_map(|d| {
                                let id = d.id?;
                                Some(TvDevice {
                                    id,
                                    name: d.name,
                                    kind: d.kind,
                                    active: d.is_active,
                                })
                            })
                            .collect();
                        if let Some(local_id) = &sync.local_device_id
                            && !mapped.iter().any(|d| d.id == *local_id)
                        {
                            mapped.insert(
                                0,
                                TvDevice {
                                    id: local_id.clone(),
                                    name: "Spotifast TV".into(),
                                    kind: "TV".into(),
                                    active: sync.local_active,
                                },
                            );
                        }
                        if let Some(active) = mapped.iter().find(|d| d.active) {
                            st.active_device = active.name.clone();
                        }
                        st.devices = mapped;
                    }
                }
                ApiResponse::Queue {
                    result: Ok(queue), ..
                } => {
                    if st.signed_in {
                        st.queue = queue.queue.iter().take(30).map(playable_to_track).collect();
                    }
                }
                ApiResponse::PlaybackState {
                    result: Ok(Some(pb)),
                    ..
                } => {
                    if st.signed_in && !sync.local_active {
                        st.is_playing = pb.is_playing;
                        st.shuffle = pb.shuffle_state;
                        if !pb.repeat_state.is_empty() {
                            st.repeat_mode = pb.repeat_state;
                        }
                        if let Some(dev) = &pb.device {
                            st.active_device = dev.name.clone();
                            if let Some(v) = dev.volume_percent {
                                st.volume_percent = v.min(100);
                            }
                        }
                        if let Some(pos) = pb.progress_ms {
                            st.anchor_position_ms = pos;
                            st.anchor_monotonic_ms = monotonic_ms();
                        }
                        if let Some(item) = &pb.item {
                            let tv_track = playable_to_track(item);
                            request_track_extras(backend, sync, &tv_track);
                            st.current_track = Some(tv_track);
                        }
                    }
                }
                ApiResponse::Transferred { result: Ok(()), .. } => {
                    backend.api(ApiRequest::Devices);
                    sync.playback_seq = sync.playback_seq.wrapping_add(1);
                    backend.api(ApiRequest::PlaybackState {
                        seq: sync.playback_seq,
                    });
                }
                _ => {}
            },
            Event::Lyrics {
                uri,
                result: Ok(Some(lyrics)),
            } => {
                if st.current_track.as_ref().is_some_and(|t| t.id == uri) {
                    st.lyrics = lyrics
                        .lines
                        .into_iter()
                        .map(|line| TvLyricLine {
                            time_ms: line.at_ms.unwrap_or(0),
                            text: line.text,
                        })
                        .collect();
                }
            }
            Event::FriendActivity {
                result: Ok(items), ..
            } => {
                if st.signed_in {
                    st.friends = items
                        .into_iter()
                        .map(|f| TvFriend {
                            name: f.user_name,
                            track: f.track_name,
                            artist: f.artist_name,
                            context: f.context_name.unwrap_or_default(),
                        })
                        .collect();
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
    #[cfg(target_os = "android")]
    let mut sync = SyncState::default();

    let mut auth_request_id: u64 = 1;
    let mut track_start = Instant::now();
    let mut track_base_ms: u32 = 0;

    loop {
        #[cfg(target_os = "android")]
        drain_backend_events(&backend, &snapshot, &mut sync, &themes_dir);

        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(cmd) => {
                let mut st = snapshot.lock().unwrap_or_else(|p| p.into_inner());
                match cmd {
                    ActorCommand::Play => {
                        if st.demo_mode {
                            crate::demo_mode::resume_or_start();
                            track_start = Instant::now();
                            st.is_playing = true;
                            st.demo_muted = demo_snapshot().muted;
                            st.anchor_position_ms = track_base_ms;
                            st.anchor_monotonic_ms = monotonic_ms();
                        } else {
                            #[cfg(target_os = "android")]
                            if !st.is_playing {
                                if st.playback_ready && sync.local_active {
                                    backend.player(spotifast::player::PlayerCommand::Toggle);
                                } else {
                                    backend.api(spotifast::backend::ApiRequest::Remote {
                                        action: spotifast::backend::RemoteAction::Play,
                                        device_id: None,
                                        play: None,
                                        position_ms: 0,
                                        percent: 0,
                                        flag: false,
                                        repeat: String::new(),
                                    });
                                }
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
                                if st.playback_ready && sync.local_active {
                                    backend.player(spotifast::player::PlayerCommand::Toggle);
                                } else {
                                    backend.api(spotifast::backend::ApiRequest::Remote {
                                        action: spotifast::backend::RemoteAction::Pause,
                                        device_id: None,
                                        play: None,
                                        position_ms: 0,
                                        percent: 0,
                                        flag: false,
                                        repeat: String::new(),
                                    });
                                }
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
                            st.demo_muted = demo_snapshot().muted;
                            st.anchor_position_ms = track_base_ms;
                            st.anchor_monotonic_ms = monotonic_ms();
                        } else {
                            let next_playing = !st.is_playing;
                            st.is_playing = next_playing;
                            #[cfg(target_os = "android")]
                            if st.playback_ready && sync.local_active {
                                backend.player(spotifast::player::PlayerCommand::Toggle);
                            } else {
                                backend.api(spotifast::backend::ApiRequest::Remote {
                                    action: if next_playing {
                                        spotifast::backend::RemoteAction::Play
                                    } else {
                                        spotifast::backend::RemoteAction::Pause
                                    },
                                    device_id: None,
                                    play: None,
                                    position_ms: 0,
                                    percent: 0,
                                    flag: false,
                                    repeat: String::new(),
                                });
                            }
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
                            if st.playback_ready && sync.local_active {
                                backend.player(spotifast::player::PlayerCommand::Next);
                            } else {
                                backend.api(spotifast::backend::ApiRequest::Remote {
                                    action: spotifast::backend::RemoteAction::Next,
                                    device_id: None,
                                    play: None,
                                    position_ms: 0,
                                    percent: 0,
                                    flag: false,
                                    repeat: String::new(),
                                });
                            }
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
                            if st.playback_ready && sync.local_active {
                                backend.player(spotifast::player::PlayerCommand::Previous);
                            } else {
                                backend.api(spotifast::backend::ApiRequest::Remote {
                                    action: spotifast::backend::RemoteAction::Previous,
                                    device_id: None,
                                    play: None,
                                    position_ms: 0,
                                    percent: 0,
                                    flag: false,
                                    repeat: String::new(),
                                });
                            }
                        }
                    }
                    ActorCommand::SeekMs(ms) => {
                        track_base_ms = ms;
                        track_start = Instant::now();
                        st.anchor_position_ms = ms;
                        st.anchor_monotonic_ms = monotonic_ms();
                        #[cfg(target_os = "android")]
                        if !st.demo_mode {
                            if st.playback_ready && sync.local_active {
                                backend.player(spotifast::player::PlayerCommand::Seek(ms));
                            } else {
                                backend.api(spotifast::backend::ApiRequest::Remote {
                                    action: spotifast::backend::RemoteAction::Seek,
                                    device_id: None,
                                    play: None,
                                    position_ms: ms,
                                    percent: 0,
                                    flag: false,
                                    repeat: String::new(),
                                });
                            }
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
                            if st.playback_ready && sync.local_active {
                                backend
                                    .player(spotifast::player::PlayerCommand::Shuffle(st.shuffle));
                            } else {
                                backend.api(spotifast::backend::ApiRequest::Remote {
                                    action: spotifast::backend::RemoteAction::Shuffle,
                                    device_id: None,
                                    play: None,
                                    position_ms: 0,
                                    percent: 0,
                                    flag: st.shuffle,
                                    repeat: String::new(),
                                });
                            }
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
                            if st.playback_ready && sync.local_active {
                                backend.player(spotifast::player::PlayerCommand::Repeat(next));
                            } else {
                                backend.api(spotifast::backend::ApiRequest::Remote {
                                    action: spotifast::backend::RemoteAction::Repeat,
                                    device_id: None,
                                    play: None,
                                    position_ms: 0,
                                    percent: 0,
                                    flag: false,
                                    repeat: next.api_name().to_string(),
                                });
                            }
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
                            st.demo_muted = ds.muted;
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
                        } else if uri.starts_with("spotify:") {
                            st.demo_mode = false;
                            st.is_playing = true;
                            #[cfg(target_os = "android")]
                            {
                                let is_single = uri.starts_with("spotify:track:")
                                    || uri.starts_with("spotify:episode:");
                                if st.playback_ready {
                                    let spec = if is_single {
                                        spotifast::player::LoadSpec {
                                            uris: vec![uri],
                                            play: true,
                                            ..Default::default()
                                        }
                                    } else {
                                        spotifast::player::LoadSpec {
                                            context_uri: Some(uri),
                                            play: true,
                                            ..Default::default()
                                        }
                                    };
                                    backend.player(spotifast::player::PlayerCommand::Load(spec));
                                } else {
                                    let play = if is_single {
                                        spotifast::api::PlayRequest::tracks(vec![uri])
                                    } else {
                                        spotifast::api::PlayRequest::context(uri)
                                    };
                                    backend.api(spotifast::backend::ApiRequest::Remote {
                                        action: spotifast::backend::RemoteAction::Play,
                                        device_id: None,
                                        play: Some(play),
                                        position_ms: 0,
                                        percent: 0,
                                        flag: false,
                                        repeat: String::new(),
                                    });
                                }
                            }
                        }
                    }
                    ActorCommand::Search(query) => {
                        let trimmed = query.trim().to_string();
                        st.search_query = query;
                        if st.demo_mode {
                            let q = trimmed.to_ascii_lowercase();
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
                        } else if trimmed.is_empty() {
                            st.search_results.clear();
                        } else {
                            #[cfg(target_os = "android")]
                            {
                                sync.search_serial = sync.search_serial.wrapping_add(1);
                                backend.api(spotifast::backend::ApiRequest::Search {
                                    query: trimmed,
                                    serial: sync.search_serial,
                                });
                            }
                        }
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
                        #[cfg(target_os = "android")]
                        if st.signed_in && !id.is_empty() {
                            if sync.local_device_id.as_deref() == Some(id.as_str())
                                && st.playback_ready
                            {
                                backend.player(spotifast::player::PlayerCommand::Transfer);
                            }
                            backend.api(spotifast::backend::ApiRequest::Transfer {
                                device_id: id,
                                play: true,
                            });
                        }
                    }
                    ActorCommand::StartWebSignIn { client_id } => {
                        auth_request_id = auth_request_id.wrapping_add(1);
                        log::info!("actor: ActorCommand::StartWebSignIn (req={auth_request_id})");
                        st.auth_status = "Starting Web API PKCE sign-in...".into();
                        #[cfg(target_os = "android")]
                        {
                            backend.send(spotifast::backend::Command::CancelSignIn);
                            backend.send(spotifast::backend::Command::SignIn {
                                request: auth_request_id,
                                config: spotifast::settings::ProxyConfig::default(),
                                client_id: Some(client_id),
                            });
                        }
                        #[cfg(not(target_os = "android"))]
                        let _ = client_id;
                    }
                    ActorCommand::StartPlaybackSignIn => {
                        log::info!(
                            "actor: ActorCommand::StartPlaybackSignIn (signed_in={}, playback_ready={})",
                            st.signed_in,
                            st.playback_ready
                        );
                        st.auth_status = "Starting playback authorization...".into();
                        #[cfg(target_os = "android")]
                        {
                            backend.send(spotifast::backend::Command::CancelSignIn);
                            backend.send(spotifast::backend::Command::AuthorizePlayback);
                        }
                    }
                    ActorCommand::SubmitRedirect { url } => {
                        let ok = url.starts_with("http://127.0.0.1:") || url.starts_with("/login?");
                        log::info!("actor: ActorCommand::SubmitRedirect (valid_prefix={ok})");
                        if ok {
                            st.auth_status = "Exchanging OAuth code with Spotify...".into();
                            #[cfg(target_os = "android")]
                            backend.send(spotifast::backend::Command::SubmitRedirect { url });
                        } else {
                            st.auth_status = "Invalid redirect URL received.".into();
                        }
                    }
                    ActorCommand::SignOut => {
                        #[cfg(target_os = "android")]
                        backend.send(spotifast::backend::Command::SignOut);
                        let reset = initial_snapshot(&themes_dir);
                        *st = reset;
                        st.auth_status = "Signed out — Demo Mode active".into();
                    }
                    ActorCommand::RefreshData =>
                    {
                        #[cfg(target_os = "android")]
                        if st.signed_in {
                            request_initial_spotify_data(&backend, &mut sync);
                        }
                    }
                    ActorCommand::SetDemoMode(enabled) => {
                        st.demo_mode = enabled;
                        if enabled {
                            crate::demo_mode::resume_or_start();
                            st.demo_muted = demo_snapshot().muted;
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
                st.demo_muted = demo_snapshot().muted;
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
        assert!(!snap.playback_ready);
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
    fn home_buckets_preserve_spotify_shelf_order_and_skip_empty() {
        let mut buckets = HomeBuckets::default();
        let card = TvCard {
            id: "1".into(),
            title: "Daily Mix 1".into(),
            subtitle: "Spotify".into(),
            uri: "spotify:playlist:1".into(),
            art_color: "#1DB954".into(),
            art_url: Some("https://i.scdn.co/image/test".into()),
        };
        buckets.made_for_you.push(card.clone());
        buckets.new_releases.push(card);
        let shelves = buckets.build_shelves();
        assert_eq!(shelves.len(), 2);
        assert_eq!(shelves[0].title, "Made for you");
        assert_eq!(shelves[1].title, "New releases");
    }

    #[test]
    fn spotify_model_conversions_preserve_uri_and_art() {
        let mut playlist = Playlist::default();
        playlist.id = "pl1".into();
        playlist.name = "Late Night".into();
        playlist.owner.display_name = Some("Alice".into());
        playlist.images.push(spotifast::api::models::Image {
            url: "https://i.scdn.co/image/pl1".into(),
            width: Some(300),
            height: Some(300),
        });
        let pc = playlist_to_card(&playlist);
        assert_eq!(pc.uri, "spotify:playlist:pl1");
        assert_eq!(pc.subtitle, "Alice");
        assert_eq!(pc.art_url.as_deref(), Some("https://i.scdn.co/image/pl1"));

        let mut album = Album::default();
        album.id = "al1".into();
        album.name = "Horizons".into();
        let ac = album_to_card(&album);
        assert_eq!(ac.uri, "spotify:album:al1");
        assert_eq!(ac.subtitle, "Album");

        let mut t1 = Track::default();
        t1.id = Some("tr1".into());
        t1.name = "Track One".into();
        t1.uri = "spotify:track:tr1".into();
        t1.duration_ms = 123_000;
        let deduped = dedup_track_cards(&[t1.clone(), t1.clone()]);
        assert_eq!(deduped.len(), 1);

        let tv_track = playable_to_track(&PlayableItem::Track(t1));
        assert_eq!(tv_track.id, "spotify:track:tr1");
        assert_eq!(tv_track.duration_ms, 123_000);
        assert_eq!(rgb_hex([0x1D, 0xB9, 0x54]), "#1DB954");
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
