//! Minimal Android stubs for desktop-only Spotifast modules.
//!
//! Keeping these no-op types in one file lets `spotifast` compile its real
//! headless `App`, `Backend`, `player`, `sink`, `eq`, `vis`, `theme`, and
//! `credentials` logic on `aarch64-linux-android` with minimal churn to
//! upstream desktop source files.

#![allow(dead_code, unused_imports, unused_variables, missing_docs, non_snake_case)]

pub mod autostart {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Start {
        Window,
        Hidden,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum State {
        Disabled,
        Enabled(Start),
    }

    impl State {
        pub fn start(self) -> Option<Start> {
            match self {
                Self::Disabled => None,
                Self::Enabled(start) => Some(start),
            }
        }
    }

    pub struct Autostart;

    impl Autostart {
        pub fn new(_id: &str, _name: &str) -> Self {
            Self
        }

        pub fn state(&self) -> State {
            State::Disabled
        }

        pub fn set(&self, _start: Option<Start>) -> Result<State, String> {
            Ok(State::Disabled)
        }
    }
}

pub mod shell {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    pub const HEADLESS_TICK: Duration = Duration::from_secs(1);

    #[derive(Clone, Default)]
    pub struct Waker {
        callback: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
    }

    impl std::fmt::Debug for Waker {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Waker").finish()
        }
    }

    impl Waker {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn from_fn(f: impl Fn() + Send + Sync + 'static) -> Self {
            Self {
                callback: Arc::new(Mutex::new(Some(Arc::new(f)))),
            }
        }

        pub fn wake(&self) {
            if let Ok(guard) = self.callback.lock()
                && let Some(cb) = guard.as_ref()
            {
                cb();
            }
        }

        pub fn wake_after(&self, _delay: Duration) {
            self.wake();
        }

        pub fn attach(&self, _ctx: &egui::Context) {}

        pub fn set_context(&self, _ctx: egui::Context) {}
    }

    pub mod window {
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct Geometry {
            pub size: Option<[f32; 2]>,
            pub position: Option<[f32; 2]>,
            pub maximized: bool,
        }

        impl Geometry {
            pub fn remember(&mut self, _ctx: &egui::Context) {}
        }

        pub fn keep_zoom(_ctx: &egui::Context, _zoom: f32) -> Option<f32> {
            None
        }
        pub fn raise_on_compositor() -> bool {
            false
        }
    }

    pub enum Closed {
        Quit,
        Reopen,
        Hide,
    }

    pub enum Headless {
        Quit,
        Show,
        Wait,
        WaitFor(Duration),
    }

    pub trait Resident {
        fn closed(&self) -> Closed;
        fn window_gone(&mut self);
        fn headless_frame(&mut self, ctx: &egui::Context) -> Headless;
        fn start_hidden(&mut self) -> bool;
        fn shutdown(&mut self);
    }
}

pub mod tray {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum IconColour {
        Original,
        White,
        Black,
    }

    #[derive(Clone, Debug)]
    pub enum MenuItem {
        Action { id: &'static str, label: String },
        Separator,
    }

    impl MenuItem {
        pub fn action(id: &'static str, label: impl Into<String>) -> Self {
            Self::Action {
                id,
                label: label.into(),
            }
        }
    }

    pub struct Config {
        pub id: &'static str,
        pub title: String,
        pub icon: fn(usize) -> Vec<u8>,
        pub template_icon: Option<fn(usize) -> Vec<u8>>,
        pub themed_icon: bool,
        pub menu: Vec<MenuItem>,
    }

    #[derive(Clone, Debug)]
    #[non_exhaustive]
    pub enum Event {
        Show,
        Toggle,
        Menu(&'static str),
    }

    pub struct Tray;

    impl Tray {
        pub fn spawn(_config: Config, _wake: impl Fn() + Send + Sync + 'static) -> Option<Self> {
            None
        }
        pub fn is_shown(&self) -> bool {
            false
        }
        pub fn set_icon_colour(&mut self, _colour: IconColour) {}
        pub fn set_label(&mut self, _id: &str, _label: impl Into<String>) {}
        pub fn events(&self) -> std::vec::IntoIter<Event> {
            Vec::new().into_iter()
        }
        pub fn attach(&mut self) {}
        pub fn create_item(&mut self) {}
    }
}

pub mod scroll {
    #[derive(Default)]
    pub struct Scrolling;

