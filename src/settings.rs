//! Masaüstü uygulaması için basit JSON ayar kalıcılığı.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::presets::{DEFAULT_NAME_TEMPLATE, ImageTransformOptions, ProcessOptions, StripMode};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub strip_mode: StripMode,
    pub output_dir: Option<PathBuf>,
    pub name_template: String,
    pub image_ops: ImageTransformOptions,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            strip_mode: StripMode::All,
            output_dir: None,
            name_template: DEFAULT_NAME_TEMPLATE.to_string(),
            image_ops: ImageTransformOptions::default(),
        }
    }
}

impl AppSettings {
    pub fn to_process_options(&self) -> ProcessOptions {
        ProcessOptions {
            strip_mode: self.strip_mode,
            name_template: self.name_template.clone(),
            output_dir: self.output_dir.clone(),
            image_ops: self.image_ops.clone(),
        }
    }
}

pub fn settings_file_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("exifzero").join("settings.json"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
            return Some(PathBuf::from(xdg).join("exifzero").join("settings.json"));
        }
        env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("exifzero")
                .join("settings.json")
        })
    }
}

pub fn load_settings() -> AppSettings {
    settings_file_path()
        .map(|path| load_settings_from(&path))
        .unwrap_or_default()
}

pub fn load_settings_from(path: &Path) -> AppSettings {
    let Ok(content) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    serde_json::from_str(&content).unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let Some(path) = settings_file_path() else {
        return Err("Ayar dosyası konumu belirlenemedi.".to_string());
    };
    save_settings_to(&path, settings)
}

pub fn save_settings_to(path: &Path, settings: &AppSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Ayar klasörü oluşturulamadı ({}): {err}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|err| format!("Ayarlar JSON'a dönüştürülemedi: {err}"))?;
    fs::write(path, json)
        .map_err(|err| format!("Ayarlar kaydedilemedi ({}): {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{OutputFormat, ResizeMode};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_config_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!("exifzero_settings_{label}_{nanos}"))
            .join("settings.json")
    }

    #[test]
    fn settings_round_trip_and_legacy_fallback() {
        let path = temp_config_path("roundtrip");
        let saved = AppSettings {
            strip_mode: StripMode::GpsOnly,
            output_dir: Some(PathBuf::from("/tmp/out")),
            name_template: "{name}_safe".to_string(),
            image_ops: ImageTransformOptions {
                output_format: OutputFormat::Jpeg,
                jpeg_quality: 82,
                target_size_kb: Some(400),
                resize: ResizeMode::MaxLongEdge { max_px: 1920 },
                ..Default::default()
            },
        };
        save_settings_to(&path, &saved).expect("save should succeed");
        let loaded = load_settings_from(&path);
        assert_eq!(loaded, saved);

        // Faz 1 biçimindeki eski settings.json dosyası da sorunsuz yüklenmeli.
        fs::write(
            &path,
            br#"{"strip_mode":"keep_camera_and_date","name_template":"{name}_old"}"#,
        )
        .expect("write legacy");
        let legacy_loaded = load_settings_from(&path);
        assert_eq!(legacy_loaded.strip_mode, StripMode::KeepCameraAndDate);
        assert!(!legacy_loaded.image_ops.is_active());

        fs::write(&path, b"{not valid json").expect("write corrupt");
        assert_eq!(load_settings_from(&path), AppSettings::default());

        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}
