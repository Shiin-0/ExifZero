//! Android JNI bridge crate for exif-cleaner.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JObjectArray, JString};
use jni::sys::{jbyteArray, jstring};
use serde::Serialize;

#[path = "../../src/ai_enhance.rs"]
pub mod ai_enhance;
#[path = "../../src/ai_models.rs"]
pub mod ai_models;
#[path = "../../src/exif_filter.rs"]
pub mod exif_filter;
#[path = "../../src/exif_reader.rs"]
pub mod exif_reader;
#[path = "../../src/exif_stripper.rs"]
pub mod exif_stripper;
#[path = "../../src/image_ops.rs"]
pub mod image_ops;
#[path = "../../src/pipeline.rs"]
pub mod pipeline;
#[path = "../../src/presets.rs"]
pub mod presets;

use exif_reader::PhotoMetadata;
use presets::ProcessOptions;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GpsCoordsDto {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PhotoMetadataDto {
    pub file_name: String,
    pub file_size_bytes: u64,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub iso: Option<String>,
    pub shutter_speed: Option<String>,
    pub aperture: Option<String>,
    pub focal_length: Option<String>,
    pub date_taken: Option<String>,
    pub gps_coords: Option<GpsCoordsDto>,
    pub is_raw: bool,
    pub has_exif: bool,
    pub raw_warning: Option<String>,
}

impl From<PhotoMetadata> for PhotoMetadataDto {
    fn from(meta: PhotoMetadata) -> Self {
        Self {
            file_name: meta.file_name,
            file_size_bytes: meta.file_size_bytes,
            camera_make: meta.camera_make,
            camera_model: meta.camera_model,
            lens_model: meta.lens_model,
            iso: meta.iso,
            shutter_speed: meta.shutter_speed,
            aperture: meta.aperture,
            focal_length: meta.focal_length,
            date_taken: meta.date_taken,
            gps_coords: meta.gps_coords.map(|(lat, lon)| GpsCoordsDto { lat, lon }),
            is_raw: meta.is_raw,
            has_exif: meta.has_exif,
            raw_warning: meta.raw_warning,
        }
    }
}

#[derive(Serialize)]
struct OkResponse<T: Serialize> {
    ok: bool,
    data: T,
}

#[derive(Serialize)]
struct ErrResponse<'a> {
    ok: bool,
    error: &'a str,
}

fn serialize_error(message: &str) -> String {
    serde_json::to_string(&ErrResponse {
        ok: false,
        error: message,
    })
    .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization error"}"#.to_string())
}

/// Pure Rust helper that reads metadata from image bytes and returns a JSON envelope string.
pub fn read_metadata_to_json(bytes: &[u8], file_name: &str) -> String {
    match exif_reader::read_metadata_from_bytes(bytes, file_name) {
        Ok(meta) => {
            let dto = PhotoMetadataDto::from(meta);
            serde_json::to_string(&OkResponse {
                ok: true,
                data: dto,
            })
            .unwrap_or_else(|err| serialize_error(&format!("JSON serialization failed: {err}")))
        }
        Err(err) => serialize_error(&err),
    }
}

/// Pure Rust helper that detects the format from `file_name` and strips metadata losslessly.
pub fn strip_metadata_from_bytes(bytes: &[u8], file_name: &str) -> Result<(Vec<u8>, bool), String> {
    let format = exif_stripper::detect_format_from_name(file_name).ok_or_else(|| {
        format!("RAW veya desteklenmeyen formatlarda kayıpsız temizleme desteklenmiyor: {file_name}")
    })?;
    exif_stripper::strip_metadata_bytes(bytes, format)
}

