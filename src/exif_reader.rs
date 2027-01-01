//! EXIF ve metadata okuma iş mantığı modülü.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use exif::{Exif, In, Rational, Tag, Value};

const RAW_EXTENSIONS: [&str; 7] = ["cr2", "nef", "arw", "dng", "orf", "raf", "rw2"];
const RAW_WARNING_MESSAGE: &str = "RAW dosyası — salt okunur, metadata temizleme desteklenmiyor.";

#[derive(Clone, Debug, Default)]
pub struct PhotoMetadata {
    pub file_name: String,
    /// Dosya yolu. Bellek içi (`read_metadata_from_bytes`) veya Android gibi dosya yolu
    /// bulunmayan ortamlarda boş (`PathBuf::new()`) bırakılır.
    pub file_path: PathBuf,
    pub file_size_bytes: u64,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub iso: Option<String>,
    pub shutter_speed: Option<String>,
    pub aperture: Option<String>,
    pub focal_length: Option<String>,
    pub date_taken: Option<String>,
    pub gps_coords: Option<(f64, f64)>,
    pub is_raw: bool,
    pub has_exif: bool,
    pub raw_warning: Option<String>,
}

/// Verilen ham baytlardan dosya sistemine dokunmadan EXIF verilerini okur.
///
/// Bellek içi kullanımda `file_path` alanı boş (`PathBuf::new()`) bırakılır.
pub fn read_metadata_from_bytes(bytes: &[u8], file_name: &str) -> Result<PhotoMetadata, String> {
    let is_raw = is_raw_extension(Path::new(file_name));

    let mut metadata = PhotoMetadata {
        file_name: file_name.to_string(),
        file_path: PathBuf::new(),
        file_size_bytes: bytes.len() as u64,
        is_raw,
        raw_warning: is_raw.then(|| RAW_WARNING_MESSAGE.to_string()),
        ..Default::default()
    };

    let mut cursor = Cursor::new(bytes);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut cursor) else {
        return Ok(metadata);
    };

    metadata.has_exif = true;
    metadata.camera_make = read_display_field(&exif, Tag::Make);
    metadata.camera_model = read_display_field(&exif, Tag::Model);
    metadata.lens_model = read_display_field(&exif, Tag::LensModel);
    metadata.iso = read_display_field(&exif, Tag::PhotographicSensitivity);
    metadata.shutter_speed = read_display_field(&exif, Tag::ExposureTime);
    metadata.aperture = read_display_field(&exif, Tag::FNumber);
    metadata.focal_length = read_display_field(&exif, Tag::FocalLength);
    metadata.date_taken = read_display_field(&exif, Tag::DateTimeOriginal)
        .or_else(|| read_display_field(&exif, Tag::DateTime));
    metadata.gps_coords = extract_gps_coords(&exif);

    Ok(metadata)
}

pub fn read_metadata(path: &Path) -> Result<PhotoMetadata, String> {
    let bytes =
        fs::read(path).map_err(|err| format!("Dosya okunamadı ({}): {err}", path.display()))?;

    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut metadata = read_metadata_from_bytes(&bytes, &file_name)?;
    metadata.file_path = path.to_path_buf();
    metadata.file_size_bytes = bytes.len() as u64;

    Ok(metadata)
}

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let size = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if size < MB {
        format!("{:.1} KB", size / KB)
    } else if size < GB {
        format!("{:.2} MB", size / MB)
    } else {
        format!("{:.2} GB", size / GB)
    }
}

