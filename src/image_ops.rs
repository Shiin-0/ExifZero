//! Saf Rust görsel işleme motoru (boyutlandırma, format/sıkıştırma, temel ayarlar ve önizleme).

use std::io::Cursor;

use fast_image_resize::images::Image as FirImage;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::{ColorType, DynamicImage, GenericImageView, ImageEncoder, ImageFormat as ImgFmt};

use crate::exif_stripper::ImageFormat;
use crate::presets::{
    Adjustments, CropAspect, ImageTransformOptions, MIN_JPEG_QUALITY, OutputFormat, ResizeMode,
    Rotation,
};

const MAX_TARGET_KB_ITERATIONS: usize = 7;

/// İstenen çıktı formatını girdi formatıyla birleştirerek kesin hedef formatı döner.
pub fn resolve_output_format(input: ImageFormat, requested: OutputFormat) -> ImageFormat {
    match requested {
        OutputFormat::Keep => input,
        OutputFormat::Jpeg => ImageFormat::Jpeg,
        OutputFormat::Png => ImageFormat::Png,
        OutputFormat::WebP => ImageFormat::WebP,
    }
}

/// Hedef formatın varsayılan dosya uzantısını döner.
pub fn output_extension_for(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Png => "png",
        ImageFormat::WebP => "webp",
    }
}

/// Ham görsel baytlarını `DynamicImage` olarak çözer.
pub fn decode_image(bytes: &[u8], format: ImageFormat) -> Result<DynamicImage, String> {
    let hint = match format {
        ImageFormat::Jpeg => ImgFmt::Jpeg,
        ImageFormat::Png => ImgFmt::Png,
        ImageFormat::WebP => ImgFmt::WebP,
    };
    image::load_from_memory_with_format(bytes, hint)
        .map_err(|err| format!("Görsel çözümlenemedi: {err}"))
}

/// EXIF Orientation (`1..=8`) değerini piksellere uygular.
pub fn apply_orientation(img: DynamicImage, orientation: Option<u16>) -> DynamicImage {
    match orientation {
        Some(2) => img.fliph(),
        Some(3) => img.rotate180(),
        Some(4) => img.flipv(),
        Some(5) => img.rotate90().fliph(),
        Some(6) => img.rotate90(),
        Some(7) => img.rotate270().fliph(),
        Some(8) => img.rotate270(),
        _ => img,
    }
}

/// Döndürme, çevirme ve oran tabanlı merkez kırpma işlemlerini uygular.
pub fn apply_transforms(mut img: DynamicImage, adj: &Adjustments) -> DynamicImage {
    img = match adj.rotation {
        Rotation::Deg0 => img,
        Rotation::Deg90 => img.rotate90(),
        Rotation::Deg180 => img.rotate180(),
        Rotation::Deg270 => img.rotate270(),
    };
    if adj.flip_horizontal {
        img = img.fliph();
    }
    if adj.flip_vertical {
        img = img.flipv();
    }
    crop_center_aspect(img, adj.crop_aspect)
}

fn crop_center_aspect(img: DynamicImage, aspect: CropAspect) -> DynamicImage {
    let Some((rw, rh)) = aspect.ratio() else {
        return img;
    };
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || rw == 0 || rh == 0 {
        return img;
    }

    let target_ratio = rw as f64 / rh as f64;
    let current_ratio = w as f64 / h as f64;

    let (crop_w, crop_h) = if (current_ratio - target_ratio).abs() < 0.001 {
        return img;
    } else if current_ratio > target_ratio {
        let new_w = ((h as f64) * target_ratio).round().clamp(1.0, w as f64) as u32;
        (new_w, h)
    } else {
        let new_h = ((w as f64) / target_ratio).round().clamp(1.0, h as f64) as u32;
        (w, new_h)
    };

    let x = (w.saturating_sub(crop_w)) / 2;
    let y = (h.saturating_sub(crop_h)) / 2;
    img.crop_imm(x, y, crop_w, crop_h)
}