    impl Scrolling {
        pub fn stop(&mut self) {}
        pub fn apply(&mut self, _ctx: &egui::Context) {}
    }
}

pub mod now_playing {
    use std::path::PathBuf;
    use std::time::Duration;

    #[derive(Clone, Debug, Default)]
    pub struct App {
        pub uri_schemes: Vec<String>,
    }

    impl App {
        pub fn new(_id: &str, _name: &str) -> Self {
            Self::default()
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Repeat {
        Off,
        Track,
        Playlist,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Playback {
        #[default]
        Stopped,
        Playing,
        Paused,
    }

    #[derive(Clone, Debug, Default)]
    pub struct Track {
        pub id: String,
        pub title: String,
        pub artists: Vec<String>,
        pub album: String,
        pub duration: Option<Duration>,
        pub art_url: Option<String>,
        pub art_file: Option<PathBuf>,
        pub url: Option<String>,
    }

    #[derive(Clone, Debug, Default)]
    pub struct State {
        pub playback: Playback,
        pub track: Option<Track>,
        pub position: Duration,
        pub shuffle: Option<bool>,
        pub repeat: Option<Repeat>,
        pub volume: Option<f64>,
    }

    #[derive(Clone, Debug)]
    pub enum Command {
        Play,
        Pause,
        PlayPause,
        Toggle,
        Next,
        Previous,
        Seek(Duration),
        SeekBy(i64),
        SetPosition { track_id: String, position: Duration },
        SetVolume(f64),
        SetShuffle(bool),
        SetRepeat(Repeat),
        OpenUri(String),
        Raise,
        Quit,
        Stop,
    }

    pub struct NowPlaying;

    impl NowPlaying {
        pub fn start(_app: App, _wake: impl Fn() + Send + Sync + 'static) -> Self {
            Self
        }
        pub fn commands(&self) -> std::vec::IntoIter<Command> {
            Vec::new().into_iter()
        }
        pub fn update(&mut self, _state: State) {}
        pub fn seeked(&self, _position: Duration) {}
        pub fn claim(&mut self, _uri: &str, _pos: Duration) {}
    }
}

pub mod update {
    #[derive(Clone, Debug)]
    pub struct Receipt;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Launch {
        Pending,
        Ready,
    }

    impl Launch {
        pub const RESTART_TO_FINISH: &'static str = "Restart to finish";
    }
}

pub mod autoscroll {
    #[derive(Default)]
    pub struct Outcome {
        pub scrolling: bool,
        pub stop_following_lyrics: bool,
        pub playlist_scroll: Option<f32>,
    }

    #[derive(Default)]
    pub struct Autoscroll;

    impl Autoscroll {
        pub fn cancel_if_unfocused(&mut self, _ctx: &egui::Context) -> bool {
            false
        }
        pub fn active(&self) -> bool {
            false
        }
        pub fn begin(&mut self, _ctx: &egui::Context, _enabled: bool) {}
        pub fn finish(&mut self, _ctx: &egui::Context, _enabled: bool) -> Outcome {
            Outcome::default()
        }
    }

    pub fn enabled(_setting: bool) -> bool {
        false
    }
}

pub mod mac_menu {
    #[derive(Clone, Debug)]
    pub enum MenuCommand {
        PlayPause,
        Next,
        Previous,
        SeekForward,
        SeekBackward,
        ToggleShuffle,
        CycleRepeat,
        VolumeUp,
        VolumeDown,
        ToggleMute,
        CheckForUpdates,
        OpenRepo,
        Home,
        Search,
        LikedSongs,
        Sidebar,
        Queue,
        Settings,
        Shortcuts,
        Back,
        Forward,
        Cut,
        Copy,
        Paste,
        SelectAll,
    }

    pub fn drain_commands() -> Vec<MenuCommand> {
        Vec::new()
    }
}

pub mod opener {
    use std::ffi::OsStr;
    use std::io;

    pub fn open(_target: impl AsRef<OsStr>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "opening URLs directly is not supported on Android TV",
        ))
    }
}

pub mod terminate {
    pub fn requested() -> bool {
        false
    }
}

pub mod power {
    use crate::player::{LocalState, Playback};

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Conditions {
        pub saver: bool,
        pub display_off: bool,
        pub locked: bool,
        pub online: bool,
        pub metered: bool,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Budget {
        #[default]
        Normal,
        Saver,
        Background,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Ack;

    impl Ack {
        pub fn done(self) {}
    }

    #[derive(Clone, Debug)]
    #[non_exhaustive]
    pub enum Event {
        Suspending(Ack),
        EndingSession(Ack),
        Resumed,
    }
    pub struct Activity;
    impl Activity {
        pub fn begin(_reason: &str) -> Self {
            Self
        }
    }
    pub struct KeepAwake;
    pub struct Power;

    impl Power {
        pub fn spawn(_wake: impl Fn() + Send + Sync + 'static) -> Self {
            Self
        }
        pub fn fixed(_conditions: Conditions) -> Self {
            Self
        }
        pub fn conditions(&self) -> Conditions {
            Conditions {
                online: true,
                ..Conditions::default()
            }
        }
        pub fn events(&self) -> std::vec::IntoIter<Event> {
            Vec::new().into_iter()
        }
        pub fn set_background(&self, _background: bool) {}
        pub fn keep_awake(&self, _reason: &str) -> KeepAwake {
            KeepAwake
        }
    }

    pub fn budget(_conditions: Conditions, _window_shown: bool, _focused: bool) -> Budget {
        Budget::Normal
    }

    pub fn visualiser_fps(_budget: Budget, _conditions: Conditions, fps: u32) -> Option<u32> {
        Some(fps)
    }

    pub fn playback_needs_activity(local: &LocalState) -> bool {
        local.error.is_none()
            && (local.loading || matches!(local.playback, Playback::Playing | Playback::Loading))
    }
}

pub mod single_instance {
    use std::sync::{Arc, LazyLock, Mutex, mpsc};

    pub const NOTHING_PLAYING: &str = "Nothing playing";
    pub const NO_DEVICES: &str = "No devices";

    pub struct Guard;

    impl Guard {
        pub fn commands(&self) -> Arc<Mutex<Vec<ControlCommand>>> {
            Arc::new(Mutex::new(Vec::new()))
        }
        pub fn now_playing_slot(&self) -> Arc<Mutex<String>> {
            static SLOT: LazyLock<Arc<Mutex<String>>> =
                LazyLock::new(|| Arc::new(Mutex::new(String::new())));
            Arc::clone(&SLOT)
        }
        pub fn devices_slot(&self) -> Arc<Mutex<String>> {
            static SLOT: LazyLock<Arc<Mutex<String>>> =
                LazyLock::new(|| Arc::new(Mutex::new(String::new())));
            Arc::clone(&SLOT)
        }
    }

    #[derive(Clone, Debug)]
    pub enum ControlCommand {
        PlayPause,
        Play,
        Pause,
        Next,
        Previous,
        SeekBy(i64),
        SeekTo(u32),
        VolumeBy(i8),
        SetVolume(u8),
        ToggleMute,
        SetShuffle(bool),
        ToggleShuffle,
        SetRepeat(crate::player::RepeatMode),
        CycleRepeat,
        ToggleSaved,
        PlayUri(String),
        PlaySearch { kind: String, query: String },
        Transfer(String),
        RefreshDevices,
        Show,
        OpenLink(String),
        ReloadThemes,
    }
}

pub mod window {
    pub const MAIN_MIN_SIZE: [f32; 2] = [800.0, 600.0];

    pub fn usable_size(size: Option<[f32; 2]>) -> Option<[f32; 2]> {
        size
    }

    pub fn fixed_size() -> bool {
        true
    }
}

pub mod thumbbar {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ThumbState {
        pub has_track: bool,
        pub playing: bool,
        pub can_control: bool,
        pub dark: bool,
    }

    #[derive(Default)]
    pub struct State;
}

pub mod notch {
    #[derive(Default)]
    pub struct State;
}

pub mod winamp {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    #[derive(Clone, Debug, Default)]
    pub struct Choice {
        pub name: String,
    }

    #[derive(Clone, Debug)]
    pub struct Loaded {
        pub name: String,
        pub installed: bool,
        pub result: Result<(), String>,
        pub preferences: (),
    }

    impl Default for Loaded {
        fn default() -> Self {
            Self {
                name: String::new(),
                installed: false,
                result: Ok(()),
                preferences: (),
            }
        }
    }

    #[derive(Clone, Copy, Debug, Default)]
    pub struct Geometry {
        pub position: Option<[f32; 2]>,
    }

    impl Geometry {
        pub fn remember(&mut self, _ctx: &egui::Context) {}
    }

    #[derive(Default)]
    pub struct SkinStub {
        pub wmp: Option<()>,
    }

    #[derive(Default)]
    pub struct WinampState {
        pub open: bool,
        pub worn: Option<String>,
        pub skin: SkinStub,
        pub eq: crate::eq::SharedEq,
        pub tap: Arc<crate::vis::AudioTap>,
        pub analyser: crate::vis::Analyser,
        pub presets: crate::milkdrop::Presets,
        pub choices: Vec<Choice>,
        pub choices_known: bool,
        pub geometry: Geometry,
        pub playlist_scroll: f32,
    }

    impl WinampState {
        pub fn new(
            _pos: Option<[f32; 2]>,
            _tap: Arc<crate::vis::AudioTap>,
            _eq: crate::eq::SharedEq,
        ) -> Self {
            Self::default()
        }
        pub fn forget_textures(&mut self) {}
        pub fn poll_choices(&mut self) {}
        pub fn refresh_choices(&mut self, _folder: &Path, _ctx: &egui::Context) {}
        pub fn list_choices(&mut self, _folder: &Path, _ctx: &egui::Context) {}
        pub fn choices_known(&self) -> bool {
            false
        }
        pub fn set_skin_preferences(&mut self, _prefs: ()) {}
        pub fn wear(&mut self, _name: Option<String>, _skin: Arc<()>) {}
        pub fn install(&mut self, _path: PathBuf, _folder: &Path, _ctx: &egui::Context) {}
    }

    pub fn label(_skin: &str) -> &str {
        ""
    }

    pub fn pick_another(
        _candidates: &[Option<String>],
        _current: &Option<String>,
        _rng: &mut impl rand::Rng,
    ) -> Option<String> {
        None
    }

    pub fn skin_preferences_path(_dirs: &Path, _name: &str) -> PathBuf {
        PathBuf::new()
    }
}

pub mod updates {
    use std::time::Duration;

    pub const VERSION: &str = env!("CARGO_PKG_VERSION");
    pub const CHECK_INTERVAL: Duration = Duration::from_secs(86_400);

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Source {
        #[default]
        Github,
    }

    impl Source {
        pub fn is_github(self) -> bool {
            true
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Release {
        pub version: String,
    }

    pub type Support = Result<(), String>;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Offer {
        Manual,
        Automatic,
    }

    #[derive(Clone, Debug)]
    pub struct Prepared;

    #[derive(Clone, Debug, Default)]
    pub enum DownloadState {
        #[default]
        Idle,
        Downloading {
            received: u64,
            total: u64,
        },
        Ready(Box<Prepared>),
        Installing,
        Failed(String),
    }

    #[derive(Debug)]
    pub struct Unsupported;

    impl std::fmt::Display for Unsupported {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Self-update is not supported on Android TV")
        }
    }
    impl std::error::Error for Unsupported {}

    pub struct Updater;

    impl Updater {
        pub fn with_source(self, _source: Source) -> Self {
            self
        }
        pub fn check(&self) -> anyhow::Result<Option<Release>> {
            Ok(None)
        }
        pub fn download(
            &self,
            _release: &Release,
            _progress: impl FnMut(u64, u64),
        ) -> anyhow::Result<Prepared> {
            anyhow::bail!("self-update is not supported on Android TV")
        }
        pub fn handoff(&self, _prepared: Prepared, _args: Vec<String>) -> anyhow::Result<()> {
            anyhow::bail!("self-update is not supported on Android TV")
        }
    }

    pub fn updater(_proxy: &crate::settings::ProxyConfig) -> anyhow::Result<Updater> {
        anyhow::bail!("self-update is not supported on Android TV")
    }
    pub fn forget_updater() {}
    pub fn support(_updater: &Updater, _release: &Release) -> anyhow::Result<Support> {
        Ok(Err("Self-update is not supported on Android TV".into()))
    }
    pub fn notice(_updater: &Updater, _reason: &Unsupported, _version: &str) -> String {
        String::new()
    }
    pub fn offer(
        _version: &str,
        _automatic: bool,
        _newest_run: Option<&str>,
    ) -> Offer {
        Offer::Manual
    }

    pub mod policy {
        pub fn should_download(_release: &super::Release) -> bool {
            false
        }
        pub fn newest_run(current: &str, _saved: Option<&str>) -> String {
            current.to_owned()
        }
    }
}

pub mod soloist {
    use serde::{Deserialize, Serialize};
    use std::path::PathBuf;
    use std::sync::Arc;

    #[derive(Clone, PartialEq, Serialize, Deserialize)]
    pub struct Key {
        pub account: String,
        pub value: String,
    }

    impl Key {
        pub fn valid(&self) -> bool {
            false
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Failure {
        Unsupported,
        NotSignedIn,
        Other(String),
    }

    impl Failure {
        pub fn retries(&self) -> bool {
            false
        }
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub enum Status {
        #[default]
        Off,
        NeedsKey,
        Downloading,
        Pairing,
        Starting,
        Ready {
            name: String,
            version: String,
        },
        Failed(Failure),
    }

    #[derive(Clone, Default)]
    pub struct OutputVolume;

    impl OutputVolume {
        pub fn percent(&self) -> u8 {
            100
        }
        pub fn set(&self, _percent: u8) {}
        pub fn remembered(&self) -> Option<u8> {
            None
        }
        pub fn remember(&self, _percent: u8) -> bool {
            false
        }
        pub fn route_percent(&self) -> Option<u8> {
            None
        }
        pub fn lead(&self, _percent: u8) {}
    }

    #[derive(Clone, Debug)]
    pub enum Update {
        Status(Status),
        Audio(bool),
        KeyNotKept,
        OutputVolume,
        Changed { queue: bool },
        Registered,
        RolledBack,
        Stream(Option<quality::Stream>),
        UpdateFailed,
        UpdateReady(String),
    }

    #[derive(Clone)]
    pub struct Client;

    impl Client {
        pub fn bind(&self, _device: Option<crate::api::models::Device>) {}
        pub fn set_autoplay(&self, _autoplay: bool) {}
        pub async fn dispatch(
            &self,
            _request: &crate::backend::ApiRequest,
        ) -> Option<crate::backend::ApiResponse> {
            None
        }
    }

    pub struct Config {
        pub dirs: crate::paths::AppDirs,
        pub account: String,
        pub key: Option<String>,
        pub session_key: Option<String>,
        pub lease: crate::credentials::Lease,
        pub http: crate::http::Http,
        pub notify: Arc<dyn Fn(Update) + Send + Sync>,
        pub audio_config: crate::player::EngineConfig,
        pub output_volume: OutputVolume,
        pub prefs: quality::Prefs,
    }

    pub struct Handle {
        pub account: String,
        pub client: Client,
    }

    impl Handle {
        pub fn start(config: Config) -> Self {
            Self {
                account: config.account,
                client: Client,
            }
        }
        pub fn is_running(&self) -> bool {
            false
        }
        pub async fn stop(self) {}
    }

    pub fn account_dir(dirs: &crate::paths::AppDirs, account: &str) -> PathBuf {
        dirs.state.join("soloist").join(account)
    }

    pub async fn forget(_dirs: &crate::paths::AppDirs) -> Result<(), String> {
        Ok(())
    }

    pub mod install {
        pub fn supported() -> bool {
            false
        }
    }

    pub mod quality {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct Prefs {
            pub quality: Option<u8>,
            pub normalize: bool,
        }

        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        pub struct Stream {
            pub uri: String,
        }

        pub struct DeviceSettings;

        impl DeviceSettings {
            pub fn changed(
                _data: &std::path::Path,
                _device: &str,
                _prefs: &Prefs,
            ) -> Option<Self> {
                None
            }
            pub fn request(&self) -> serde_json::Value {
                serde_json::Value::Null
            }
            pub fn stored(self) -> Result<(), String> {
                Ok(())
            }
        }
    }
}
