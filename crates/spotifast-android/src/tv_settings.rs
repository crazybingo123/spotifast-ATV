//! Android-TV-only settings stored in `filesDir/tv_settings.json`.
//!
//! Kept outside `src/settings.rs` so upstream's `check-new-settings.py` guard
//! stays green and desktop settings schemas remain unchanged.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TvRenderScale {
    P720,
    #[default]
    P1080,
    Native,
}

impl TvRenderScale {
    pub fn dimensions(self, native_w: u32, native_h: u32) -> (u32, u32) {
        match self {
            TvRenderScale::P720 => (1280, 720),
            TvRenderScale::P1080 => (1920, 1080),
            TvRenderScale::Native => (native_w.max(640), native_h.max(360)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TvSettings {
    /// Automatically enter full-screen MilkDrop after idle timeout. OFF by default.
    pub milkdrop_idle_auto_enter: bool,
    /// Idle delay in seconds when `milkdrop_idle_auto_enter` is enabled.
    pub milkdrop_idle_seconds: u32,
    /// Surface render resolution (`P1080` default; hardware-upscaled to 4K on Shield).
    pub milkdrop_render_scale: TvRenderScale,
    /// Target frame rate cap for MilkDrop.
    pub milkdrop_fps_cap: u32,
    /// Automatically skip presets that fail to compile or sustain < 25 fps.
    pub milkdrop_auto_skip_slow_presets: bool,
    /// Denylist of preset filenames flagged slow by the frame-time watchdog.
    pub milkdrop_slow_presets: Vec<String>,
    /// User fine-tuning audio-sync offset in ms on top of base sink lag.
    pub visualizer_audio_offset_ms: i32,
    /// Verified filesystem path for `spotify:local:` files on Shield/USB storage.
    pub local_files_path: Option<String>,
}

impl Default for TvSettings {
    fn default() -> Self {
        Self {
            milkdrop_idle_auto_enter: false,
            milkdrop_idle_seconds: 20,
            milkdrop_render_scale: TvRenderScale::P1080,
            milkdrop_fps_cap: 60,
            milkdrop_auto_skip_slow_presets: true,
            milkdrop_slow_presets: Vec::new(),
            visualizer_audio_offset_ms: 0,
            local_files_path: None,
        }
    }
}

impl TvSettings {
    pub const FILE_NAME: &'static str = "tv_settings.json";

    pub fn load(files_dir: &Path) -> Self {
        let path = files_dir.join(Self::FILE_NAME);
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save(&self, files_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(files_dir)?;
        let path = files_dir.join(Self::FILE_NAME);
        let tmp = files_dir.join(".tv_settings.json.tmp");
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_idle_auto_enter_off_and_1080p() {
        let s = TvSettings::default();
        assert!(!s.milkdrop_idle_auto_enter);
        assert_eq!(s.milkdrop_idle_seconds, 20);
        assert_eq!(s.milkdrop_render_scale, TvRenderScale::P1080);
        assert_eq!(s.milkdrop_fps_cap, 60);
        assert!(s.milkdrop_auto_skip_slow_presets);
    }

    #[test]
    fn round_trips_and_stays_backward_compatible() {
        let dir = std::env::temp_dir().join(format!(
            "spotifast-tv-settings-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = TvSettings::default();
        s.milkdrop_idle_auto_enter = true;
        s.visualizer_audio_offset_ms = -35;
        s.milkdrop_slow_presets.push("heavy.milk".to_string());
        s.save(&dir).unwrap();

        let loaded = TvSettings::load(&dir);
        assert_eq!(loaded, s);

        // Partial older JSON deserializes with safe defaults for missing fields.
        let partial: TvSettings = serde_json::from_str(r#"{"milkdrop_fps_cap":30}"#).unwrap();
        assert_eq!(partial.milkdrop_fps_cap, 30);
        assert!(!partial.milkdrop_idle_auto_enter);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
