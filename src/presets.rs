//! Hazır işlem profilleri, ayar şeması ve rapor veri tipleri.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const DEFAULT_NAME_TEMPLATE: &str = "{name}_clean";
pub const XMP_GPS_ERROR_CODE: &str = "XMP_GPS_DETECTED";
pub const DEFAULT_JPEG_QUALITY: u8 = 85;
pub const MIN_JPEG_QUALITY: u8 = 15;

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

/// Hedef görsel çıktı formatı.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    #[default]
    Keep,
    Jpeg,
    Png,
    WebP,
}

impl OutputFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Keep => "Aynı Format",
            Self::Jpeg => "JPEG",
            Self::Png => "PNG",
            Self::WebP => "WebP (kayıpsız)",
        }
    }

    pub fn all_variants() -> [Self; 4] {
        [Self::Keep, Self::Jpeg, Self::Png, Self::WebP]
    }
}

/// Yeniden boyutlandırma modu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ResizeMode {
    #[default]
    None,
    MaxLongEdge {
        max_px: u32,
    },
    Percent {
        percent: f32,
    },
    Exact {
        width: u32,
        height: u32,
        keep_aspect: bool,
    },
}

impl ResizeMode {
    pub fn is_active(&self) -> bool {
        match *self {
            Self::None => false,
            Self::MaxLongEdge { max_px } => max_px > 0,
            Self::Percent { percent } => percent > 0.0 && (percent - 100.0).abs() > 0.05,
            Self::Exact { width, height, .. } => width > 0 && height > 0,
        }
    }
}

/// Oran tabanlı merkez kırpma seçenekleri.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CropAspect {
    #[default]
    Original,
    Square1x1,
    Portrait4x5,
    Landscape16x9,
    Standard4x3,
    Classic3x2,
}

impl CropAspect {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Orijinal",
            Self::Square1x1 => "1:1",
            Self::Portrait4x5 => "4:5",
            Self::Landscape16x9 => "16:9",
            Self::Standard4x3 => "4:3",
            Self::Classic3x2 => "3:2",
        }
    }

    pub fn ratio(self) -> Option<(u32, u32)> {
        match self {
            Self::Original => None,
            Self::Square1x1 => Some((1, 1)),
            Self::Portrait4x5 => Some((4, 5)),
            Self::Landscape16x9 => Some((16, 9)),
            Self::Standard4x3 => Some((4, 3)),
            Self::Classic3x2 => Some((3, 2)),
        }
    }

    pub fn all_variants() -> [Self; 6] {
        [
            Self::Original,
            Self::Square1x1,
            Self::Portrait4x5,
            Self::Landscape16x9,
            Self::Standard4x3,
            Self::Classic3x2,
        ]
    }
}

/// 90° adımlı görsel döndürme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rotation {
    #[default]
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl Rotation {
    pub fn rotate_left(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg270,
            Self::Deg90 => Self::Deg0,
            Self::Deg180 => Self::Deg90,
            Self::Deg270 => Self::Deg180,
        }
    }

    pub fn rotate_right(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg90,
            Self::Deg90 => Self::Deg180,
            Self::Deg180 => Self::Deg270,
            Self::Deg270 => Self::Deg0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Deg0 => "0°",
            Self::Deg90 => "90°",
            Self::Deg180 => "180°",
            Self::Deg270 => "270°",
        }
    }
}

/// Temel görsel ayarlamalar ve geometrik dönüşümler.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjustments {
    /// `-100.0 ..= 100.0`
    pub brightness: f32,
    /// `-100.0 ..= 100.0`
    pub contrast: f32,
    /// `-100.0 ..= 100.0`
    pub saturation: f32,
    /// `0.0 ..= 100.0`
    pub sharpen: f32,
    pub rotation: Rotation,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub crop_aspect: CropAspect,
}

impl Adjustments {
    pub fn has_transforms(&self) -> bool {
        self.rotation != Rotation::Deg0
            || self.flip_horizontal
            || self.flip_vertical
            || self.crop_aspect != CropAspect::Original
    }

