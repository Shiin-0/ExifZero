//! Tüm görsel işleme adımlarını yöneten tek ortak işlem hattı (pipeline).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use image::GenericImageView;

use crate::ai_enhance;
use crate::ai_models;
use crate::exif_filter;
use crate::exif_stripper;
use crate::image_ops;
use crate::presets::{ProcessOptions, ProcessReport, StripMode, XMP_GPS_ERROR_CODE};

/// Bellek içi görsel baytlarını verilen `ProcessOptions` ile işler.
///
/// Görsel dönüşüm/format değişikliği kapalıysa Faz 1 **kayıpsız** yolunu kullanır.
pub fn process_bytes(
    bytes: &[u8],
    file_name: &str,
    options: &ProcessOptions,
) -> Result<(Vec<u8>, ProcessReport), String> {
    process_bytes_with_budget(
        bytes,
        file_name,
        options,
        ai_models::DEFAULT_DESKTOP_MAX_OUTPUT_PIXELS,
    )
}

/// Mobil/kısıtlı bellek ortamları için açık AI piksel bütçesiyle bellek içi işleme yapar.
pub fn process_bytes_with_budget(
    bytes: &[u8],
    file_name: &str,
    options: &ProcessOptions,
    max_ai_output_pixels: u64,
) -> Result<(Vec<u8>, ProcessReport), String> {
    let start = Instant::now();
    let input_format = exif_stripper::detect_format_from_name(file_name).ok_or_else(|| {
        format!("RAW veya desteklenmeyen formatlarda işlem desteklenmiyor: {file_name}")
    })?;

    let original_size_bytes = bytes.len() as u64;
    let target_format = image_ops::resolve_output_format(input_format, options.image_ops.output_format);
    let format_changed = target_format != input_format;

    if !options.image_ops.is_active() && !format_changed {
        let (cleaned_bytes, removed_metadata) =
            exif_stripper::strip_metadata_bytes_with_mode(bytes, input_format, options.strip_mode)?;
        let output_size_bytes = cleaned_bytes.len() as u64;
        let report = build_report(
            original_size_bytes,
            output_size_bytes,
            start.elapsed().as_millis() as u64,
            removed_metadata,
            options.strip_mode,
            false,
            None,
            None,
            true,
            None,
        );
        return Ok((cleaned_bytes, report));
    }

    // GpsOnly modunda yeniden encode öncesi de XMP/IPTC GPS sızıntı kontrolü yapılır.
    if options.strip_mode == StripMode::GpsOnly {
        exif_stripper::ensure_no_xmp_gps(bytes, input_format)?;
    }

    let (icc_profile, source_exif) = exif_stripper::extract_icc_and_exif(bytes, input_format);
    let orientation = source_exif
        .as_deref()
        .and_then(exif_filter::read_orientation);

    let mut img = image_ops::decode_image(bytes, input_format)?;
    img = image_ops::apply_orientation(img, orientation);
    img = image_ops::apply_transforms(img, &options.image_ops.adjustments);

    if options.image_ops.ai.enabled {
        let model_path = resolve_ai_model_path(&options.image_ops.ai)?;
        img = ai_enhance::enhance_image_with_model(
            &img,
            &model_path,
            options.image_ops.ai.scale_factor,
            options.image_ops.ai.tile_size,
            ai_models::DEFAULT_TILE_OVERLAP,
            max_ai_output_pixels,
        )?;
    }

    img = image_ops::resize_image(img, options.image_ops.resize)?;
    img = image_ops::apply_adjustments(img, &options.image_ops.adjustments);

    let (out_w, out_h) = img.dimensions();
    let (encoded_bytes, target_size_missed) = image_ops::encode_image(
        &img,
        target_format,
        options.image_ops.jpeg_quality,
        options.image_ops.target_size_kb,
    )?;

    let (filtered_exif, removed_metadata) = match options.strip_mode {
        StripMode::All => (None, source_exif.is_some()),
        StripMode::GpsOnly | StripMode::KeepCameraAndDate => match source_exif.as_deref() {
            Some(raw_exif) => {
                let (filtered, changed) =
                    exif_filter::filter_exif_payload(raw_exif, options.strip_mode)
                        .map_err(|err| format!("EXIF seçici temizlenemedi: {err}"))?;
                if filtered.is_empty() {
                    (None, changed)
                } else {
                    let normalized = exif_filter::normalize_orientation_to_one(&filtered)
                        .map_err(|err| format!("EXIF yön bilgisi güncellenemedi: {err}"))?;
                    (Some(normalized), changed)
                }
            }
            None => (None, false),
        },
    };

    let final_bytes = exif_stripper::inject_icc_and_exif(
        &encoded_bytes,
        target_format,
        icc_profile.as_deref(),
        filtered_exif.as_deref(),
    )?;

    let warning = target_size_missed.then(|| {
        format!(
            "Hedef boyuta ({} KB) ulaşılamadı; en düşük kalitede kaydedildi.",
            options.image_ops.target_size_kb.unwrap_or(0)
        )
    });

    let output_size_bytes = final_bytes.len() as u64;
    let report = build_report(
        original_size_bytes,
        output_size_bytes,
        start.elapsed().as_millis() as u64,
        removed_metadata,
        options.strip_mode,
        target_size_missed,
        Some(out_w),
        Some(out_h),
        false,
        warning,
    );

    Ok((final_bytes, report))
}