fn new_jstring_or_null(env: &mut JNIEnv, value: &str) -> jstring {
    match env.new_string(value) {
        Ok(s) => s.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

fn throw_exception(env: &mut JNIEnv, class_name: &str, message: &str) {
    let _ = env.throw_new(class_name, message);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_shiin_exifcleaner_NativeBridge_readMetadataJson(
    mut env: JNIEnv,
    _class: JClass,
    bytes: JByteArray,
    file_name: JString,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let input_bytes = match env.convert_byte_array(&bytes) {
            Ok(data) => data,
            Err(err) => return serialize_error(&format!("Failed to read byte array: {err}")),
        };
        let name: String = match env.get_string(&file_name) {
            Ok(s) => s.into(),
            Err(err) => return serialize_error(&format!("Failed to read file name: {err}")),
        };

        read_metadata_to_json(&input_bytes, &name)
    }));

    let json = result.unwrap_or_else(|_| serialize_error("Unexpected native panic while reading metadata"));
    new_jstring_or_null(&mut env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_shiin_exifcleaner_NativeBridge_stripMetadataBytes(
    mut env: JNIEnv,
    _class: JClass,
    bytes: JByteArray,
    file_name: JString,
) -> jbyteArray {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<Vec<u8>, (&'static str, String)> {
        let input_bytes = env
            .convert_byte_array(&bytes)
            .map_err(|err| ("java/lang/IllegalArgumentException", format!("Failed to read byte array: {err}")))?;
        let name: String = env
            .get_string(&file_name)
            .map(Into::into)
            .map_err(|err| ("java/lang/IllegalArgumentException", format!("Failed to read file name: {err}")))?;

        let (cleaned, _removed) = strip_metadata_from_bytes(&input_bytes, &name)
            .map_err(|err| ("java/lang/IllegalArgumentException", err))?;
        Ok(cleaned)
    }));

    match result {
        Ok(Ok(cleaned)) => match env.byte_array_from_slice(&cleaned) {
            Ok(array) => array.into_raw(),
            Err(err) => {
                throw_exception(&mut env, "java/lang/RuntimeException", &format!("Failed to allocate output byte array: {err}"));
                ptr::null_mut()
            }
        },
        Ok(Err((exc_class, message))) => {
            throw_exception(&mut env, exc_class, &message);
            ptr::null_mut()
        }
        Err(_) => {
            throw_exception(
                &mut env,
                "java/lang/RuntimeException",
                "Unexpected native panic while stripping metadata",
            );
            ptr::null_mut()
        }
    }
}

