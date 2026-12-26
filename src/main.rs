#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("EXIF Cleaner")
            .with_inner_size([720.0, 560.0])
            .with_min_inner_size([520.0, 420.0])
            .with_icon(build_window_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "EXIF Cleaner",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(app::ExifCleanerApp::default()))
        }),
    )
}

/// `assets/icon.svg` ile aynı geometride 64x64 RGBA pencere ikonu üretir.
fn build_window_icon() -> egui::IconData {
    const SIZE: usize = 64;
    const SCALE: f32 = 256.0 / SIZE as f32;

    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = (x as f32 + 0.5) * SCALE;
            let py = (y as f32 + 0.5) * SCALE;

            let mut color = [0.0f32; 4];

            // Dış koyu yuvarlatılmış kare (#181B20) ve ince çerçeve (#2F3540)
            let outer = sdf_rounded_box(px - 128.0, py - 128.0, 116.0, 116.0, 52.0);
            blend(&mut color, [0x18, 0x1B, 0x20], coverage(-outer));
            let outer_border = (outer.abs() - 3.0).max(outer - 3.0);
            blend(&mut color, [0x2F, 0x35, 0x40], coverage(-outer_border));

            // İç minimalist fotoğraf çerçevesi (#E6EAF0)
            let frame = sdf_rounded_box(px - 128.0, py - 128.0, 72.0, 72.0, 26.0);
            blend(&mut color, [0xE6, 0xEA, 0xF0], coverage(6.0 - frame.abs()));

            // Merkez lens halkası (#E6EAF0)
            let ring = (px - 128.0).hypot(py - 128.0) - 34.0;
            blend(&mut color, [0xE6, 0xEA, 0xF0], coverage(6.0 - ring.abs()));

            // Sağ üst vurgu noktası (#569CD6)
            let dot = (px - 168.0).hypot(py - 88.0) - 9.0;
            blend(&mut color, [0x56, 0x9C, 0xD6], coverage(-dot));

            let idx = (y * SIZE + x) * 4;
            rgba[idx] = (color[0].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[idx + 1] = (color[1].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[idx + 2] = (color[2].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[idx + 3] = (color[3].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}

fn sdf_rounded_box(px: f32, py: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let qx = px.abs() - (half_w - radius);
    let qy = py.abs() - (half_h - radius);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    ox.hypot(oy) + qx.max(qy).min(0.0) - radius
}

fn coverage(signed_inside: f32) -> f32 {
    ((signed_inside + 2.0) / 4.0).clamp(0.0, 1.0)
}

fn blend(dst: &mut [f32; 4], rgb: [u8; 3], alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let src_r = rgb[0] as f32 / 255.0;
    let src_g = rgb[1] as f32 / 255.0;
    let src_b = rgb[2] as f32 / 255.0;
    let inv = 1.0 - alpha;

    let out_a = alpha + dst[3] * inv;
    if out_a <= 0.0 {
        return;
    }
    dst[0] = (src_r * alpha + dst[0] * dst[3] * inv) / out_a;
    dst[1] = (src_g * alpha + dst[1] * dst[3] * inv) / out_a;
    dst[2] = (src_b * alpha + dst[2] * dst[3] * inv) / out_a;
    dst[3] = out_a;
}
