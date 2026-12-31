//! Hazır işlem profilleri, ayar şeması ve rapor veri tipleri.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const DEFAULT_NAME_TEMPLATE: &str = "{name}_clean";
pub const XMP_GPS_ERROR_CODE: &str = "XMP_GPS_DETECTED";

/// Kayıpsız metadata temizleme modu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StripMode {
    /// Tüm EXIF, XMP, IPTC ve yorum bloklarını siler (ICC korunur).
    #[default]
    All,
    /// Yalnızca GPS etiketlerini siler; kamera ve tarih bilgilerini korur.
    GpsOnly,
    /// Yalnızca temel kamera, çekim ve tarih etiketlerini korur; diğer her şeyi siler.
    KeepCameraAndDate,
}

impl StripMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Tümünü Sil",
            Self::GpsOnly => "Sadece GPS Sil",
            Self::KeepCameraAndDate => "Kamera & Tarih Koru",
        }
    }

    pub fn all_variants() -> [Self; 3] {
        [Self::All, Self::GpsOnly, Self::KeepCameraAndDate]
    }
}

/// Tüm platformların paylaştığı işlem ayarları.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessOptions {
    pub strip_mode: StripMode,
    pub name_template: String,
    pub output_dir: Option<PathBuf>,
}

impl Default for ProcessOptions {
    fn default() -> Self {
        Self {
            strip_mode: StripMode::All,
            name_template: DEFAULT_NAME_TEMPLATE.to_string(),
            output_dir: None,
        }
    }
}

/// İşlem sonrası boyut, tasarruf ve süre raporu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProcessReport {
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub saved_bytes: i64,
    pub saved_percent: f32,
    pub duration_ms: u64,
    pub removed_metadata: bool,
    pub strip_mode: StripMode,
    pub error_code: Option<String>,
}

/// Kullanıcıya sunulan hazır işlem profili.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub strip_mode: StripMode,
}

/// Faz 1 için varsayılan hazır profiller.
pub fn default_presets() -> Vec<Preset> {
    vec![
        Preset {
            id: "all".to_string(),
            name: "Kayıpsız Tümü".to_string(),
            description: "Tüm EXIF, XMP, IPTC ve yorum bloklarını siler; ICC profilini korur."
                .to_string(),
            strip_mode: StripMode::All,
        },
        Preset {
            id: "gps_only".to_string(),
            name: "Sadece GPS Sil".to_string(),
            description:
                "Yalnızca GPS konum verilerini temizler; kamera ve çekim bilgilerini korur."
                    .to_string(),
            strip_mode: StripMode::GpsOnly,
        },
        Preset {
            id: "keep_camera_date".to_string(),
            name: "Kamera & Tarih Koru".to_string(),
            description:
                "Kamera, lens, pozlama ve tarihi korur; GPS, seri no, yorum ve XMP/IPTC siler."
                    .to_string(),
            strip_mode: StripMode::KeepCameraAndDate,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_options_use_lossless_all_and_clean_template() {
        let opts = ProcessOptions::default();
        assert_eq!(opts.strip_mode, StripMode::All);
        assert_eq!(opts.name_template, "{name}_clean");
        assert!(opts.output_dir.is_none());
    }

    #[test]
    fn process_options_round_trips_json() {
        let opts = ProcessOptions {
            strip_mode: StripMode::KeepCameraAndDate,
            name_template: "{name}_safe".to_string(),
            output_dir: None,
        };
        let json = serde_json::to_string(&opts).expect("serialize");
        let parsed: ProcessOptions = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, opts);
    }

    #[test]
    fn default_presets_cover_all_strip_modes() {
        let presets = default_presets();
        assert_eq!(presets.len(), 3);
        assert_eq!(presets[0].strip_mode, StripMode::All);
        assert_eq!(presets[1].strip_mode, StripMode::GpsOnly);
        assert_eq!(presets[2].strip_mode, StripMode::KeepCameraAndDate);
    }
}