/// Dosya sistemindeki görseli işleyip yeni kopyayı (orijinale dokunmadan) kaydeder.
pub fn process_file(
    input_path: &Path,
    options: &ProcessOptions,
) -> Result<(PathBuf, ProcessReport), String> {
    let file_name = input_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("Geçersiz dosya adı: {}", input_path.display()))?;

    let input_format = exif_stripper::detect_format_from_name(file_name).ok_or_else(|| {
        format!("RAW veya desteklenmeyen formatlarda işlem desteklenmiyor: {file_name}")
    })?;
    let target_format = image_ops::resolve_output_format(input_format, options.image_ops.output_format);
    let ext_override = (target_format != input_format).then(|| image_ops::output_extension_for(target_format));

    let raw_bytes = fs::read(input_path)
        .map_err(|err| format!("Dosya okunamadı ({}): {err}", input_path.display()))?;

    let (cleaned_bytes, report) = process_bytes(&raw_bytes, file_name, options)?;

    if let Some(dir) = options.output_dir.as_deref() {
        fs::create_dir_all(dir)
            .map_err(|err| format!("Çıktı klasörü oluşturulamadı ({}): {err}", dir.display()))?;
    }

    let output_path = exif_stripper::build_output_path_with_ext(
        input_path,
        options.output_dir.as_deref(),
        &options.name_template,
        ext_override,
    );

    fs::write(&output_path, cleaned_bytes).map_err(|err| {
        format!(
            "İşlenmiş dosya kaydedilemedi ({}): {err}",
            output_path.display()
        )
    })?;

    Ok((output_path, report))
}

/// Dosya yolundan okuyup verilen hedef yola doğrudan yazar (Android büyük/AI işlerinde OOM koruması).
pub fn process_file_to_path(
    input_path: &Path,
    output_path: &Path,
    options: &ProcessOptions,
    max_ai_output_pixels: u64,
) -> Result<ProcessReport, String> {
    let file_name = input_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("Geçersiz dosya adı: {}", input_path.display()))?;

    let raw_bytes = fs::read(input_path)
        .map_err(|err| format!("Dosya okunamadı ({}): {err}", input_path.display()))?;

    let (output_bytes, report) =
        process_bytes_with_budget(&raw_bytes, file_name, options, max_ai_output_pixels)?;

    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| {
            format!("Çıktı klasörü oluşturulamadı ({}): {err}", parent.display())
        })?;
    }

    fs::write(output_path, output_bytes).map_err(|err| {
        format!(
            "İşlenmiş dosya kaydedilemedi ({}): {err}",
            output_path.display()
        )
    })?;

    Ok(report)
}

fn resolve_ai_model_path(ai: &crate::presets::AiEnhanceOptions) -> Result<PathBuf, String> {
    if !ai_enhance::is_ai_compiled() {
        return Err(
            "Bu sürüm ultra hafif Standart sürümdür (AI kapalı). \
             AI iyileştirme için AI Edition (--features ai) derlemesini kullanın."
                .to_string(),
        );
    }

    if let Some(custom) = &ai.custom_model_path {
        if custom.is_file() {
            return Ok(custom.clone());
        }
        return Err(format!("Seçili özel model bulunamadı: {}", custom.display()));
    }

    let model_id = ai
        .model_id
        .as_deref()
        .ok_or_else(|| "AI modeli seçilmedi.".to_string())?;
    let spec = ai_models::default_model_catalog()
        .into_iter()
        .find(|m| m.id == model_id)
        .ok_or_else(|| format!("Bilinmeyen AI modeli: {model_id}"))?;
    let dir = ai_models::models_dir()
        .ok_or_else(|| "Yerel model önbellek klasörü belirlenemedi.".to_string())?;
    let candidate = dir.join(&spec.file_name);
    if !candidate.is_file() {
        return Err(format!(
            "'{}' modeli yüklü değil. AI sekmesinden yerel .onnx dosyasını içe aktarın.",
            spec.name
        ));
    }
    Ok(candidate)
}

