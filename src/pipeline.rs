//! Tüm görsel işleme adımlarını yöneten tek ortak işlem hattı (pipeline).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::exif_stripper;
use crate::presets::{ProcessOptions, ProcessReport, XMP_GPS_ERROR_CODE};

/// Bellek içi görsel baytlarını verilen `ProcessOptions` ile işler.
pub fn process_bytes(
    bytes: &[u8],
    file_name: &str,
    options: &ProcessOptions,
) -> Result<(Vec<u8>, ProcessReport), String> {
    let start = Instant::now();
    let format = exif_stripper::detect_format_from_name(file_name).ok_or_else(|| {
        format!("RAW veya desteklenmeyen formatlarda işlem desteklenmiyor: {file_name}")
    })?;

    let original_size_bytes = bytes.len() as u64;
    let (cleaned_bytes, removed_metadata) =
        exif_stripper::strip_metadata_bytes_with_mode(bytes, format, options.strip_mode)?;

    let output_size_bytes = cleaned_bytes.len() as u64;
    let report = build_report(
        original_size_bytes,
        output_size_bytes,
        start.elapsed().as_millis() as u64,
        removed_metadata,
        options.strip_mode,
        None,
    );

    Ok((cleaned_bytes, report))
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

    let raw_bytes = fs::read(input_path)
        .map_err(|err| format!("Dosya okunamadı ({}): {err}", input_path.display()))?;

    let (cleaned_bytes, report) = process_bytes(&raw_bytes, file_name, options)?;

    if let Some(dir) = options.output_dir.as_deref() {
        fs::create_dir_all(dir)
            .map_err(|err| format!("Çıktı klasörü oluşturulamadı ({}): {err}", dir.display()))?;
    }

    let output_path = exif_stripper::build_output_path(
        input_path,
        options.output_dir.as_deref(),
        &options.name_template,
    );

    fs::write(&output_path, cleaned_bytes).map_err(|err| {
        format!(
            "Temizlenmiş dosya kaydedilemedi ({}): {err}",
            output_path.display()
        )
    })?;

    Ok((output_path, report))
}

/// Bir hata mesajının XMP GPS sızıntı tespiti kaynaklı olup olmadığını kontrol eder.
pub fn is_xmp_gps_error(error_message: &str) -> bool {
    error_message.contains(XMP_GPS_ERROR_CODE)
}

fn build_report(
    original_size_bytes: u64,
    output_size_bytes: u64,
    duration_ms: u64,
    removed_metadata: bool,
    strip_mode: crate::presets::StripMode,
    error_code: Option<String>,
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
        error_code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::StripMode;
    use img_parts::jpeg::{Jpeg, JpegSegment, markers};

    #[test]
    fn process_bytes_reports_size_savings_and_removed_flag() {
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

        assert!(report.removed_metadata);
        assert_eq!(report.original_size_bytes, with_comment.len() as u64);
        assert_eq!(report.output_size_bytes, cleaned.len() as u64);
        assert!(report.saved_bytes > 0);
        assert!(report.saved_percent > 0.0);
        assert_eq!(report.strip_mode, StripMode::All);
        assert!(report.error_code.is_none());
    }

    #[test]
    fn process_bytes_rejects_raw_extension() {
        let err = process_bytes(b"raw", "shot.cr2", &ProcessOptions::default());
        assert!(err.is_err());
    }
}
