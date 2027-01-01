//! İsteğe bağlı ONNX Runtime (`ort`) tabanlı AI iyileştirme motoru.
//!
//! Varsayılan (Standart) derlemede harici ONNX Runtime bağımlılığı yoktur;
//! gerçek çıkarım yalnızca `--features ai` (AI Edition) ile etkinleşir.

use std::path::Path;

use image::DynamicImage;

/// Bu derlemenin AI çıkarım motorunu (`--features ai`) içerip içermediğini bildirir.
pub fn is_ai_compiled() -> bool {
    cfg!(feature = "ai")
}

/// Verilen `.onnx` modeliyle örtüşen karo (tile) tabanlı görsel iyileştirme yapar.
#[cfg(feature = "ai")]
pub fn enhance_image_with_model(
    img: &DynamicImage,
    model_path: &Path,
    scale_factor: u32,
    tile_size: u32,
    overlap: u32,
    max_output_pixels: u64,
) -> Result<DynamicImage, String> {
    use image::{GenericImageView, RgbaImage};
    use ort::session::Session;
    use ort::value::TensorRef;

    use crate::ai_models;

    let (src_w, src_h) = img.dimensions();
    let scale = scale_factor.max(1);
    ai_models::check_ai_pixel_budget(src_w, src_h, scale, max_output_pixels)?;

    let env = ort::init()
        .with_name("ExifZero")
        .build()
        .map_err(|err| format!("ONNX ortamı başlatılamadı: {err}"))?;
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1).max(1))
        .unwrap_or(2);
    let mut session = Session::builder(&env)
        .map_err(|err| format!("ONNX oturumu başlatılamadı: {err}"))?
        .with_intra_threads(threads)
        .map_err(|err| format!("ONNX iş parçacığı ayarlanamadı: {err}"))?
        .commit_from_file(model_path)
        .map_err(|err| format!("ONNX modeli yüklenemedi ({}): {err}", model_path.display()))?;

    let out_w = src_w.saturating_mul(scale);
    let out_h = src_h.saturating_mul(scale);
    let plane_out = (out_w as usize) * (out_h as usize);
    let mut acc_rgb = vec![0.0f32; plane_out * 3];
    let mut acc_w = vec![0.0f32; plane_out];

    let tiles = ai_models::plan_tiles(src_w, src_h, tile_size, overlap);
    for rect in tiles {
        let input_data = ai_models::image_tile_to_nchw_f32(img, rect);
        let shape = [1usize, 3, rect.height as usize, rect.width as usize];
        let input_tensor = TensorRef::from_array_view((shape, input_data.as_slice()))
            .map_err(|err| format!("Girdi tensörü oluşturulamadı: {err}"))?;

        let outputs = session
            .run(ort::inputs![input_tensor])
            .map_err(|err| format!("AI çıkarımı başarısız: {err}"))?;

        let first = outputs
            .iter()
            .next()
            .map(|(_, val)| val)
            .ok_or_else(|| "Model çıktı tensörü üretmedi.".to_string())?;
        let (_, out_slice) = first
            .try_extract_tensor::<f32>()
            .map_err(|err| format!("Çıktı tensörü okunamadı: {err}"))?;

        let tw = rect.width.saturating_mul(scale);
        let th = rect.height.saturating_mul(scale);
        let tile_rgba = ai_models::nchw_f32_to_tile_rgba(out_slice, tw, th)?;

        let scaled_rect = ai_models::TileRect {
            x: rect.x.saturating_mul(scale),
            y: rect.y.saturating_mul(scale),
            width: tw,
            height: th,
        };
        let scaled_overlap = overlap.saturating_mul(scale);

        for ly in 0..th {
            let oy = (scaled_rect.y + ly).min(out_h.saturating_sub(1)) as usize;
            for lx in 0..tw {
                let ox = (scaled_rect.x + lx).min(out_w.saturating_sub(1)) as usize;
                let w = ai_models::blend_weight(lx, ly, scaled_rect, out_w, out_h, scaled_overlap);
                let src_idx = ((ly * tw + lx) as usize) * 4;
                let dst_idx = oy * (out_w as usize) + ox;
                acc_rgb[dst_idx * 3] += (tile_rgba[src_idx] as f32) * w;
                acc_rgb[dst_idx * 3 + 1] += (tile_rgba[src_idx + 1] as f32) * w;
                acc_rgb[dst_idx * 3 + 2] += (tile_rgba[src_idx + 2] as f32) * w;
                acc_w[dst_idx] += w;
            }
        }
    }

    let mut final_rgba = vec![255u8; plane_out * 4];
    for idx in 0..plane_out {
        let w = acc_w[idx].max(1e-6);
        final_rgba[idx * 4] = (acc_rgb[idx * 3] / w).round().clamp(0.0, 255.0) as u8;
        final_rgba[idx * 4 + 1] = (acc_rgb[idx * 3 + 1] / w).round().clamp(0.0, 255.0) as u8;
        final_rgba[idx * 4 + 2] = (acc_rgb[idx * 3 + 2] / w).round().clamp(0.0, 255.0) as u8;
        final_rgba[idx * 4 + 3] = 255;
    }

    let out_buf = RgbaImage::from_raw(out_w, out_h, final_rgba)
        .ok_or_else(|| "AI çıktı görüntüsü oluşturulamadı.".to_string())?;
    Ok(DynamicImage::ImageRgba8(out_buf))
}

/// Standart derlemede AI çıkarımı devre dışıdır; açıklayıcı hata döndürür.
#[cfg(not(feature = "ai"))]
pub fn enhance_image_with_model(
    _img: &DynamicImage,
    _model_path: &Path,
    _scale_factor: u32,
    _tile_size: u32,
    _overlap: u32,
    _max_output_pixels: u64,
) -> Result<DynamicImage, String> {
    Err("Bu sürüm ultra hafif Standart sürümdür (AI kapalı). \
         AI iyileştirme için AI Edition (--features ai) derlemesini kullanın."
        .to_string())
}
