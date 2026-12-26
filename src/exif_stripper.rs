//! Kayıpsız metadata temizleme iş mantığı modülü.

use std::fs;
use std::path::{Path, PathBuf};

use img_parts::ImageEXIF;
use img_parts::jpeg::{Jpeg, markers};
use img_parts::png::Png;
use img_parts::webp::WebP;

const PNG_METADATA_CHUNKS: [[u8; 4]; 4] = [*b"eXIf", *b"tEXt", *b"iTXt", *b"zTXt"];
const WEBP_METADATA_CHUNKS: [[u8; 4]; 3] = [*b"EXIF", *b"XMP ", *b"XMP\0"];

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

/// Verilen görsel baytlarından metadata bloklarını bellek içinde kayıpsız temizler.
///
/// Başarılı olursa `(temizlenmiş_baytlar, metadata_silindi_mi)` döner.
pub fn strip_metadata_bytes(
    bytes: &[u8],
    format: ImageFormat,
) -> Result<(Vec<u8>, bool), String> {
    let owned = bytes.to_vec();
    match format {
        ImageFormat::Jpeg => strip_jpeg(owned),
        ImageFormat::Png => strip_png(owned),
        ImageFormat::WebP => strip_webp(owned),
    }
}

pub fn strip_metadata(input_path: &Path) -> Result<StripResult, String> {
    let format = input_path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(detect_format_from_name)
        .ok_or_else(|| {
            "RAW veya desteklenmeyen formatlarda kayıpsız temizleme desteklenmiyor.".to_string()
        })?;

    let raw_bytes = fs::read(input_path)
        .map_err(|err| format!("Dosya okunamadı ({}): {err}", input_path.display()))?;

    let (cleaned_bytes, removed_metadata) = strip_metadata_bytes(&raw_bytes, format)?;

    let output_path = build_clean_output_path(input_path);
    fs::write(&output_path, cleaned_bytes).map_err(|err| {
        format!(
            "Temizlenmiş dosya kaydedilemedi ({}): {err}",
            output_path.display()
        )
    })?;

    let message = if removed_metadata {
        format!("Metadata temizlendi ve kaydedildi: {}", output_path.display())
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

fn build_clean_output_path(input: &Path) -> PathBuf {
    let parent = input.parent().unwrap_or_else(|| Path::new(""));
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".to_string());
    let ext = input.extension().map(|e| e.to_string_lossy().into_owned());

    let make_candidate = |suffix: &str| {
        let file_name = match &ext {
            Some(e) if !e.is_empty() => format!("{stem}{suffix}.{e}"),
            _ => format!("{stem}{suffix}"),
        };
        parent.join(file_name)
    };

    let initial = make_candidate("_clean");
    if !initial.exists() {
        return initial;
    }

    let mut counter: usize = 1;
    loop {
        let candidate = make_candidate(&format!("_clean_{counter}"));
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}

fn strip_jpeg(bytes: Vec<u8>) -> Result<(Vec<u8>, bool), String> {
    let mut jpeg =
        Jpeg::from_bytes(bytes.into()).map_err(|err| format!("JPEG ayrıştırılamadı: {err}"))?;

    let had_exif = jpeg.exif().is_some();
    jpeg.set_exif(None);

    let before_segments = jpeg.segments().len();
    jpeg.segments_mut().retain(|seg| {
        !matches!(
            seg.marker(),
            markers::APP1 | markers::APP13 | markers::COM
        )
    });
    let removed_extra = jpeg.segments().len() != before_segments;

    let mut out = Vec::new();
    jpeg.encoder()
        .write_to(&mut out)
        .map_err(|err| format!("JPEG yazılamadı: {err}"))?;

    Ok((out, had_exif || removed_extra))
}

fn strip_png(bytes: Vec<u8>) -> Result<(Vec<u8>, bool), String> {
    let mut png =
        Png::from_bytes(bytes.into()).map_err(|err| format!("PNG ayrıştırılamadı: {err}"))?;

    let before_chunks = png.chunks().len();
    png.chunks_mut()
        .retain(|chunk| !PNG_METADATA_CHUNKS.contains(&chunk.kind()));
    let removed = png.chunks().len() != before_chunks;

    let mut out = Vec::new();
    png.encoder()
        .write_to(&mut out)
        .map_err(|err| format!("PNG yazılamadı: {err}"))?;

    Ok((out, removed))
}

fn strip_webp(bytes: Vec<u8>) -> Result<(Vec<u8>, bool), String> {
    let mut webp =
        WebP::from_bytes(bytes.into()).map_err(|err| format!("WebP ayrıştırılamadı: {err}"))?;

    let had_exif = webp.exif().is_some();
    webp.set_exif(None);

    let before_chunks = webp.chunks().len();
    webp.chunks_mut()
        .retain(|chunk| !WEBP_METADATA_CHUNKS.contains(&chunk.id()));
    let removed_extra = webp.chunks().len() != before_chunks;

    let mut out = Vec::new();
    webp.encoder()
        .write_to(&mut out)
        .map_err(|err| format!("WebP yazılamadı: {err}"))?;

    Ok((out, had_exif || removed_extra))
}

#[cfg(test)]
mod tests {
    use super::*;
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
            "a.jpg",
            "a.JPG",
            "a.jpeg",
            "a.JPEG",
            "a.png",
            "a.PNG",
            "a.webp",
            "a.WEBP",
        ] {
            assert!(is_strippable(Path::new(name)), "expected strippable: {name}");
        }

        for name in [
            "a.cr2",
            "a.NEF",
            "a.arw",
            "a.dng",
            "a.tiff",
            "a.gif",
            "a.txt",
            "noext",
        ] {
            assert!(
                !is_strippable(Path::new(name)),
                "unexpectedly strippable: {name}"
            );
        }
    }

    #[test]
    fn build_clean_output_path_avoids_collisions() {
        let temp_dir = create_temp_dir("collision");
        let input = temp_dir.join("photo.jpg");

        let first = build_clean_output_path(&input);
        assert_eq!(first, temp_dir.join("photo_clean.jpg"));

        assert!(fs::write(&first, b"1").is_ok());
        let second = build_clean_output_path(&input);
        assert_eq!(second, temp_dir.join("photo_clean_1.jpg"));

        assert!(fs::write(&second, b"2").is_ok());
        let third = build_clean_output_path(&input);
        assert_eq!(third, temp_dir.join("photo_clean_2.jpg"));

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn strip_metadata_rejects_raw_and_unsupported_extensions() {
        for name in ["photo.cr2", "photo.NEF", "photo.tiff", "notes.txt"] {
            let result = strip_metadata(Path::new(name));
            assert!(result.is_err(), "expected Err for {name}");
        }
    }
}