fn is_raw_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| RAW_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn read_display_field(exif: &Exif, tag: Tag) -> Option<String> {
    let field = exif.get_field(tag, In::PRIMARY)?;
    let raw = field.display_value().with_unit(exif).to_string();
    let cleaned = raw.trim().trim_matches('"').trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

fn extract_gps_coords(exif: &Exif) -> Option<(f64, f64)> {
    let lat_dms = read_gps_dms(exif, Tag::GPSLatitude)?;
    let lat_ref = read_display_field(exif, Tag::GPSLatitudeRef)?;
    let lon_dms = read_gps_dms(exif, Tag::GPSLongitude)?;
    let lon_ref = read_display_field(exif, Tag::GPSLongitudeRef)?;

    let lat = dms_to_decimal(lat_dms.0, lat_dms.1, lat_dms.2, &lat_ref)?;
    let lon = dms_to_decimal(lon_dms.0, lon_dms.1, lon_dms.2, &lon_ref)?;
    Some((lat, lon))
}

fn read_gps_dms(exif: &Exif, tag: Tag) -> Option<(f64, f64, f64)> {
    let field = exif.get_field(tag, In::PRIMARY)?;
    let Value::Rational(values) = &field.value else {
        return None;
    };
    if values.len() < 3 {
        return None;
    }

    let deg = rational_to_f64(values[0])?;
    let min = rational_to_f64(values[1])?;
    let sec = rational_to_f64(values[2])?;
    Some((deg, min, sec))
}

fn rational_to_f64(r: Rational) -> Option<f64> {
    if r.denom == 0 {
        return None;
    }
    let val = r.num as f64 / r.denom as f64;
    val.is_finite().then_some(val)
}

fn dms_to_decimal(deg: f64, min: f64, sec: f64, reference: &str) -> Option<f64> {
    if !deg.is_finite() || !min.is_finite() || !sec.is_finite() {
        return None;
    }
    let decimal = deg + (min / 60.0) + (sec / 3600.0);
    match reference.trim().to_ascii_uppercase().as_str() {
        "N" | "E" => Some(decimal),
        "S" | "W" => Some(-decimal),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_metadata_returns_err_for_missing_file() {
        let missing = Path::new("/tmp/exif_cleaner_nonexistent_file_123456.jpg");
        assert!(read_metadata(missing).is_err());
    }

    #[test]
    fn read_metadata_from_bytes_handles_invalid_bytes() {
        let fake_bytes = b"not a valid image with exif data";
        let result = read_metadata_from_bytes(fake_bytes, "broken.jpg");
        assert!(result.is_ok());

        if let Ok(meta) = result {
            assert_eq!(meta.file_name, "broken.jpg");
            assert!(meta.file_path.as_os_str().is_empty());
            assert_eq!(meta.file_size_bytes, fake_bytes.len() as u64);
            assert!(!meta.has_exif);
            assert!(!meta.is_raw);
            assert!(meta.raw_warning.is_none());
        }
    }

    #[test]
    fn read_metadata_from_bytes_detects_raw_extension() {
        let raw = read_metadata_from_bytes(b"fake raw", "IMG_001.CR2");
        assert!(raw.is_ok());
        if let Ok(meta) = raw {
            assert!(meta.is_raw);
            assert!(meta.raw_warning.is_some());
            assert!(!meta.has_exif);
        }

        let jpg = read_metadata_from_bytes(b"fake jpg", "photo.jpg");
        assert!(jpg.is_ok());
        if let Ok(meta) = jpg {
            assert!(!meta.is_raw);
            assert!(meta.raw_warning.is_none());
        }
    }

    #[test]
    fn raw_extension_detection_is_case_insensitive() {
        for raw_name in [
            "photo.cr2",
            "photo.CR2",
            "photo.Nef",
            "photo.ARW",
            "photo.dng",
            "photo.ORF",
            "photo.raf",
            "photo.RW2",
        ] {
            assert!(
                is_raw_extension(Path::new(raw_name)),
                "failed for {raw_name}"
            );
        }

        for non_raw_name in [
            "photo.jpg",
            "photo.JPEG",
            "photo.png",
            "photo.webp",
            "noext",
        ] {
            assert!(
                !is_raw_extension(Path::new(non_raw_name)),
                "unexpectedly raw: {non_raw_name}"
            );
        }
    }

    #[test]
    fn format_file_size_formats_b_kb_mb() {
        assert_eq!(format_file_size(0), "0 B");
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(1024), "1.0 KB");
        assert_eq!(format_file_size(1536), "1.5 KB");
        assert_eq!(format_file_size(1024 * 1024), "1.00 MB");
        assert_eq!(format_file_size(2 * 1024 * 1024 + 512 * 1024), "2.50 MB");
    }

    #[test]
    fn dms_to_decimal_handles_cardinal_directions() {
        let n = dms_to_decimal(41.0, 0.0, 30.0, "N");
        let s = dms_to_decimal(33.0, 52.0, 8.0, "s");
        let e = dms_to_decimal(28.0, 58.0, 42.0, "E");
        let w = dms_to_decimal(122.0, 25.0, 10.0, "w");

        assert!(n.is_some_and(|v| (v - 41.0083333).abs() < 1e-5));
        assert!(s.is_some_and(|v| (v + 33.8688889).abs() < 1e-5));
        assert!(e.is_some_and(|v| (v - 28.9783333).abs() < 1e-5));
        assert!(w.is_some_and(|v| (v + 122.4194444).abs() < 1e-5));
        assert_eq!(dms_to_decimal(10.0, 0.0, 0.0, "X"), None);
    }
}
