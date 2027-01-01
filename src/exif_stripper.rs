//! Kayıpsız ve seçici metadata temizleme iş mantığı modülü.

use std::fs;
use std::path::{Path, PathBuf};

use img_parts::ImageEXIF;
use img_parts::jpeg::{Jpeg, markers};
use img_parts::png::Png;
use img_parts::webp::WebP;

use crate::exif_filter;
use crate::presets::{DEFAULT_NAME_TEMPLATE, StripMode, XMP_GPS_ERROR_CODE};

const PNG_METADATA_CHUNKS: [[u8; 4]; 4] = [*b"eXIf", *b"tEXt", *b"iTXt", *b"zTXt"];
const PNG_TEXT_CHUNKS: [[u8; 4]; 3] = [*b"tEXt", *b"iTXt", *b"zTXt"];
const WEBP_METADATA_CHUNKS: [[u8; 4]; 3] = [*b"EXIF", *b"XMP ", *b"XMP\0"];
const WEBP_XMP_CHUNKS: [[u8; 4]; 2] = [*b"XMP ", *b"XMP\0"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
    WebP,
}

#[derive(Clone, Debug)]
pub struct StripResult {
    pub output_path: PathBuf,
    pub removed_metadata: bool,
    pub message: String,
}

/// Dosya adı veya yolundan desteklenen görsel formatını belirler.
pub fn detect_format_from_name(file_name: &str) -> Option<ImageFormat> {
    let ext = Path::new(file_name).extension()?.to_str()?;
    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "png" => Some(ImageFormat::Png),
        "webp" => Some(ImageFormat::WebP),
        _ => None,
    }
}

pub fn is_strippable(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(detect_format_from_name)
        .is_some()
}

/// Verilen görsel baytlarından tüm metadata bloklarını bellek içinde kayıpsız temizler.
///
/// Geriye dönük uyumluluk için `StripMode::All` kullanır.
pub fn strip_metadata_bytes(bytes: &[u8], format: ImageFormat) -> Result<(Vec<u8>, bool), String> {
    strip_metadata_bytes_with_mode(bytes, format, StripMode::All)
}

/// Verilen görsel baytlarını seçilen `StripMode`'a göre bellek içinde kayıpsız temizler.
pub fn strip_metadata_bytes_with_mode(
    bytes: &[u8],
    format: ImageFormat,
    mode: StripMode,
) -> Result<(Vec<u8>, bool), String> {
    let owned = bytes.to_vec();
    match format {
        ImageFormat::Jpeg => strip_jpeg(owned, mode),
        ImageFormat::Png => strip_png(owned, mode),
        ImageFormat::WebP => strip_webp(owned, mode),
    }
}

pub fn strip_metadata(input_path: &Path) -> Result<StripResult, String> {
    strip_metadata_with_options(input_path, StripMode::All, None, DEFAULT_NAME_TEMPLATE)
}

pub fn strip_metadata_with_options(
    input_path: &Path,
    mode: StripMode,
    output_dir: Option<&Path>,
    name_template: &str,
) -> Result<StripResult, String> {
    let format = input_path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(detect_format_from_name)
        .ok_or_else(|| {
            "RAW veya desteklenmeyen formatlarda kayıpsız temizleme desteklenmiyor.".to_string()
        })?;

    let raw_bytes = fs::read(input_path)
        .map_err(|err| format!("Dosya okunamadı ({}): {err}", input_path.display()))?;

    let (cleaned_bytes, removed_metadata) =
        strip_metadata_bytes_with_mode(&raw_bytes, format, mode)?;

    if let Some(dir) = output_dir {
        fs::create_dir_all(dir)
            .map_err(|err| format!("Çıktı klasörü oluşturulamadı ({}): {err}", dir.display()))?;
    }

    let output_path = build_output_path(input_path, output_dir, name_template);
    fs::write(&output_path, cleaned_bytes).map_err(|err| {
        format!(
            "Temizlenmiş dosya kaydedilemedi ({}): {err}",
            output_path.display()
        )
    })?;

    let message = if removed_metadata {
        format!(
            "Metadata temizlendi ve kaydedildi: {}",
            output_path.display()
        )
    } else {
        format!(
            "Temizlenecek metadata bulunamadı; kopya kaydedildi: {}",
            output_path.display()
        )
    };

    Ok(StripResult {
        output_path,
        removed_metadata,
        message,
    })
}

