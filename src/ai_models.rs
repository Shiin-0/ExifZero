//! AI model kataloğu, yerel önbellek/SHA-256 doğrulama, karo (tile) planlayıcı
//! ve OOM piksel bütçesi koruması.
//!
//! Bu modül **hem Standart hem AI Edition** derlemelerinde kullanılabilir; harici
//! ONNX Runtime bağımlılığı taşımaz.

use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use image::{DynamicImage, GenericImageView};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DEFAULT_DESKTOP_MAX_OUTPUT_PIXELS: u64 = 64_000_000;
pub const DEFAULT_MOBILE_MAX_OUTPUT_PIXELS: u64 = 36_000_000;
pub const DEFAULT_TILE_OVERLAP: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiTask {
    Upscale,
    LowLight,
    Denoise,
}

impl AiTask {
    pub fn label(self) -> &'static str {
        match self {
            Self::Upscale => "Büyütme (Upscale)",
            Self::LowLight => "Düşük Işık",
            Self::Denoise => "Gürültü Azaltma",
        }
    }
}

/// Katalogdaki bir hafif açık kaynak ONNX modelinin tanımı.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiModelSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub task: AiTask,
    pub scale_factor: u32,
    pub approx_size_mb: f32,
    pub file_name: String,
    pub source_url: String,
    /// Boşsa henüz sabitlenmiş manifest özeti yoktur; yerel `.onnx` içe aktarma desteklenir.
    pub sha256: Option<String>,
    pub recommended_tile_size: u32,
}

/// Kullanıcının yerel önbelleğinde bulunan `.onnx` dosyası.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledModel {
    pub file_name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub catalog_id: Option<String>,
}

/// Örtüşen karo (tile) koordinatları.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Varsayılan hafif açık kaynak ONNX model kataloğu.
pub fn default_model_catalog() -> Vec<AiModelSpec> {
    vec![
        AiModelSpec {
            id: "clear_reality_v1_4x".to_string(),
            name: "4x ClearReality V1 (SPAN)".to_string(),
            description: "Ultra hafif, hızlı ve doğal doku koruyan genel amaçlı 4× büyütme."
                .to_string(),
            task: AiTask::Upscale,
            scale_factor: 4,
            approx_size_mb: 1.7,
            file_name: "4x_clear_reality_v1.onnx".to_string(),
            source_url: "https://huggingface.co/huggingworld/onnx-image-models".to_string(),
            sha256: None,
            recommended_tile_size: 256,
        },
        AiModelSpec {
            id: "zero_dce_pp".to_string(),
            name: "Zero-DCE++".to_string(),
            description: "Çok küçük, karanlık fotoğrafları doğal biçimde aydınlatan 1× model."
                .to_string(),
            task: AiTask::LowLight,
            scale_factor: 1,
            approx_size_mb: 1.5,
            file_name: "zero_dce_pp.onnx".to_string(),
            source_url: "https://huggingface.co/AXERA-TECH/LowLightImageEnhancement".to_string(),
            sha256: None,
            recommended_tile_size: 512,
        },
        AiModelSpec {
            id: "realesr_general_x4v3".to_string(),
            name: "RealESR-General WDN x4v3".to_string(),
            description: "Kompakt, hafif gürültü azaltmalı dengeli 4× fotoğraf büyütme.".to_string(),
            task: AiTask::Denoise,
            scale_factor: 4,
            approx_size_mb: 4.9,
            file_name: "realesr_general_wdn_x4v3.onnx".to_string(),
            source_url: "https://huggingface.co/huggingworld/onnx-image-models".to_string(),
            sha256: None,
            recommended_tile_size: 256,
        },
        AiModelSpec {
            id: "purephoto_realplksr_4x".to_string(),
            name: "4x PurePhoto RealPLKSR".to_string(),
            description: "Portre ve gerçek fotoğraflar için yüksek kaliteli opsiyonel 4× model."
                .to_string(),
            task: AiTask::Upscale,
            scale_factor: 4,
            approx_size_mb: 29.9,
            file_name: "4x_purephoto_realplksr.onnx".to_string(),
            source_url: "https://huggingface.co/huggingworld/onnx-image-models".to_string(),
            sha256: None,
            recommended_tile_size: 256,
        },
    ]
}