/// `fast_image_resize` (Lanczos3) ile kaliteli yeniden boyutlandırma yapar.
pub fn resize_image(img: DynamicImage, mode: ResizeMode) -> Result<DynamicImage, String> {
    let (src_w, src_h) = img.dimensions();
    if src_w == 0 || src_h == 0 {
        return Ok(img);
    }

    let Some((dst_w, dst_h)) = compute_target_dimensions(src_w, src_h, mode) else {
        return Ok(img);
    };
    if dst_w == src_w && dst_h == src_h {
        return Ok(img);
    }

    let rgba = img.to_rgba8();
    let src_fir = FirImage::from_vec_u8(src_w, src_h, rgba.into_raw(), PixelType::U8x4)
        .map_err(|err| format!("Kaynak tampon oluşturulamadı: {err}"))?;
    let mut dst_fir = FirImage::new(dst_w, dst_h, PixelType::U8x4);

    let mut resizer = Resizer::new();
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    resizer
        .resize(&src_fir, &mut dst_fir, &opts)
        .map_err(|err| format!("Yeniden boyutlandırma başarısız: {err}"))?;

    let out_buf = image::RgbaImage::from_raw(dst_w, dst_h, dst_fir.into_vec())
        .ok_or_else(|| "Yeniden boyutlandırılan piksel tamponu oluşturulamadı.".to_string())?;
    Ok(DynamicImage::ImageRgba8(out_buf))
}

/// Verilen `ResizeMode`'a göre hedef `(width, height)` hesaplar.
pub fn compute_target_dimensions(src_w: u32, src_h: u32, mode: ResizeMode) -> Option<(u32, u32)> {
    match mode {
        ResizeMode::None => None,
        ResizeMode::MaxLongEdge { max_px } => {
            if max_px == 0 {
                return None;
            }
            let long_edge = src_w.max(src_h);
            if long_edge <= max_px {
                return None;
            }
            let scale = max_px as f64 / long_edge as f64;
            let dst_w = ((src_w as f64) * scale).round().max(1.0) as u32;
            let dst_h = ((src_h as f64) * scale).round().max(1.0) as u32;
            Some((dst_w, dst_h))
        }
        ResizeMode::Percent { percent } => {
            if percent <= 0.0 || (percent - 100.0).abs() <= 0.05 {
                return None;
            }
            let scale = (percent.clamp(1.0, 400.0) / 100.0) as f64;
            let dst_w = ((src_w as f64) * scale).round().max(1.0) as u32;
            let dst_h = ((src_h as f64) * scale).round().max(1.0) as u32;
            Some((dst_w, dst_h))
        }
        ResizeMode::Exact {
            width,
            height,
            keep_aspect,
        } => {
            if width == 0 || height == 0 {
                return None;
            }
            if !keep_aspect {
                return Some((width, height));
            }
            let scale = (width as f64 / src_w as f64).min(height as f64 / src_h as f64);
            let dst_w = ((src_w as f64) * scale).round().max(1.0) as u32;
            let dst_h = ((src_h as f64) * scale).round().max(1.0) as u32;
            Some((dst_w, dst_h))
        }
    }
}

/// Parlaklık, kontrast, doygunluk ve keskinleştirme ayarlarını uygular.
pub fn apply_adjustments(mut img: DynamicImage, adj: &Adjustments) -> DynamicImage {
    if !adj.has_color_adjustments() {
        return img;
    }

    if adj.brightness.abs() > 0.05 {
        let delta = (adj.brightness.clamp(-100.0, 100.0) * 1.27).round() as i32;
        img = img.brighten(delta);
    }
    if adj.contrast.abs() > 0.05 {
        let val = adj.contrast.clamp(-100.0, 100.0) * 0.6;
        img = img.adjust_contrast(val);
    }
    if adj.saturation.abs() > 0.05 {
        let factor = 1.0 + (adj.saturation.clamp(-100.0, 100.0) / 100.0);
        let mut rgba = img.to_rgba8();
        for px in rgba.pixels_mut() {
            let r = px[0] as f32;
            let g = px[1] as f32;
            let b = px[2] as f32;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            px[0] = (luma + (r - luma) * factor).round().clamp(0.0, 255.0) as u8;
            px[1] = (luma + (g - luma) * factor).round().clamp(0.0, 255.0) as u8;
            px[2] = (luma + (b - luma) * factor).round().clamp(0.0, 255.0) as u8;
        }
        img = DynamicImage::ImageRgba8(rgba);
    }
    if adj.sharpen > 0.05 {
        let sigma = 0.8 + (adj.sharpen.clamp(0.0, 100.0) / 100.0) * 1.7;
        img = img.unsharpen(sigma, 1);
    }

    img
}