/// Şablona (`{name}`) ve isteğe bağlı özel çıktı klasörüne göre çakışma korumalı yol üretir.
pub fn build_output_path(input: &Path, output_dir: Option<&Path>, name_template: &str) -> PathBuf {
    build_output_path_with_ext(input, output_dir, name_template, None)
}

/// Şablon, özel çıktı klasörü ve isteğe bağlı yeni uzantı ile çakışma korumalı yol üretir.
pub fn build_output_path_with_ext(
    input: &Path,
    output_dir: Option<&Path>,
    name_template: &str,
    ext_override: Option<&str>,
) -> PathBuf {
    let parent = output_dir
        .or_else(|| input.parent())
        .unwrap_or_else(|| Path::new(""));
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".to_string());
    let ext = ext_override
        .map(|e| e.to_string())
        .or_else(|| input.extension().map(|e| e.to_string_lossy().into_owned()));

    let trimmed = name_template.trim();
    let effective_template = if trimmed.is_empty() {
        DEFAULT_NAME_TEMPLATE
    } else {
        trimmed
    };

    let base_name = sanitize_file_stem(&effective_template.replace("{name}", &stem));
    let safe_base = if base_name.is_empty() {
        format!("{stem}_clean")
    } else {
        base_name
    };

    let make_candidate = |suffix: &str| {
        let file_name = match &ext {
            Some(e) if !e.is_empty() => format!("{safe_base}{suffix}.{e}"),
            _ => format!("{safe_base}{suffix}"),
        };
        parent.join(file_name)
    };

    let initial = make_candidate("");
    if !initial.exists() {
        return initial;
    }

    let mut counter: usize = 1;
    loop {
        let candidate = make_candidate(&format!("_{counter}"));
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}

/// Dosyada XMP/IPTC/metin blokları içinde GPS sızıntısı varsa hata döndürür.
pub fn ensure_no_xmp_gps(bytes: &[u8], format: ImageFormat) -> Result<(), String> {
    let has_leak = match format {
        ImageFormat::Jpeg => Jpeg::from_bytes(bytes.to_vec().into())
            .ok()
            .is_some_and(|jpeg| {
                jpeg.segments().iter().any(|seg| {
                    matches!(seg.marker(), markers::APP1 | markers::APP13)
                        && !seg.contents().starts_with(b"Exif\0\0")
                        && exif_filter::has_gps_in_xmp_bytes(seg.contents())
                })
            }),
        ImageFormat::Png => Png::from_bytes(bytes.to_vec().into())
            .ok()
            .is_some_and(|png| {
                png.chunks().iter().any(|chunk| {
                    PNG_TEXT_CHUNKS.contains(&chunk.kind())
                        && exif_filter::has_gps_in_xmp_bytes(chunk.contents())
                })
            }),
        ImageFormat::WebP => WebP::from_bytes(bytes.to_vec().into())
            .ok()
            .is_some_and(|webp| {
                webp.chunks().iter().any(|chunk| {
                    if !WEBP_XMP_CHUNKS.contains(&chunk.id()) {
                        return false;
                    }
                    match chunk.content() {
                        img_parts::riff::RiffContent::Data(data) => {
                            exif_filter::has_gps_in_xmp_bytes(data)
                        }
                        img_parts::riff::RiffContent::List { .. } => false,
                    }
                })
            }),
    };

    if has_leak {
        Err(xmp_gps_error())
    } else {
        Ok(())
    }
}

/// Görsel baytlarından ICC renk profilini ve EXIF bloğunu ayrıştırır.
pub fn extract_icc_and_exif(
    bytes: &[u8],
    format: ImageFormat,
) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    use img_parts::ImageICC;

    match format {
        ImageFormat::Jpeg => Jpeg::from_bytes(bytes.to_vec().into())
            .map(|jpeg| {
                (
                    jpeg.icc_profile().map(|b| b.to_vec()),
                    jpeg.exif().map(|b| b.to_vec()),
                )
            })
            .unwrap_or((None, None)),
        ImageFormat::Png => Png::from_bytes(bytes.to_vec().into())
            .map(|png| {
                let icc = png.icc_profile().map(|b| b.to_vec());
                let exif = png.chunk_by_type(*b"eXIf").map(|c| c.contents().to_vec());
                (icc, exif)
            })
            .unwrap_or((None, None)),
        ImageFormat::WebP => WebP::from_bytes(bytes.to_vec().into())
            .map(|webp| {
                (
                    webp.icc_profile().map(|b| b.to_vec()),
                    webp.exif().map(|b| b.to_vec()),
                )
            })
            .unwrap_or((None, None)),
    }
}