/// Platforma uygun yerel model önbellek dizinini döndürür.
pub fn models_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env::var_os("LOCALAPPDATA")
            .or_else(|| env::var_os("APPDATA"))
            .map(|dir| PathBuf::from(dir).join("exifzero").join("models"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = env::var_os("XDG_DATA_HOME") {
            return Some(PathBuf::from(xdg).join("exifzero").join("models"));
        }
        env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("exifzero")
                .join("models")
        })
    }
}

/// Verilen klasördeki `.onnx` modellerini listeler.
pub fn list_installed_models(dir: &Path) -> Vec<InstalledModel> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let catalog = default_model_catalog();
    let mut out = Vec::new();

    for entry in read_dir.flatten() {
        let path = entry.path();
        let is_onnx = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("onnx"));
        if !path.is_file() || !is_onnx {
            continue;
        }
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let catalog_id = catalog
            .iter()
            .find(|spec| spec.file_name.eq_ignore_ascii_case(&file_name))
            .map(|spec| spec.id.clone());

        out.push(InstalledModel {
            file_name,
            path,
            size_bytes,
            catalog_id,
        });
    }

    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    out
}

/// Yerel bir `.onnx` dosyasını model önbelleğine kopyalar (ağ bağlantısı gerekmez).
pub fn import_local_model(
    src: &Path,
    dst_dir: &Path,
    custom_name: Option<&str>,
) -> Result<PathBuf, String> {
    if !src.is_file() {
        return Err(format!("Model dosyası bulunamadı: {}", src.display()));
    }
    let is_onnx = src
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("onnx"));
    if !is_onnx {
        return Err("Yalnızca .onnx uzantılı model dosyaları içe aktarılabilir.".to_string());
    }

    fs::create_dir_all(dst_dir)
        .map_err(|err| format!("Model klasörü oluşturulamadı ({}): {err}", dst_dir.display()))?;

    let raw_name = custom_name
        .map(str::to_string)
        .or_else(|| src.file_name().map(|n| n.to_string_lossy().into_owned()))
        .ok_or_else(|| "Model dosya adı belirlenemedi.".to_string())?;
    let safe_name = raw_name
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect::<String>();
    let final_name = if safe_name.to_ascii_lowercase().ends_with(".onnx") {
        safe_name
    } else {
        format!("{safe_name}.onnx")
    };

    let dst = dst_dir.join(final_name);
    fs::copy(src, &dst).map_err(|err| format!("Model kopyalanamadı: {err}"))?;
    Ok(dst)
}

/// Kurulu bir model dosyasını önbellekten siler.
pub fn delete_installed_model(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    fs::remove_file(path).map_err(|err| format!("Model silinemedi ({}): {err}", path.display()))
}