/// Pure Rust helper that processes image bytes using JSON-encoded `ProcessOptions`.
pub fn process_image_with_options(
    bytes: &[u8],
    file_name: &str,
    options_json: &str,
) -> Result<(Vec<u8>, String), String> {
    let options: ProcessOptions = if options_json.trim().is_empty() {
        ProcessOptions::default()
    } else {
        serde_json::from_str(options_json)
            .map_err(|err| format!("Geçersiz işlem ayarları JSON: {err}"))?
    };

    let (output_bytes, report) = pipeline::process_bytes(bytes, file_name, &options)?;
    let report_json = serde_json::to_string(&OkResponse {
        ok: true,
        data: report,
    })
    .unwrap_or_else(|err| serialize_error(&format!("Report serialization failed: {err}")));

    Ok((output_bytes, report_json))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_shiin_exifcleaner_NativeBridge_processImageBytes(
    mut env: JNIEnv,
    _class: JClass,
    bytes: JByteArray,
    file_name: JString,
    options_json: JString,
    report_out: JObjectArray,
) -> jbyteArray {
    let result = catch_unwind(AssertUnwindSafe(
        || -> Result<(Vec<u8>, String), (&'static str, String)> {
            let input_bytes = env.convert_byte_array(&bytes).map_err(|err| {
                (
                    "java/lang/IllegalArgumentException",
                    format!("Failed to read byte array: {err}"),
                )
            })?;
            let name: String = env.get_string(&file_name).map(Into::into).map_err(|err| {
                (
                    "java/lang/IllegalArgumentException",
                    format!("Failed to read file name: {err}"),
                )
            })?;
            let opts: String = env.get_string(&options_json).map(Into::into).map_err(|err| {
                (
                    "java/lang/IllegalArgumentException",
                    format!("Failed to read options JSON: {err}"),
                )
            })?;

            process_image_with_options(&input_bytes, &name, &opts)
                .map_err(|err| ("java/lang/IllegalArgumentException", err))
        },
    ));

    match result {
        Ok(Ok((cleaned, report_json))) => {
            if let Ok(len) = env.get_array_length(&report_out)
                && len > 0
                && let Ok(jreport) = env.new_string(&report_json)
            {
                let _ = env.set_object_array_element(&report_out, 0, jreport);
            }
            match env.byte_array_from_slice(&cleaned) {
                Ok(array) => array.into_raw(),
                Err(err) => {
                    throw_exception(
                        &mut env,
                        "java/lang/RuntimeException",
                        &format!("Failed to allocate output byte array: {err}"),
                    );
                    ptr::null_mut()
                }
            }
        }
        Ok(Err((exc_class, message))) => {
            throw_exception(&mut env, exc_class, &message);
            ptr::null_mut()
        }
        Err(_) => {
            throw_exception(
                &mut env,
                "java/lang/RuntimeException",
                "Unexpected native panic while processing image",
            );
            ptr::null_mut()
        }
    }
}

/// Pure Rust helper that returns `(before_png, after_png)` proxy previews capped at `max_edge_px`.
pub fn render_preview_with_options(
    bytes: &[u8],
    file_name: &str,
    options_json: &str,
    max_edge_px: u32,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let format = exif_stripper::detect_format_from_name(file_name)
        .ok_or_else(|| format!("Önizleme desteklenmeyen format: {file_name}"))?;
    let options: ProcessOptions = if options_json.trim().is_empty() {
        ProcessOptions::default()
    } else {
        serde_json::from_str(options_json)
            .map_err(|err| format!("Geçersiz işlem ayarları JSON: {err}"))?
    };

    let (_, source_exif) = exif_stripper::extract_icc_and_exif(bytes, format);
    let orientation = source_exif
        .as_deref()
        .and_then(exif_filter::read_orientation);

    image_ops::build_preview_proxy_png(bytes, format, orientation, &options.image_ops, max_edge_px)
}

type JniPreviewResult = Result<(Vec<u8>, Vec<u8>), (&'static str, String)>;

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_shiin_exifcleaner_NativeBridge_renderPreviewBytes(
    mut env: JNIEnv,
    _class: JClass,
    bytes: JByteArray,
    file_name: JString,
    options_json: JString,
    max_edge_px: jni::sys::jint,
    after_out: JObjectArray,
) -> jbyteArray {
    let result = catch_unwind(AssertUnwindSafe(
        || -> JniPreviewResult {
            let input_bytes = env.convert_byte_array(&bytes).map_err(|err| {
                (
                    "java/lang/IllegalArgumentException",
                    format!("Failed to read byte array: {err}"),
                )
            })?;
            let name: String = env.get_string(&file_name).map(Into::into).map_err(|err| {
                (
                    "java/lang/IllegalArgumentException",
                    format!("Failed to read file name: {err}"),
                )
            })?;
            let opts: String = env.get_string(&options_json).map(Into::into).map_err(|err| {
                (
                    "java/lang/IllegalArgumentException",
                    format!("Failed to read options JSON: {err}"),
                )
            })?;
            let edge = max_edge_px.max(64) as u32;

            render_preview_with_options(&input_bytes, &name, &opts, edge)
                .map_err(|err| ("java/lang/IllegalArgumentException", err))
        },
    ));

    match result {
        Ok(Ok((before_png, after_png))) => {
            if let Ok(len) = env.get_array_length(&after_out)
                && len > 0
                && let Ok(jafter) = env.byte_array_from_slice(&after_png)
            {
                let _ = env.set_object_array_element(&after_out, 0, jafter);
            }
            match env.byte_array_from_slice(&before_png) {
                Ok(array) => array.into_raw(),
                Err(err) => {
                    throw_exception(
                        &mut env,
                        "java/lang/RuntimeException",
                        &format!("Failed to allocate preview byte array: {err}"),
                    );
                    ptr::null_mut()
                }
            }
        }
        Ok(Err((exc_class, message))) => {
            throw_exception(&mut env, exc_class, &message);
            ptr::null_mut()
        }
        Err(_) => {
            throw_exception(
                &mut env,
                "java/lang/RuntimeException",
                "Unexpected native panic while rendering preview",
            );
            ptr::null_mut()
        }
    }
}

/// Pure Rust helper that returns the JSON envelope for the AI model catalog.
pub fn ai_catalog_to_json() -> String {
    let catalog = ai_models::default_model_catalog();
    serde_json::to_string(&OkResponse {
        ok: true,
        data: catalog,
    })
    .unwrap_or_else(|err| serialize_error(&format!("AI catalog serialization failed: {err}")))
}

/// Pure Rust helper for file-path-based processing (avoids JNI ByteArray copies for 4x AI outputs).
pub fn process_image_file_json(input_path: &str, output_path: &str, options_json: &str) -> String {
    let options: ProcessOptions = if options_json.trim().is_empty() {
        ProcessOptions::default()
    } else {
        match serde_json::from_str(options_json) {
            Ok(o) => o,
            Err(err) => return serialize_error(&format!("Geçersiz işlem ayarları JSON: {err}")),
        }
    };

    match pipeline::process_file_to_path(
        std::path::Path::new(input_path),
        std::path::Path::new(output_path),
        &options,
        ai_models::DEFAULT_MOBILE_MAX_OUTPUT_PIXELS,
    ) {
        Ok(report) => serde_json::to_string(&OkResponse {
            ok: true,
            data: report,
        })
        .unwrap_or_else(|err| serialize_error(&format!("Report serialization failed: {err}"))),
        Err(err) => serialize_error(&err),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_shiin_exifcleaner_NativeBridge_isAiSupported(
    _env: JNIEnv,
    _class: JClass,
) -> jni::sys::jboolean {
    if ai_enhance::is_ai_compiled() { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_shiin_exifcleaner_NativeBridge_getAiCatalogJson(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let json = catch_unwind(AssertUnwindSafe(ai_catalog_to_json))
        .unwrap_or_else(|_| serialize_error("Unexpected native panic while reading AI catalog"));
    new_jstring_or_null(&mut env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_shiin_exifcleaner_NativeBridge_processImageFile(
    mut env: JNIEnv,
    _class: JClass,
    input_path: JString,
    output_path: JString,
    options_json: JString,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let in_p: String = match env.get_string(&input_path) {
            Ok(s) => s.into(),
            Err(err) => return serialize_error(&format!("Failed to read input path: {err}")),
        };
        let out_p: String = match env.get_string(&output_path) {
            Ok(s) => s.into(),
            Err(err) => return serialize_error(&format!("Failed to read output path: {err}")),
        };
        let opts: String = match env.get_string(&options_json) {
            Ok(s) => s.into(),
            Err(err) => return serialize_error(&format!("Failed to read options JSON: {err}")),
        };

        process_image_file_json(&in_p, &out_p, &opts)
    }));

    let json =
        result.unwrap_or_else(|_| serialize_error("Unexpected native panic while processing file"));
    new_jstring_or_null(&mut env, &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::PathBuf;

    #[test]
    fn read_metadata_to_json_handles_empty_and_invalid_bytes() {
        for (input, name) in [
            (&[][..], "empty.jpg"),
            (b"not a valid image"[..].as_ref(), "broken.jpg"),
        ] {
            let json = read_metadata_to_json(input, name);
            let parsed: Value = serde_json::from_str(&json).expect("output must be valid JSON");
            assert_eq!(parsed.get("ok").and_then(Value::as_bool), Some(true));
            let data = parsed.get("data").expect("ok response must include data");
            assert_eq!(data.get("file_name").and_then(Value::as_str), Some(name));
            assert_eq!(
                data.get("file_size_bytes").and_then(Value::as_u64),
                Some(input.len() as u64)
            );
            assert_eq!(data.get("has_exif").and_then(Value::as_bool), Some(false));
            assert_eq!(data.get("is_raw").and_then(Value::as_bool), Some(false));
            assert!(data.get("file_path").is_none());
        }
    }

    #[test]
    fn strip_metadata_from_bytes_rejects_raw_and_unsupported_extensions() {
        for name in ["photo.cr2", "photo.NEF", "photo.dng", "photo.tiff", "noext"] {
            let err = strip_metadata_from_bytes(b"fake data", name);
            assert!(err.is_err(), "expected Err for {name}");
        }
    }

    #[test]
    fn photo_metadata_dto_serializes_expected_fields() {
        let meta = PhotoMetadata {
            file_name: "sample.jpg".to_string(),
            file_path: PathBuf::from("/should/not/appear.jpg"),
            file_size_bytes: 12345,
            camera_make: Some("Canon".to_string()),
            camera_model: Some("EOS R6".to_string()),
            lens_model: Some("RF 50mm F1.8".to_string()),
            iso: Some("400".to_string()),
            shutter_speed: Some("1/250 s".to_string()),
            aperture: Some("f/2.8".to_string()),
            focal_length: Some("50 mm".to_string()),
            date_taken: Some("2026-12-26 10:00:00".to_string()),
            gps_coords: Some((41.0082, 28.9784)),
            is_raw: false,
            has_exif: true,
            raw_warning: None,
        };

        let dto = PhotoMetadataDto::from(meta);
        let value = serde_json::to_value(&dto).expect("DTO serialization should succeed");

        assert_eq!(value["file_name"], "sample.jpg");
        assert_eq!(value["file_size_bytes"], 12345);
        assert_eq!(value["camera_make"], "Canon");
        assert_eq!(value["camera_model"], "EOS R6");
        assert_eq!(value["lens_model"], "RF 50mm F1.8");
        assert_eq!(value["iso"], "400");
        assert_eq!(value["shutter_speed"], "1/250 s");
        assert_eq!(value["aperture"], "f/2.8");
        assert_eq!(value["focal_length"], "50 mm");
        assert_eq!(value["date_taken"], "2026-12-26 10:00:00");
        assert_eq!(value["gps_coords"]["lat"], 41.0082);
        assert_eq!(value["gps_coords"]["lon"], 28.9784);
        assert_eq!(value["is_raw"], false);
        assert_eq!(value["has_exif"], true);
        assert!(value["raw_warning"].is_null());
        assert!(value.get("file_path").is_none());
    }
}