/// Görseli hedef formatta encode eder.
///
/// JPEG hedef KB modunda `(bytes, target_size_missed)` döner.
pub fn encode_image(
    img: &DynamicImage,
    format: ImageFormat,
    jpeg_quality: u8,
    target_size_kb: Option<u32>,
) -> Result<(Vec<u8>, bool), String> {
    match format {
        ImageFormat::Jpeg => {
            if let Some(kb) = target_size_kb.filter(|&v| v > 0) {
                encode_jpeg_target_size(img, kb as usize * 1024)
            } else {
                let bytes = encode_jpeg_quality(img, jpeg_quality.clamp(MIN_JPEG_QUALITY, 100))?;
                Ok((bytes, false))
            }
        }
        ImageFormat::Png => {
            let rgba = img.to_rgba8();
            let mut out = Vec::new();
            let encoder = PngEncoder::new(&mut out);
            encoder
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ColorType::Rgba8.into(),
                )
                .map_err(|err| format!("PNG encode hatası: {err}"))?;
            Ok((out, false))
        }
        ImageFormat::WebP => {
            let rgba = img.to_rgba8();
            let mut out = Vec::new();
            let encoder = WebPEncoder::new_lossless(&mut out);
            encoder
                .encode(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ColorType::Rgba8.into(),
                )
                .map_err(|err| format!("WebP (kayıpsız) encode hatası: {err}"))?;
            Ok((out, false))
        }
    }
}

fn encode_jpeg_quality(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = img.to_rgb8();
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
    encoder
        .encode_image(&DynamicImage::ImageRgb8(rgb))
        .map_err(|err| format!("JPEG encode hatası: {err}"))?;
    Ok(out)
}

fn encode_jpeg_target_size(
    img: &DynamicImage,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), String> {
    let mut low = MIN_JPEG_QUALITY;
    let mut high = 95u8;

    let smallest = encode_jpeg_quality(img, low)?;
    if smallest.len() > max_bytes {
        return Ok((smallest, true));
    }

    let mut best = smallest;
    for _ in 0..MAX_TARGET_KB_ITERATIONS {
        if low > high {
            break;
        }
        let mid = low + (high - low) / 2;
        let candidate = encode_jpeg_quality(img, mid)?;
        if candidate.len() <= max_bytes {
            best = candidate;
            if mid >= 95 {
                break;
            }
            low = mid.saturating_add(1);
        } else if mid <= MIN_JPEG_QUALITY {
            break;
        } else {
            high = mid.saturating_sub(1);
        }
    }

    Ok((best, false))
}

/// Canlı önizleme için Orientation uygulanmış maks `max_edge_px` **önce** ve ayarları
/// uygulanmış **sonra** PNG baytlarını üretir.
pub fn build_preview_proxy_png(
    bytes: &[u8],
    format: ImageFormat,
    orientation: Option<u16>,
    options: &ImageTransformOptions,
    max_edge_px: u32,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let decoded = decode_image(bytes, format)?;
    let oriented = apply_orientation(decoded, orientation);
    let cap = max_edge_px.max(64);
    let before = resize_image(oriented, ResizeMode::MaxLongEdge { max_px: cap })?;

    let mut after = apply_transforms(before.clone(), &options.adjustments);
    after = apply_adjustments(after, &options.adjustments);
    if options.resize.is_active() {
        let preview_resize = match options.resize {
            ResizeMode::Percent { percent } => ResizeMode::Percent { percent },
            _ => ResizeMode::None,
        };
        if preview_resize.is_active() {
            after = resize_image(after, preview_resize)?;
            after = resize_image(after, ResizeMode::MaxLongEdge { max_px: cap })?;
        }
    }

    let before_png = encode_png_fast(&before)?;
    let after_png = encode_png_fast(&after)?;
    Ok((before_png, after_png))
}