/// Yeniden encode edilmiş görsel baytlarına ICC renk profili ve filtrelenmiş EXIF bloğunu geri yazar.
pub fn inject_icc_and_exif(
    bytes: &[u8],
    format: ImageFormat,
    icc: Option<&[u8]>,
    exif: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    use img_parts::ImageICC;

    if icc.is_none() && exif.is_none() {
        return Ok(bytes.to_vec());
    }

    match format {
        ImageFormat::Jpeg => {
            let mut jpeg = Jpeg::from_bytes(bytes.to_vec().into())
                .map_err(|err| format!("JPEG yeniden ayrıştırılamadı: {err}"))?;
            if let Some(profile) = icc {
                jpeg.set_icc_profile(Some(profile.to_vec().into()));
            }
            if let Some(exif_data) = exif {
                jpeg.set_exif(Some(exif_data.to_vec().into()));
            }
            let mut out = Vec::new();
            jpeg.encoder()
                .write_to(&mut out)
                .map_err(|err| format!("JPEG yeniden yazılamadı: {err}"))?;
            Ok(out)
        }
        ImageFormat::Png => {
            let mut png = Png::from_bytes(bytes.to_vec().into())
                .map_err(|err| format!("PNG yeniden ayrıştırılamadı: {err}"))?;
            if let Some(profile) = icc {
                png.set_icc_profile(Some(profile.to_vec().into()));
            }
            if let Some(exif_data) = exif {
                png.chunks_mut().retain(|c| c.kind() != *b"eXIf");
                png.set_exif(Some(exif_data.to_vec().into()));
            }
            let mut out = Vec::new();
            png.encoder()
                .write_to(&mut out)
                .map_err(|err| format!("PNG yeniden yazılamadı: {err}"))?;
            Ok(out)
        }
        ImageFormat::WebP => {
            let mut webp = WebP::from_bytes(bytes.to_vec().into())
                .map_err(|err| format!("WebP yeniden ayrıştırılamadı: {err}"))?;
            if let Some(profile) = icc {
                webp.set_icc_profile(Some(profile.to_vec().into()));
            }
            if let Some(exif_data) = exif {
                webp.set_exif(Some(exif_data.to_vec().into()));
            }
            let mut out = Vec::new();
            webp.encoder()
                .write_to(&mut out)
                .map_err(|err| format!("WebP yeniden yazılamadı: {err}"))?;
            Ok(out)
        }
    }
}

/// Dosya adı şablonundan yol ayırıcı ve güvensiz karakterleri temizler.
fn sanitize_file_stem(raw: &str) -> String {
    raw.chars()
        .filter(|ch| {
            !matches!(
                ch,
                '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
            )
        })
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .to_string()
}

/// Verilen girdi dosya adı ve şablon için örnek çıktı adı döndürür (UI önizleme).
pub fn preview_output_name(input_name: &str, name_template: &str) -> String {
    let path = Path::new(input_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "foto".to_string());
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    let trimmed = name_template.trim();
    let template = if trimmed.is_empty() {
        DEFAULT_NAME_TEMPLATE
    } else {
        trimmed
    };
    let safe_base = sanitize_file_stem(&template.replace("{name}", &stem));
    let final_base = if safe_base.is_empty() {
        format!("{stem}_clean")
    } else {
        safe_base
    };
    match ext {
        Some(e) if !e.is_empty() => format!("{final_base}.{e}"),
        _ => final_base,
    }
}

fn xmp_gps_error() -> String {
    format!(
        "[{XMP_GPS_ERROR_CODE}] XMP/metin bloğunda GPS konum verisi tespit edildi. \
         Sızıntıyı önlemek için 'Tümünü Sil' modunu kullanın."
    )
}