    pub fn has_color_adjustments(&self) -> bool {
        self.brightness.abs() > 0.05
            || self.contrast.abs() > 0.05
            || self.saturation.abs() > 0.05
            || self.sharpen.abs() > 0.05
    }

    pub fn is_active(&self) -> bool {
        self.has_transforms() || self.has_color_adjustments()
    }
}

fn default_jpeg_quality() -> u8 {
    DEFAULT_JPEG_QUALITY
}

fn default_ai_tile_size() -> u32 {
    256
}

fn default_ai_scale_factor() -> u32 {
    4
}

/// İsteğe bağlı hafif AI iyileştirme ayarları.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiEnhanceOptions {
    pub enabled: bool,
    pub model_id: Option<String>,
    pub custom_model_path: Option<PathBuf>,
    #[serde(default = "default_ai_tile_size")]
    pub tile_size: u32,
    #[serde(default = "default_ai_scale_factor")]
    pub scale_factor: u32,
}

impl Default for AiEnhanceOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            model_id: Some("clear_reality_v1_4x".to_string()),
            custom_model_path: None,
            tile_size: default_ai_tile_size(),
            scale_factor: default_ai_scale_factor(),
        }
    }
}

/// Faz 2 & Faz 3 yeniden boyutlandırma, format/sıkıştırma, temel görsel ayarlar ve opsiyonel AI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageTransformOptions {
    pub output_format: OutputFormat,
    #[serde(default = "default_jpeg_quality")]
    pub jpeg_quality: u8,
    pub target_size_kb: Option<u32>,
    pub resize: ResizeMode,
    pub adjustments: Adjustments,
    pub ai: AiEnhanceOptions,
}

impl Default for ImageTransformOptions {
    fn default() -> Self {
        Self {
            output_format: OutputFormat::Keep,
            jpeg_quality: DEFAULT_JPEG_QUALITY,
            target_size_kb: None,
            resize: ResizeMode::None,
            adjustments: Adjustments::default(),
            ai: AiEnhanceOptions::default(),
        }
    }
}

impl ImageTransformOptions {
    /// Herhangi bir yeniden encode gerektiren görsel işlem/dönüşüm veya AI aktif mi?
    ///
    /// Hepsi kapalıysa varsayılan **kayıpsız** EXIF temizleme yolu kullanılır.
    pub fn is_active(&self) -> bool {
        self.output_format != OutputFormat::Keep
            || self.target_size_kb.is_some()
            || self.resize.is_active()
            || self.adjustments.is_active()
            || self.ai.enabled
    }
}

/// Tüm platformların paylaştığı işlem ayarları.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessOptions {
    pub strip_mode: StripMode,
    pub name_template: String,
    pub output_dir: Option<PathBuf>,
    pub image_ops: ImageTransformOptions,
}

impl Default for ProcessOptions {
    fn default() -> Self {
        Self {
            strip_mode: StripMode::All,
            name_template: DEFAULT_NAME_TEMPLATE.to_string(),
            output_dir: None,
            image_ops: ImageTransformOptions::default(),
        }
    }
}

/// İşlem sonrası boyut, tasarruf ve süre raporu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessReport {
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub saved_bytes: i64,
    pub saved_percent: f32,
    pub duration_ms: u64,
    pub removed_metadata: bool,
    pub strip_mode: StripMode,
    pub error_code: Option<String>,
    pub target_size_missed: bool,
    pub output_width: Option<u32>,
    pub output_height: Option<u32>,
    pub used_lossless_path: bool,
    pub warning: Option<String>,
}

impl Default for ProcessReport {
    fn default() -> Self {
        Self {
            original_size_bytes: 0,
            output_size_bytes: 0,
            saved_bytes: 0,
            saved_percent: 0.0,
            duration_ms: 0,
            removed_metadata: false,
            strip_mode: StripMode::All,
            error_code: None,
            target_size_missed: false,
            output_width: None,
            output_height: None,
            used_lossless_path: true,
            warning: None,
        }
    }
}

/// Kullanıcıya sunulan hazır işlem profili.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub strip_mode: StripMode,
    pub image_ops: ImageTransformOptions,
}

