//! Spotifast's internals, exposed so diagnostics and tests can reach them.

#[cfg(target_os = "android")]
mod android_stubs;
#[cfg(target_os = "android")]
pub use android_stubs::{
    autoscroll, mac_menu, notch, opener, power, single_instance, soloist, terminate, thumbbar,
    updates, winamp, window,
};

pub mod account_cache;
pub mod api;
pub mod app;
#[cfg(target_os = "linux")]
pub mod appearance;
pub mod auth;
#[cfg(not(target_os = "android"))]
pub mod autoscroll;
pub mod backend;
#[cfg(not(target_os = "android"))]
pub mod bidi;
pub mod cast;
pub mod credentials;
#[cfg(any(test, feature = "demo"))]
pub mod demo;
pub mod device_history;
#[cfg(not(target_os = "android"))]
pub mod emoji;
pub mod eq;
pub mod history;
pub mod http;
#[cfg(target_os = "linux")]
pub mod hyprland;
pub mod i18n;
pub mod images;
pub mod liked;
pub mod limiter;
pub mod link;
pub mod local_tags;
#[cfg(not(target_os = "android"))]
pub mod look;
pub mod lyrics;
#[cfg(target_os = "macos")]
pub mod mac_links;
#[cfg(not(target_os = "android"))]
pub mod mac_menu;
#[cfg(target_os = "macos")]
pub mod mac_notch;
#[cfg(target_os = "macos")]
pub mod mac_touchbar_crash_guard;
pub mod made_for_you;
pub mod milkdrop;
pub mod model;
pub mod motion;
pub mod new_releases;
#[cfg(not(target_os = "android"))]
pub mod notch;
#[cfg(not(target_os = "android"))]
pub mod opener;
pub mod paths;
pub mod player;
pub mod playlist_cover;
#[cfg(not(target_os = "android"))]
pub mod power;
pub mod prerelease;
pub mod resample;
pub mod session_reads;
pub mod settings;
#[cfg(not(target_os = "android"))]
pub mod single_instance;
pub mod sink;
#[cfg(not(target_os = "android"))]
pub mod skin;
#[cfg(target_os = "android")]
pub mod skin {
    pub mod zip;
    pub const WIDE: &str = "wide";
}
#[cfg(not(target_os = "android"))]
pub mod skin_previews;
#[cfg(not(target_os = "android"))]
pub mod soloist;
pub mod sonos;
mod storage;
#[cfg(not(target_os = "android"))]
pub mod system_fonts;
#[cfg(not(target_os = "android"))]
pub mod terminate;
pub mod theme;
#[cfg(not(target_os = "android"))]
pub mod thumbbar;
#[cfg(not(target_os = "android"))]
pub mod ui;
#[cfg(not(target_os = "android"))]
pub mod updates;
pub mod util;
pub mod vis;
#[cfg(not(target_os = "android"))]
pub mod winamp;
#[cfg(not(target_os = "android"))]
pub mod window;
pub mod zeroconf;