fn encode_png_fast(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let rgba = img.to_rgba8();
    let mut out = Cursor::new(Vec::new());
    let encoder = PngEncoder::new(&mut out);
    encoder
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ColorType::Rgba8.into(),
        )
        .map_err(|err| format!("Önizleme PNG hatası: {err}"))?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_image(w: u32, h: u32) -> DynamicImage {
        let mut buf = image::RgbImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let r = ((x.wrapping_mul(17) ^ y.wrapping_mul(31)) & 0xFF) as u8;
                let g = ((x.wrapping_mul(43) + y.wrapping_mul(13)) & 0xFF) as u8;
                let b = ((x.wrapping_mul(7) ^ y.wrapping_mul(59)) & 0xFF) as u8;
                buf.put_pixel(x, y, image::Rgb([r, g, b]));
            }
        }
        DynamicImage::ImageRgb8(buf)
    }

    #[test]
    fn orientation_90_swaps_dimensions() {
        let img = sample_image(40, 20);
        let rotated = apply_orientation(img, Some(6));
        assert_eq!(rotated.dimensions(), (20, 40));
    }

    #[test]
    fn resize_modes_preserve_aspect_and_bounds() {
        let img = sample_image(400, 200);
        let r1 =
            resize_image(img.clone(), ResizeMode::MaxLongEdge { max_px: 100 }).expect("resize");
        assert_eq!(r1.dimensions(), (100, 50));

        let r2 = resize_image(img.clone(), ResizeMode::Percent { percent: 50.0 }).expect("resize");
        assert_eq!(r2.dimensions(), (200, 100));

        let r3 = resize_image(
            img,
            ResizeMode::Exact {
                width: 100,
                height: 100,
                keep_aspect: true,
            },
        )
        .expect("resize");
        assert_eq!(r3.dimensions(), (100, 50));
    }

    #[test]
    fn center_crop_applies_aspect_ratios() {
        let img = sample_image(200, 100);
        let sq = apply_transforms(
            img.clone(),
            &Adjustments {
                crop_aspect: CropAspect::Square1x1,
                ..Default::default()
            },
        );
        assert_eq!(sq.dimensions(), (100, 100));

        let p45 = apply_transforms(
            img,
            &Adjustments {
                crop_aspect: CropAspect::Portrait4x5,
                ..Default::default()
            },
        );
        assert_eq!(p45.dimensions(), (80, 100));
    }

    #[test]
    fn jpeg_target_size_fits_or_reports_missed() {
        let noisy = sample_image(240, 240);
        let (fitted, missed) =
            encode_image(&noisy, ImageFormat::Jpeg, 85, Some(50)).expect("encode");
        assert!(!missed);
        assert!(fitted.len() <= 50 * 1024);

        let (smallest, missed_tiny) =
            encode_image(&noisy, ImageFormat::Jpeg, 85, Some(1)).expect("encode");
        assert!(!smallest.is_empty());
        assert!(missed_tiny);
    }

    #[test]
    fn lossless_webp_and_png_encode_successfully() {
        let img = sample_image(32, 24);
        let (webp, missed_w) = encode_image(&img, ImageFormat::WebP, 85, None).expect("webp");
        assert!(!webp.is_empty());
        assert!(!missed_w);

        let (png, missed_p) = encode_image(&img, ImageFormat::Png, 85, None).expect("png");
        assert!(!png.is_empty());
        assert!(!missed_p);
    }
}