fn strip_jpeg(bytes: Vec<u8>, mode: StripMode) -> Result<(Vec<u8>, bool), String> {
    let mut jpeg =
        Jpeg::from_bytes(bytes.into()).map_err(|err| format!("JPEG ayrıştırılamadı: {err}"))?;

    let mut removed = false;

    match mode {
        StripMode::All => {
            if jpeg.exif().is_some() {
                jpeg.set_exif(None);
                removed = true;
            }
            let before_segments = jpeg.segments().len();
            jpeg.segments_mut().retain(|seg| {
                !matches!(seg.marker(), markers::APP1 | markers::APP13 | markers::COM)
            });
            removed |= jpeg.segments().len() != before_segments;
        }
        StripMode::GpsOnly => {
            // XMP/IPTC segmentlerinde GPS sızıntısı kontrolü
            let has_xmp_gps = jpeg.segments().iter().any(|seg| {
                matches!(seg.marker(), markers::APP1 | markers::APP13)
                    && !seg.contents().starts_with(b"Exif\0\0")
                    && exif_filter::has_gps_in_xmp_bytes(seg.contents())
            });
            if has_xmp_gps {
                return Err(xmp_gps_error());
            }

            if let Some(exif_bytes) = jpeg.exif() {
                let (filtered, changed) =
                    exif_filter::filter_exif_payload(&exif_bytes, StripMode::GpsOnly)
                        .map_err(|err| format!("EXIF seçici temizlenemedi: {err}"))?;
                if changed {
                    if filtered.is_empty() {
                        jpeg.set_exif(None);
                    } else {
                        jpeg.set_exif(Some(filtered.into()));
                    }
                    removed = true;
                }
            }
        }
        StripMode::KeepCameraAndDate => {
            let filtered_exif = match jpeg.exif() {
                Some(exif_bytes) => {
                    let (filtered, changed) =
                        exif_filter::filter_exif_payload(&exif_bytes, StripMode::KeepCameraAndDate)
                            .map_err(|err| format!("EXIF seçici temizlenemedi: {err}"))?;
                    removed |= changed;
                    if filtered.is_empty() {
                        None
                    } else {
                        Some(filtered)
                    }
                }
                None => None,
            };

            let before_segments = jpeg.segments().len();
            jpeg.segments_mut().retain(|seg| {
                !matches!(seg.marker(), markers::APP1 | markers::APP13 | markers::COM)
            });
            removed |= jpeg.segments().len() != before_segments;

            if let Some(kept) = filtered_exif {
                jpeg.set_exif(Some(kept.into()));
            }
        }
    }

    let mut out = Vec::new();
    jpeg.encoder()
        .write_to(&mut out)
        .map_err(|err| format!("JPEG yazılamadı: {err}"))?;

    Ok((out, removed))
}

fn strip_png(bytes: Vec<u8>, mode: StripMode) -> Result<(Vec<u8>, bool), String> {
    let mut png =
        Png::from_bytes(bytes.into()).map_err(|err| format!("PNG ayrıştırılamadı: {err}"))?;

    let mut removed = false;

    match mode {
        StripMode::All => {
            let before_chunks = png.chunks().len();
            png.chunks_mut()
                .retain(|chunk| !PNG_METADATA_CHUNKS.contains(&chunk.kind()));
            removed = png.chunks().len() != before_chunks;
        }
        StripMode::GpsOnly => {
            let has_text_gps = png.chunks().iter().any(|chunk| {
                PNG_TEXT_CHUNKS.contains(&chunk.kind())
                    && exif_filter::has_gps_in_xmp_bytes(chunk.contents())
            });
            if has_text_gps {
                return Err(xmp_gps_error());
            }

            let mut updated_exif: Option<Vec<u8>> = None;
            let mut drop_exif = false;
            if let Some(exif_chunk) = png.chunk_by_type(*b"eXIf") {
                let (filtered, changed) =
                    exif_filter::filter_exif_payload(exif_chunk.contents(), StripMode::GpsOnly)
                        .map_err(|err| format!("PNG EXIF seçici temizlenemedi: {err}"))?;
                if changed {
                    removed = true;
                    if filtered.is_empty() {
                        drop_exif = true;
                    } else {
                        updated_exif = Some(filtered);
                    }
                }
            }

            if drop_exif {
                png.chunks_mut().retain(|chunk| chunk.kind() != *b"eXIf");
            } else if let Some(filtered) = updated_exif {
                png.chunks_mut().retain(|chunk| chunk.kind() != *b"eXIf");
                png.set_exif(Some(filtered.into()));
            }
        }
        StripMode::KeepCameraAndDate => {
            let mut updated_exif: Option<Vec<u8>> = None;
            if let Some(exif_chunk) = png.chunk_by_type(*b"eXIf") {
                let (filtered, changed) = exif_filter::filter_exif_payload(
                    exif_chunk.contents(),
                    StripMode::KeepCameraAndDate,
                )
                .map_err(|err| format!("PNG EXIF seçici temizlenemedi: {err}"))?;
                removed |= changed;
                if !filtered.is_empty() {
                    updated_exif = Some(filtered);
                }
            }

            let before_chunks = png.chunks().len();
            png.chunks_mut()
                .retain(|chunk| !PNG_METADATA_CHUNKS.contains(&chunk.kind()));
            removed |= png.chunks().len() != before_chunks;

            if let Some(filtered) = updated_exif {
                png.set_exif(Some(filtered.into()));
            }
        }
    }

    let mut out = Vec::new();
    png.encoder()
        .write_to(&mut out)
        .map_err(|err| format!("PNG yazılamadı: {err}"))?;

    Ok((out, removed))
}