/// Bir hata mesajının XMP GPS sızıntı tespiti kaynaklı olup olmadığını kontrol eder.
pub fn is_xmp_gps_error(error_message: &str) -> bool {
    error_message.contains(XMP_GPS_ERROR_CODE)
}

#[allow(clippy::too_many_arguments)]
fn build_report(
    original_size_bytes: u64,
    output_size_bytes: u64,
    duration_ms: u64,
    removed_metadata: bool,
    strip_mode: StripMode,
    target_size_missed: bool,
    output_width: Option<u32>,
    output_height: Option<u32>,
    used_lossless_path: bool,
    warning: Option<String>,
) -> ProcessReport {
    let saved_bytes = original_size_bytes as i64 - output_size_bytes as i64;
    let saved_percent = if original_size_bytes == 0 {
        0.0
    } else {
        (saved_bytes as f32 / original_size_bytes as f32) * 100.0
    };

    ProcessReport {
        original_size_bytes,
        output_size_bytes,
        saved_bytes,
        saved_percent,
        duration_ms,
        removed_metadata,
        strip_mode,
        error_code: None,
        target_size_missed,
        output_width,
        output_height,
        used_lossless_path,
        warning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exif_stripper::ImageFormat;
    use crate::presets::{ImageTransformOptions, OutputFormat, ResizeMode};
    use img_parts::jpeg::{Jpeg, JpegSegment, markers};

    #[test]
    fn process_bytes_uses_lossless_path_when_image_ops_inactive() {
        let minimal = vec![
            0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0x00, 0xFF,
            0xD9,
        ];
        let mut jpeg = Jpeg::from_bytes(minimal.into()).expect("valid jpeg");
        jpeg.segments_mut().insert(
            0,
            JpegSegment::new_with_contents(markers::COM, vec![b'x'; 256].into()),
        );
        let mut with_comment = Vec::new();
        jpeg.encoder().write_to(&mut with_comment).expect("encode");

        let (cleaned, report) = process_bytes(
            &with_comment,
            "photo.jpg",
            &ProcessOptions {
                strip_mode: StripMode::All,
                ..Default::default()
            },
        )
        .expect("process should succeed");

        assert!(report.used_lossless_path);
        assert!(report.removed_metadata);
        assert_eq!(report.original_size_bytes, with_comment.len() as u64);
        assert_eq!(report.output_size_bytes, cleaned.len() as u64);
        assert!(report.saved_bytes > 0);
        assert!(report.saved_percent > 0.0);
        assert_eq!(report.strip_mode, StripMode::All);
        assert!(report.error_code.is_none());
    }

    #[test]
    fn process_bytes_reencodes_and_resizes_when_image_ops_active() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(200, 100, |x, y| {
            image::Rgb([(x % 255) as u8, (y % 255) as u8, 128])
        }));
        let (png_bytes, _) =
            image_ops::encode_image(&img, ImageFormat::Png, 85, None).expect("encode png");

        let opts = ProcessOptions {
            strip_mode: StripMode::All,
            image_ops: ImageTransformOptions {
                output_format: OutputFormat::Jpeg,
                jpeg_quality: 80,
                resize: ResizeMode::MaxLongEdge { max_px: 100 },
                ..Default::default()
            },
            ..Default::default()
        };

        let (out_bytes, report) = process_bytes(&png_bytes, "pic.png", &opts).expect("process");
        assert!(!report.used_lossless_path);
        assert_eq!(report.output_width, Some(100));
        assert_eq!(report.output_height, Some(50));
        assert!(!out_bytes.is_empty());
    }

    #[test]
    fn process_bytes_rejects_raw_extension() {
        let err = process_bytes(b"raw", "shot.cr2", &ProcessOptions::default());
        assert!(err.is_err());
    }
}