/// Dosyanın küçük harf hex SHA-256 özetini hesaplar.
pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|err| format!("Dosya açılamadı ({}): {err}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let read = file
            .read(&mut buf)
            .map_err(|err| format!("Dosya okunamadı ({}): {err}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Dosyanın SHA-256 özetini beklenen hex değerle karşılaştırır.
pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<bool, String> {
    let actual = compute_file_sha256(path)?;
    Ok(actual.eq_ignore_ascii_case(expected_hex.trim()))
}

/// 4× büyütme veya büyük görsellerde bellek taşmasını (OOM) önleyen piksel bütçesi kontrolü.
pub fn check_ai_pixel_budget(
    width: u32,
    height: u32,
    scale_factor: u32,
    max_output_pixels: u64,
) -> Result<(), String> {
    let scale = scale_factor.max(1) as u64;
    let out_w = (width as u64).saturating_mul(scale);
    let out_h = (height as u64).saturating_mul(scale);
    let total = out_w.saturating_mul(out_h);
    if total > max_output_pixels {
        let out_mp = total as f64 / 1_000_000.0;
        let cap_mp = max_output_pixels as f64 / 1_000_000.0;
        return Err(format!(
            "AI çıktısı ({out_w}×{out_h}, {out_mp:.1} MP) güvenli bellek sınırını ({cap_mp:.0} MP) aşıyor. \
             Önce görüntüyü yeniden boyutlandırın veya 1× model seçin."
        ));
    }
    Ok(())
}

/// Görseli örtüşen karolara (tile) böler.
pub fn plan_tiles(img_w: u32, img_h: u32, tile_size: u32, overlap: u32) -> Vec<TileRect> {
    if img_w == 0 || img_h == 0 {
        return Vec::new();
    }
    let tile = tile_size.max(32);
    let safe_overlap = overlap.min(tile / 2);
    let step = tile.saturating_sub(safe_overlap).max(1);

    let mut tiles = Vec::new();
    let mut y = 0u32;
    loop {
        let h = tile.min(img_h.saturating_sub(y));
        let mut x = 0u32;
        loop {
            let w = tile.min(img_w.saturating_sub(x));
            tiles.push(TileRect {
                x,
                y,
                width: w,
                height: h,
            });
            if x + w >= img_w {
                break;
            }
            x = x.saturating_add(step);
        }
        if y + h >= img_h {
            break;
        }
        y = y.saturating_add(step);
    }
    tiles
}

/// Karo birleştirme sırasında örtüşen kenarlarda dikiş izini önleyen ağırlık (`0.0..=1.0`).
pub fn blend_weight(
    local_x: u32,
    local_y: u32,
    rect: TileRect,
    img_w: u32,
    img_h: u32,
    overlap: u32,
) -> f32 {
    if overlap == 0 {
        return 1.0;
    }
    let ov = overlap as f32;
    let mut wx = 1.0f32;
    let mut wy = 1.0f32;

    if rect.x > 0 && local_x < overlap {
        wx = wx.min((local_x as f32 + 1.0) / (ov + 1.0));
    }
    if rect.x + rect.width < img_w && local_x + overlap >= rect.width {
        let dist = rect.width.saturating_sub(local_x) as f32;
        wx = wx.min(dist / (ov + 1.0));
    }
    if rect.y > 0 && local_y < overlap {
        wy = wy.min((local_y as f32 + 1.0) / (ov + 1.0));
    }
    if rect.y + rect.height < img_h && local_y + overlap >= rect.height {
        let dist = rect.height.saturating_sub(local_y) as f32;
        wy = wy.min(dist / (ov + 1.0));
    }

    (wx * wy).clamp(0.01, 1.0)
}

/// Karo bölgesini `[1, 3, H, W]` NCHW `f32` (`0.0..=1.0`) tensör dilimine dönüştürür.
pub fn image_tile_to_nchw_f32(img: &DynamicImage, rect: TileRect) -> Vec<f32> {
    let rgba = img.to_rgba8();
    let plane = (rect.width as usize) * (rect.height as usize);
    let mut tensor = vec![0.0f32; 3 * plane];
    let (img_w, img_h) = img.dimensions();

    for ly in 0..rect.height {
        let sy = (rect.y + ly).min(img_h.saturating_sub(1));
        for lx in 0..rect.width {
            let sx = (rect.x + lx).min(img_w.saturating_sub(1));
            let px = rgba.get_pixel(sx, sy);
            let idx = (ly as usize) * (rect.width as usize) + (lx as usize);
            tensor[idx] = px[0] as f32 / 255.0;
            tensor[plane + idx] = px[1] as f32 / 255.0;
            tensor[2 * plane + idx] = px[2] as f32 / 255.0;
        }
    }

    tensor
}

/// `[1, 3, H, W]` NCHW `f32` (`0.0..=1.0`) model çıktısını opak RGBA bayt dizisine dönüştürür.
pub fn nchw_f32_to_tile_rgba(data: &[f32], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let plane = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "Çıktı karo boyutu taşması.".to_string())?;
    let expected = plane
        .checked_mul(3)
        .ok_or_else(|| "Çıktı tensör boyutu taşması.".to_string())?;
    if data.len() < expected {
        return Err(format!(
            "Model çıktı boyutu beklenenden küçük: {} < {}",
            data.len(),
            expected
        ));
    }

    let mut rgba = vec![255u8; plane * 4];
    for idx in 0..plane {
        let r = (data[idx].clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (data[plane + idx].clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (data[2 * plane + idx].clamp(0.0, 1.0) * 255.0).round() as u8;
        let out = idx * 4;
        rgba[out] = r;
        rgba[out + 1] = g;
        rgba[out + 2] = b;
        rgba[out + 3] = 255;
    }

    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("exifzero_ai_{label}_{nanos}"));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn catalog_contains_lightweight_priority_models() {
        let catalog = default_model_catalog();
        assert_eq!(catalog.len(), 4);
        assert_eq!(catalog[0].id, "clear_reality_v1_4x");
        assert!(catalog[0].approx_size_mb < 2.0);
        assert_eq!(catalog[1].id, "zero_dce_pp");
        assert_eq!(catalog[1].scale_factor, 1);
    }

    #[test]
    fn plan_tiles_covers_entire_image_with_overlap() {
        let tiles = plan_tiles(530, 300, 256, 16);
        assert!(tiles.len() >= 4);
        let max_x = tiles.iter().map(|t| t.x + t.width).max().unwrap_or(0);
        let max_y = tiles.iter().map(|t| t.y + t.height).max().unwrap_or(0);
        assert_eq!(max_x, 530);
        assert_eq!(max_y, 300);
        assert_eq!(plan_tiles(100, 80, 256, 16).len(), 1);
    }

    #[test]
    fn blend_weight_feathers_only_interior_seams() {
        let rect = TileRect {
            x: 0,
            y: 0,
            width: 100,
            height: 100,
        };
        // Görüntünün dış sol kenarı tam ağırlıkta kalır.
        assert!((blend_weight(0, 50, rect, 200, 100, 16) - 1.0).abs() < 0.001);
        // Sağdaki örtüşen kenar yumuşatılır (< 1.0).
        assert!(blend_weight(99, 50, rect, 200, 100, 16) < 0.2);
    }

    #[test]
    fn nchw_round_trip_preserves_rgb_pixels() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(4, 3, |x, y| {
            image::Rgb([(x * 60) as u8, (y * 80) as u8, 150])
        }));
        let rect = TileRect {
            x: 0,
            y: 0,
            width: 4,
            height: 3,
        };
        let tensor = image_tile_to_nchw_f32(&img, rect);
        let rgba = nchw_f32_to_tile_rgba(&tensor, 4, 3).expect("convert back");
        assert_eq!(rgba.len(), 4 * 3 * 4);
        assert_eq!(&rgba[0..4], &[0, 0, 150, 255]);
        assert_eq!(&rgba[4..8], &[60, 0, 150, 255]);
    }

    #[test]
    fn check_ai_pixel_budget_enforces_limit() {
        assert!(check_ai_pixel_budget(1000, 1000, 4, DEFAULT_MOBILE_MAX_OUTPUT_PIXELS).is_ok());
        assert!(check_ai_pixel_budget(4000, 3000, 4, DEFAULT_MOBILE_MAX_OUTPUT_PIXELS).is_err());
    }

    #[test]
    fn import_list_verify_and_delete_local_model() {
        let dir = temp_dir("models");
        let src = dir.join("sample.onnx");
        let cache = dir.join("cache");
        fs::write(&src, b"onnx-fake-bytes").expect("write sample");

        let imported = import_local_model(&src, &cache, None).expect("import");
        assert!(imported.exists());

        let installed = list_installed_models(&cache);
        assert_eq!(installed.len(), 1);

        let digest = compute_file_sha256(&imported).expect("hash");
        assert!(verify_file_sha256(&imported, &digest).expect("verify ok"));
        assert!(!verify_file_sha256(&imported, "0000").expect("verify fail"));

        delete_installed_model(&imported).expect("delete");
        assert!(list_installed_models(&cache).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