/// Faz 1 ve Faz 2 için varsayılan hazır profiller.
pub fn default_presets() -> Vec<Preset> {
    vec![
        Preset {
            id: "all".to_string(),
            name: "Kayıpsız Arşiv".to_string(),
            description: "Tüm EXIF, XMP, IPTC ve yorum bloklarını siler; ICC profilini korur."
                .to_string(),
            strip_mode: StripMode::All,
            image_ops: ImageTransformOptions::default(),
        },
        Preset {
            id: "gps_only".to_string(),
            name: "Sadece GPS Sil".to_string(),
            description:
                "Yalnızca GPS konum verilerini temizler; kamera ve çekim bilgilerini korur."
                    .to_string(),
            strip_mode: StripMode::GpsOnly,
            image_ops: ImageTransformOptions::default(),
        },
        Preset {
            id: "keep_camera_date".to_string(),
            name: "Kamera & Tarih Koru".to_string(),
            description:
                "Kamera, lens, pozlama ve tarihi korur; GPS, seri no, yorum ve XMP/IPTC siler."
                    .to_string(),
            strip_mode: StripMode::KeepCameraAndDate,
            image_ops: ImageTransformOptions::default(),
        },
        Preset {
            id: "social_media".to_string(),
            name: "Sosyal Medya (2048px)".to_string(),
            description: "En uzun kenarı 2048px yapar, JPEG %85 sıkıştırır ve GPS'i siler."
                .to_string(),
            strip_mode: StripMode::GpsOnly,
            image_ops: ImageTransformOptions {
                output_format: OutputFormat::Jpeg,
                jpeg_quality: 85,
                target_size_kb: None,
                resize: ResizeMode::MaxLongEdge { max_px: 2048 },
                adjustments: Adjustments::default(),
                ai: AiEnhanceOptions::default(),
            },
        },
        Preset {
            id: "email_500kb".to_string(),
            name: "E-posta (maks 500 KB)".to_string(),
            description: "1920px sınırı, tüm metadata temizleme ve 500 KB hedef JPEG boyutu."
                .to_string(),
            strip_mode: StripMode::All,
            image_ops: ImageTransformOptions {
                output_format: OutputFormat::Jpeg,
                jpeg_quality: 85,
                target_size_kb: Some(500),
                resize: ResizeMode::MaxLongEdge { max_px: 1920 },
                adjustments: Adjustments::default(),
                ai: AiEnhanceOptions::default(),
            },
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
        assert!(!opts.image_ops.is_active());
    }

    #[test]
    fn phase1_json_deserializes_with_default_image_ops() {
        let legacy = r#"{"strip_mode":"gps_only","name_template":"{name}_safe"}"#;
        let parsed: ProcessOptions = serde_json::from_str(legacy).expect("deserialize legacy");
        assert_eq!(parsed.strip_mode, StripMode::GpsOnly);
        assert_eq!(parsed.name_template, "{name}_safe");
        assert!(!parsed.image_ops.is_active());
    }

    #[test]
    fn process_options_round_trips_json() {
        let opts = ProcessOptions {
            strip_mode: StripMode::KeepCameraAndDate,
            name_template: "{name}_safe".to_string(),
            output_dir: None,
            image_ops: ImageTransformOptions {
                output_format: OutputFormat::Jpeg,
                jpeg_quality: 80,
                target_size_kb: Some(500),
                resize: ResizeMode::MaxLongEdge { max_px: 2048 },
                adjustments: Adjustments {
                    brightness: 10.0,
                    contrast: -5.0,
                    saturation: 15.0,
                    sharpen: 25.0,
                    rotation: Rotation::Deg90,
                    flip_horizontal: true,
                    flip_vertical: false,
                    crop_aspect: CropAspect::Square1x1,
                },
                ..Default::default()
            },
        };
        let json = serde_json::to_string(&opts).expect("serialize");
        let parsed: ProcessOptions = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, opts);
    }

    #[test]
    fn default_presets_include_lossless_and_optimized_profiles() {
        let presets = default_presets();
        assert_eq!(presets.len(), 5);
        assert!(!presets[0].image_ops.is_active());
        assert!(presets[3].image_ops.is_active());
        assert_eq!(presets[4].image_ops.target_size_kb, Some(500));
    }
}
