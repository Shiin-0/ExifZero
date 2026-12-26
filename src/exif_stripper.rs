//! Kayıpsız metadata temizleme iş mantığı modülü.

use std::fs;
use std::path::{Path, PathBuf};

use img_parts::ImageEXIF;
use img_parts::jpeg::{Jpeg, markers};
use img_parts::png::Png;
use img_parts::webp::WebP;

const STRIPPABLE_EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];
const PNG_METADATA_CHUNKS: [[u8; 4]; 4] = [*b"eXIf", *b"tEXt", *b"iTXt", *b"zTXt"];
const WEBP_METADATA_CHUNKS: [[u8; 4]; 3] = [*b"EXIF", *b"XMP ", *b"XMP\0"];

#[derive(Clone, Debug)]
pub struct StripResult {
    pub output_path: PathBuf,
    pub removed_metadata: bool,
    pub message: String,
}

pub fn is_strippable(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| STRIPPABLE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn strip_metadata(input_path: &Path) -> Result<StripResult, String> {
    if !is_strippable(input_path) {
        return Err(
            "RAW veya desteklenmeyen formatlarda kayıpsız temizleme desteklenmiyor.".to_string(),
        );
    }

    let raw_bytes = fs::read(input_path)
        .map_err(|err| format!("Dosya okunamadı ({}): {err}", input_path.display()))?;

    let ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    let (cleaned_bytes, removed_metadata) = match ext.as_str() {
        "jpg" | "jpeg" => strip_jpeg(raw_bytes)?,
        "png" => strip_png(raw_bytes)?,
        "webp" => strip_webp(raw_bytes)?,
        _ => {
            return Err(
                "RAW veya desteklenmeyen formatlarda kayıpsız temizleme desteklenmiyor.".to_string(),
            );
        }
    };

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