fn strip_webp(bytes: Vec<u8>, mode: StripMode) -> Result<(Vec<u8>, bool), String> {
    let mut webp =
        WebP::from_bytes(bytes.into()).map_err(|err| format!("WebP ayrıştırılamadı: {err}"))?;

    let mut removed = false;

    match mode {
        StripMode::All => {
            if webp.exif().is_some() {
                webp.set_exif(None);
                removed = true;
            }
            let before_chunks = webp.chunks().len();
            webp.chunks_mut()
                .retain(|chunk| !WEBP_METADATA_CHUNKS.contains(&chunk.id()));
            removed |= webp.chunks().len() != before_chunks;
        }
        StripMode::GpsOnly => {
            let has_xmp_gps = webp.chunks().iter().any(|chunk| {
                if !WEBP_XMP_CHUNKS.contains(&chunk.id()) {
                    return false;
                }
                match chunk.content() {
                    img_parts::riff::RiffContent::Data(bytes) => {
                        exif_filter::has_gps_in_xmp_bytes(bytes)
                    }
                    img_parts::riff::RiffContent::List { .. } => false,
                }
            });
            if has_xmp_gps {
                return Err(xmp_gps_error());
            }

            if let Some(exif_bytes) = webp.exif() {
                let (filtered, changed) =
                    exif_filter::filter_exif_payload(&exif_bytes, StripMode::GpsOnly)
                        .map_err(|err| format!("WebP EXIF seçici temizlenemedi: {err}"))?;
                if changed {
                    if filtered.is_empty() {
                        webp.set_exif(None);
                    } else {
                        webp.set_exif(Some(filtered.into()));
                    }
                    removed = true;
                }
            }
        }
        StripMode::KeepCameraAndDate => {
            let filtered_exif = match webp.exif() {
                Some(exif_bytes) => {
                    let (filtered, changed) =
                        exif_filter::filter_exif_payload(&exif_bytes, StripMode::KeepCameraAndDate)
                            .map_err(|err| format!("WebP EXIF seçici temizlenemedi: {err}"))?;
                    removed |= changed;
                    if filtered.is_empty() {
                        None
                    } else {
                        Some(filtered)
                    }
                }
                None => None,
            };

            let before_chunks = webp.chunks().len();
            webp.chunks_mut()
                .retain(|chunk| !WEBP_METADATA_CHUNKS.contains(&chunk.id()));
            removed |= webp.chunks().len() != before_chunks;

            if let Some(kept) = filtered_exif {
                webp.set_exif(Some(kept.into()));
            }
        }
    }

    let mut out = Vec::new();
    webp.encoder()
        .write_to(&mut out)
        .map_err(|err| format!("WebP yazılamadı: {err}"))?;

    Ok((out, removed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use img_parts::jpeg::JpegSegment;
    use img_parts::png::PngChunk;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn create_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("exif_cleaner_{label}_{nanos}"));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn minimal_jpeg_bytes() -> Vec<u8> {
        vec![
            0xFF, 0xD8, // SOI
            0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, // SOS
            0x00, 0xFF, 0xD9, // scan + EOI
        ]
    }

    fn minimal_png_bytes() -> Vec<u8> {
        vec![
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, // signature
            0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D', b'R', // IHDR
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
            0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60,
            0x82,
        ]
    }

    #[test]
    fn detect_format_from_name_parses_supported_and_unsupported() {
        assert_eq!(detect_format_from_name("a.jpg"), Some(ImageFormat::Jpeg));
        assert_eq!(detect_format_from_name("a.JPEG"), Some(ImageFormat::Jpeg));
        assert_eq!(
            detect_format_from_name("dir/sub/photo.png"),
            Some(ImageFormat::Png)
        );
        assert_eq!(detect_format_from_name("a.WEBP"), Some(ImageFormat::WebP));

        assert_eq!(detect_format_from_name("a.cr2"), None);
        assert_eq!(detect_format_from_name("a.tiff"), None);
        assert_eq!(detect_format_from_name("noext"), None);
        assert_eq!(detect_format_from_name("jpg"), None);
    }

    #[test]
    fn strip_metadata_bytes_returns_err_on_invalid_bytes() {
        let garbage = b"not an image";
        assert!(strip_metadata_bytes(garbage, ImageFormat::Jpeg).is_err());
        assert!(strip_metadata_bytes(garbage, ImageFormat::Png).is_err());
        assert!(strip_metadata_bytes(garbage, ImageFormat::WebP).is_err());
    }

    #[test]
    fn is_strippable_accepts_only_supported_extensions() {
        for name in [
            "a.jpg", "a.JPG", "a.jpeg", "a.JPEG", "a.png", "a.PNG", "a.webp", "a.WEBP",
        ] {
            assert!(
                is_strippable(Path::new(name)),
                "expected strippable: {name}"
            );
        }

        for name in [
            "a.cr2", "a.NEF", "a.arw", "a.dng", "a.tiff", "a.gif", "a.txt", "noext",
        ] {
            assert!(
                !is_strippable(Path::new(name)),
                "unexpectedly strippable: {name}"
            );
        }
    }

    #[test]
    fn build_output_path_supports_template_custom_dir_and_collisions() {
        let temp_dir = create_temp_dir("collision");
        let custom_dir = temp_dir.join("out");
        let _ = fs::create_dir_all(&custom_dir);
        let input = temp_dir.join("photo.jpg");

        let first = build_output_path(&input, None, "{name}_clean");
        assert_eq!(first, temp_dir.join("photo_clean.jpg"));

        assert!(fs::write(&first, b"1").is_ok());
        let second = build_output_path(&input, None, "{name}_clean");
        assert_eq!(second, temp_dir.join("photo_clean_1.jpg"));

        assert!(fs::write(&second, b"2").is_ok());
        let third = build_output_path(&input, None, "{name}_clean");
        assert_eq!(third, temp_dir.join("photo_clean_2.jpg"));

        let custom = build_output_path(&input, Some(&custom_dir), "../{name}_safe");
        assert_eq!(custom, custom_dir.join("photo_safe.jpg"));

        let fallback = build_output_path(&input, None, "   ");
        assert_eq!(fallback, temp_dir.join("photo_clean_2.jpg"));

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn gps_only_errors_on_jpeg_with_xmp_gps() {
        let mut jpeg = Jpeg::from_bytes(minimal_jpeg_bytes().into()).expect("valid jpeg");
        jpeg.segments_mut().insert(
            0,
            JpegSegment::new_with_contents(
                markers::APP1,
                b"http://ns.adobe.com/xap/1.0/\0<rdf exif:GPSLatitude=\"41,0N\"/>"
                    .to_vec()
                    .into(),
            ),
        );
        let mut raw = Vec::new();
        jpeg.encoder().write_to(&mut raw).expect("encode jpeg");

        let err = strip_metadata_bytes_with_mode(&raw, ImageFormat::Jpeg, StripMode::GpsOnly)
            .expect_err("expected XMP GPS error");
        assert!(err.contains(XMP_GPS_ERROR_CODE));
    }

    #[test]
    fn gps_only_errors_on_png_with_text_gps() {
        let mut png = Png::from_bytes(minimal_png_bytes().into()).expect("valid png");
        png.chunks_mut().insert(
            1,
            PngChunk::new(
                *b"iTXt",
                b"XML:com.adobe.xmp\0\0\0\0\0exif:GPSLongitude=28.9"
                    .to_vec()
                    .into(),
            ),
        );
        let mut raw = Vec::new();
        png.encoder().write_to(&mut raw).expect("encode png");

        let err = strip_metadata_bytes_with_mode(&raw, ImageFormat::Png, StripMode::GpsOnly)
            .expect_err("expected XMP GPS error");
        assert!(err.contains(XMP_GPS_ERROR_CODE));
    }

    #[test]
    fn strip_metadata_rejects_raw_and_unsupported_extensions() {
        for name in ["photo.cr2", "photo.NEF", "photo.tiff", "notes.txt"] {
            let result = strip_metadata(Path::new(name));
            assert!(result.is_err(), "expected Err for {name}");
        }
    }
}
