//! Arayüz (egui / eframe) modülü.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Stroke, StrokeKind};

use exif_cleaner::ai_enhance;
use exif_cleaner::ai_models;
use exif_cleaner::exif_filter;
use exif_cleaner::exif_reader::{self, PhotoMetadata};
use exif_cleaner::exif_stripper;
use exif_cleaner::image_ops;
use exif_cleaner::pipeline;
use exif_cleaner::presets::{
    Adjustments, CropAspect, DEFAULT_NAME_TEMPLATE, ImageTransformOptions, MIN_JPEG_QUALITY,
    OutputFormat, ProcessOptions, ProcessReport, ResizeMode, StripMode, default_presets,
};
use exif_cleaner::settings::{self, AppSettings};

const SUPPORTED_PICKER_EXTENSIONS: [&str; 13] = [
    "jpg", "jpeg", "png", "webp", "tif", "tiff", "cr2", "nef", "arw", "dng", "orf", "raf", "rw2",
];
const PREVIEW_MAX_EDGE_PX: u32 = 960;

const AMBER_COLOR: Color32 = Color32::from_rgb(245, 185, 66);
const GREEN_COLOR: Color32 = Color32::from_rgb(82, 196, 125);
const RED_COLOR: Color32 = Color32::from_rgb(230, 98, 98);
const MUTED_COLOR: Color32 = Color32::from_rgb(155, 160, 170);
const GPS_BG_COLOR: Color32 = Color32::from_rgb(56, 44, 18);
const RAW_BG_COLOR: Color32 = Color32::from_rgb(45, 48, 56);
const ACCENT_COLOR: Color32 = Color32::from_rgb(86, 156, 214);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DetailTab {
    #[default]
    Privacy,
    SizeAndFormat,
    Adjustments,
    Ai,
}

#[derive(Clone, Debug)]
enum EntryStatus {
    Ready,
    Cleaned(PathBuf, ProcessReport),
    ReadOnly(String),
    Error(String),
}

#[derive(Clone, Debug)]
struct PhotoEntry {
    metadata: PhotoMetadata,
    status: EntryStatus,
}

enum BatchEvent {
    ItemDone {
        index: usize,
        result: Result<(PathBuf, ProcessReport), String>,
    },
    Finished {
        cancelled: bool,
    },
}

struct BatchWorker {
    rx: mpsc::Receiver<BatchEvent>,
    cancel: Arc<AtomicBool>,
    done: usize,
    total: usize,
    cleaned_count: usize,
    error_count: usize,
    total_original: u64,
    total_output: u64,
    skipped_raw: usize,
    skipped_unsupported: usize,
    skipped_cleaned: usize,
}

struct PreviewCache {
    path: PathBuf,
    before_image: image::DynamicImage,
    before_tex: egui::TextureHandle,
    after_tex: egui::TextureHandle,
    rendered_ops: ImageTransformOptions,
}

pub struct ExifCleanerApp {
    entries: Vec<PhotoEntry>,
    selected_index: Option<usize>,
    global_message: Option<String>,
    settings: AppSettings,
    batch_worker: Option<BatchWorker>,
    pending_single: Option<(usize, Option<StripMode>)>,
    repaint_ctx: Option<egui::Context>,
    active_tab: DetailTab,
    split_pos: f32,
    preview_cache: Option<PreviewCache>,
    preview_error: Option<String>,
    target_kb_text: String,
    exact_w_text: String,
    exact_h_text: String,
    max_edge_text: String,
    percent_text: String,
}

impl Default for ExifCleanerApp {
    fn default() -> Self {
        let settings = settings::load_settings();
        let target_kb_text = settings
            .image_ops
            .target_size_kb
            .map(|v| v.to_string())
            .unwrap_or_default();
        let (max_edge_text, percent_text, exact_w_text, exact_h_text) =
            match settings.image_ops.resize {
                ResizeMode::MaxLongEdge { max_px } => (
                    max_px.to_string(),
                    "50".to_string(),
                    "1920".to_string(),
                    "1080".to_string(),
                ),
                ResizeMode::Percent { percent } => (
                    "2048".to_string(),
                    format!("{percent:.0}"),
                    "1920".to_string(),
                    "1080".to_string(),
                ),
                ResizeMode::Exact { width, height, .. } => (
                    "2048".to_string(),
                    "50".to_string(),
                    width.to_string(),
                    height.to_string(),
                ),
                ResizeMode::None => (
                    "2048".to_string(),
                    "50".to_string(),
                    "1920".to_string(),
                    "1080".to_string(),
                ),
            };

        Self {
            entries: Vec::new(),
            selected_index: None,
            global_message: None,
            settings,
            batch_worker: None,
            pending_single: None,
            repaint_ctx: None,
            active_tab: DetailTab::Privacy,
            split_pos: 0.5,
            preview_cache: None,
            preview_error: None,
            target_kb_text,
            exact_w_text,
            exact_h_text,
            max_edge_text,
            percent_text,
        }
    }
}

impl eframe::App for ExifCleanerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.repaint_ctx = Some(ctx.clone());
        self.start_pending_single(&ctx);
        self.poll_batch_events(&ctx);

        let is_busy = self.batch_worker.is_some();
        let dropped_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped_paths.is_empty() && !is_busy {
            self.add_paths(dropped_paths);
        }

        let is_hovering_files = !is_busy && ctx.input(|i| !i.raw.hovered_files.is_empty());

        if self.entries.is_empty() {
            egui::CentralPanel::default().show(ui, |ui| {
                self.render_empty_state(ui);
            });
        } else {
            self.render_toolbar(ui);
            self.render_status_bar(ui);
            self.render_file_list(ui);
            egui::CentralPanel::default().show(ui, |ui| {
                self.render_detail_panel(&ctx, ui);
            });
        }

        if is_hovering_files {
            render_drop_overlay(&ctx);
        }
    }
}

impl ExifCleanerApp {
    fn persist_settings(&mut self) {
        if let Err(err) = settings::save_settings(&self.settings) {
            self.global_message = Some(format!("Ayar kaydedilemedi: {err}"));
        }
    }

    fn sync_text_fields_from_settings(&mut self) {
        self.target_kb_text = self
            .settings
            .image_ops
            .target_size_kb
            .map(|v| v.to_string())
            .unwrap_or_default();
        match self.settings.image_ops.resize {
            ResizeMode::MaxLongEdge { max_px } => {
                self.max_edge_text = max_px.to_string();
            }
            ResizeMode::Percent { percent } => {
                self.percent_text = format!("{percent:.0}");
            }
            ResizeMode::Exact { width, height, .. } => {
                self.exact_w_text = width.to_string();
                self.exact_h_text = height.to_string();
            }
            ResizeMode::None => {}
        }
    }

    fn open_file_dialog(&mut self) {
        if self.batch_worker.is_some() {
            return;
        }
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Fotoğraflar", &SUPPORTED_PICKER_EXTENSIONS)
            .pick_files()
        {
            self.add_paths(paths);
        }
    }

    fn pick_output_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.settings.output_dir = Some(folder);
            self.persist_settings();
        }
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let collected = collect_supported_files(paths);
        let mut added_count = 0usize;
        let mut skipped_duplicates = 0usize;
        let mut error_count = 0usize;

        for path in collected {
            let normalized = canonicalize_or_raw(&path);
            let already_exists = self
                .entries
                .iter()
                .any(|entry| canonicalize_or_raw(&entry.metadata.file_path) == normalized);

            if already_exists {
                skipped_duplicates += 1;
                continue;
            }

            match exif_reader::read_metadata(&path) {
                Ok(metadata) => {
                    let status = if metadata.is_raw {
                        EntryStatus::ReadOnly(
                            metadata
                                .raw_warning
                                .clone()
                                .unwrap_or_else(|| "RAW dosyası — salt okunur.".to_string()),
                        )
                    } else if !exif_stripper::is_strippable(&path) {
                        EntryStatus::ReadOnly(
                            "Bu formatta işlem desteklenmiyor (salt okunur).".to_string(),
                        )
                    } else {
                        EntryStatus::Ready
                    };

                    self.entries.push(PhotoEntry { metadata, status });
                    added_count += 1;
                }
                Err(err) => {
                    error_count += 1;
                    self.global_message = Some(format!("Okuma hatası: {err}"));
                }
            }
        }

        if self.selected_index.is_none() && !self.entries.is_empty() {
            self.selected_index = Some(0);
        }

        if added_count > 0 || skipped_duplicates > 0 {
            let mut parts = Vec::new();
            if added_count > 0 {
                parts.push(format!("{added_count} dosya eklendi"));
            }
            if skipped_duplicates > 0 {
                parts.push(format!("{skipped_duplicates} çift kayıt atlandı"));
            }
            if error_count > 0 {
                parts.push(format!("{error_count} dosya okunamadı"));
            }
            self.global_message = Some(parts.join(", "));
        }
    }

    /// Tek dosya işlemini kuyruğa alır; UI dizisini bloke etmemek için
    /// `update()` içinde arka plan işçisiyle başlatılır.
    fn clean_single_entry(&mut self, index: usize, override_mode: Option<StripMode>) {
        if self.batch_worker.is_some() {
            return;
        }
        self.pending_single = Some((index, override_mode));
        if let Some(ctx) = &self.repaint_ctx {
            ctx.request_repaint();
        }
    }

    fn start_pending_single(&mut self, ctx: &egui::Context) {
        let Some((index, override_mode)) = self.pending_single.take() else {
            return;
        };
        if self.batch_worker.is_some() {
            return;
        }
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        if matches!(entry.status, EntryStatus::ReadOnly(_)) {
            return;
        }
        let mut options = self.settings.to_process_options();
        if let Some(mode) = override_mode {
            options.strip_mode = mode;
        }
        let jobs = vec![(index, entry.metadata.file_path.clone())];
        self.spawn_worker(ctx, jobs, options, (0, 0, 0));
    }

    fn start_batch_processing(&mut self, ctx: &egui::Context) {
        if self.batch_worker.is_some() {
            return;
        }

        let mut jobs: Vec<(usize, PathBuf)> = Vec::new();
        let mut skipped_raw = 0usize;
        let mut skipped_unsupported = 0usize;
        let mut skipped_cleaned = 0usize;

        for (idx, entry) in self.entries.iter().enumerate() {
            match entry.status {
                EntryStatus::Ready | EntryStatus::Error(_) => {
                    jobs.push((idx, entry.metadata.file_path.clone()));
                }
                EntryStatus::Cleaned(_, _) => {
                    skipped_cleaned += 1;
                }
                EntryStatus::ReadOnly(_) => {
                    if entry.metadata.is_raw {
                        skipped_raw += 1;
                    } else {
                        skipped_unsupported += 1;
                    }
                }
            }
        }

        if jobs.is_empty() {
            self.global_message = Some("İşlenecek uygun dosya yok.".to_string());
            return;
        }

        let options = self.settings.to_process_options();
        self.spawn_worker(
            ctx,
            jobs,
            options,
            (skipped_raw, skipped_unsupported, skipped_cleaned),
        );
    }

    fn spawn_worker(
        &mut self,
        ctx: &egui::Context,
        jobs: Vec<(usize, PathBuf)>,
        options: ProcessOptions,
        skipped: (usize, usize, usize),
    ) {
        let (skipped_raw, skipped_unsupported, skipped_cleaned) = skipped;
        let total = jobs.len();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        let repaint_ctx = ctx.clone();

        thread::spawn(move || {
            let mut cancelled = false;
            for (index, path) in jobs {
                if cancel_worker.load(Ordering::Relaxed) {
                    cancelled = true;
                    break;
                }
                let result = pipeline::process_file(&path, &options);
                if tx.send(BatchEvent::ItemDone { index, result }).is_err() {
                    return;
                }
                repaint_ctx.request_repaint();
            }
            let _ = tx.send(BatchEvent::Finished { cancelled });
            repaint_ctx.request_repaint();
        });

        self.batch_worker = Some(BatchWorker {
            rx,
            cancel,
            done: 0,
            total,
            cleaned_count: 0,
            error_count: 0,
            total_original: 0,
            total_output: 0,
            skipped_raw,
            skipped_unsupported,
            skipped_cleaned,
        });
        self.global_message = Some(format!("İşleniyor: 0 / {total}..."));
    }

    fn poll_batch_events(&mut self, ctx: &egui::Context) {
        let mut finished: Option<bool> = None;

        if let Some(worker) = &mut self.batch_worker {
            while let Ok(event) = worker.rx.try_recv() {
                match event {
                    BatchEvent::ItemDone { index, result } => {
                        worker.done += 1;
                        if let Some(entry) = self.entries.get_mut(index) {
                            match result {
                                Ok((output_path, report)) => {
                                    worker.total_original += report.original_size_bytes;
                                    worker.total_output += report.output_size_bytes;
                                    worker.cleaned_count += 1;
                                    entry.status = EntryStatus::Cleaned(output_path, report);
                                }
                                Err(err) => {
                                    worker.error_count += 1;
                                    entry.status = EntryStatus::Error(err);
                                }
                            }
                        }
                    }
                    BatchEvent::Finished { cancelled } => {
                        finished = Some(cancelled);
                    }
                }
            }
            if finished.is_none() {
                ctx.request_repaint();
            }
        }

        if let Some(cancelled) = finished
            && let Some(worker) = self.batch_worker.take()
        {
            let total_skipped =
                worker.skipped_raw + worker.skipped_unsupported + worker.skipped_cleaned;
            let mut skip_reasons = Vec::new();
            if worker.skipped_raw > 0 {
                skip_reasons.push(format!("{} RAW", worker.skipped_raw));
            }
            if worker.skipped_unsupported > 0 {
                skip_reasons.push(format!("{} salt okunur", worker.skipped_unsupported));
            }
            if worker.skipped_cleaned > 0 {
                skip_reasons.push(format!("{} zaten temiz", worker.skipped_cleaned));
            }
            let skipped_text = if skip_reasons.is_empty() {
                format!("{total_skipped} atlandı")
            } else {
                format!("{total_skipped} atlandı ({})", skip_reasons.join(", "))
            };

            let prefix = if cancelled { "İptal edildi — " } else { "" };
            let savings_text = if worker.total_original > 0 {
                let saved = worker.total_original as i64 - worker.total_output as i64;
                let pct = (saved as f32 / worker.total_original as f32) * 100.0;
                format!(
                    " · Tasarruf: {} → {} ({pct:.1}%)",
                    exif_reader::format_file_size(worker.total_original),
                    exif_reader::format_file_size(worker.total_output),
                )
            } else {
                String::new()
            };

            self.global_message = Some(format!(
                "{prefix}{} dosya işlendi, {skipped_text}, {} hata{savings_text}.",
                worker.cleaned_count, worker.error_count
            ));
        }
    }

    fn ensure_preview_loaded(&mut self, ctx: &egui::Context, path: &Path) {
        let needs_load = self.preview_cache.as_ref().is_none_or(|c| c.path != path);

        if needs_load {
            self.preview_cache = None;
            self.preview_error = None;

            let Some(format) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(exif_stripper::detect_format_from_name)
            else {
                return;
            };

            let raw_bytes = match fs::read(path) {
                Ok(b) => b,
                Err(err) => {
                    self.preview_error = Some(format!("Önizleme okunamadı: {err}"));
                    return;
                }
            };
            let (_, source_exif) = exif_stripper::extract_icc_and_exif(&raw_bytes, format);
            let orientation = source_exif
                .as_deref()
                .and_then(exif_filter::read_orientation);
            let decoded = match image_ops::decode_image(&raw_bytes, format) {
                Ok(img) => img,
                Err(err) => {
                    self.preview_error = Some(err);
                    return;
                }
            };
            let oriented = image_ops::apply_orientation(decoded, orientation);
            let before_image = match image_ops::resize_image(
                oriented,
                ResizeMode::MaxLongEdge {
                    max_px: PREVIEW_MAX_EDGE_PX,
                },
            ) {
                Ok(img) => img,
                Err(err) => {
                    self.preview_error = Some(err);
                    return;
                }
            };

            let before_tex = load_color_texture(ctx, "preview_before", &before_image);
            let after_image = render_after_proxy(&before_image, &self.settings.image_ops);
            let after_tex = load_color_texture(ctx, "preview_after", &after_image);

            self.preview_cache = Some(PreviewCache {
                path: path.to_path_buf(),
                before_image,
                before_tex,
                after_tex,
                rendered_ops: self.settings.image_ops.clone(),
            });
            return;
        }

        if let Some(cache) = &mut self.preview_cache
            && cache.rendered_ops != self.settings.image_ops
        {
            let after_image = render_after_proxy(&cache.before_image, &self.settings.image_ops);
            cache.after_tex = load_color_texture(ctx, "preview_after", &after_image);
            cache.rendered_ops = self.settings.image_ops.clone();
        }
    }

    fn has_cleanable_entries(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry.status, EntryStatus::Ready | EntryStatus::Error(_)))
    }

    fn render_empty_state(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        ui.allocate_ui_with_layout(
            available,
            Layout::centered_and_justified(egui::Direction::TopDown),
            |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(32))
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0, Color32::from_gray(70)))
                    .fill(Color32::from_gray(30))
                    .show(ui, |ui| {
                        ui.set_max_width(440.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Fotoğrafları veya klasörü buraya sürükleyin")
                                    .size(20.0)
                                    .strong(),
                            );
                            ui.add_space(14.0);
                            if ui
                                .add_sized([150.0, 34.0], egui::Button::new("Dosya Seç"))
                                .clicked()
                            {
                                self.open_file_dialog();
                            }
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new(
                                    "Okuma: JPG, JPEG, PNG, WebP, TIFF, CR2, NEF, ARW, DNG",
                                )
                                .size(12.0)
                                .color(MUTED_COLOR),
                            );
                            ui.label(
                                RichText::new("İşleme & kayıpsız temizleme: JPG, PNG, WebP")
                                    .size(12.0)
                                    .color(MUTED_COLOR),
                            );
                            if let Some(msg) = &self.global_message {
                                ui.add_space(10.0);
                                ui.label(RichText::new(msg).size(12.0).color(AMBER_COLOR));
                            }
                        });
                    });
            },
        );
    }

    fn render_toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let is_busy = self.batch_worker.is_some();
        let presets = default_presets();
        let active_preset_name = presets
            .iter()
            .find(|p| {
                p.strip_mode == self.settings.strip_mode && p.image_ops == self.settings.image_ops
            })
            .map(|p| p.name.as_str())
            .unwrap_or("Özel");

        egui::Panel::top("toolbar").exact_size(44.0).show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(4.0);
                if ui
                    .add_enabled(!is_busy, egui::Button::new("Dosya Ekle"))
                    .clicked()
                {
                    self.open_file_dialog();
                }

                ui.add_space(6.0);
                let mut chosen_preset: Option<(StripMode, ImageTransformOptions)> = None;
                egui::ComboBox::from_id_salt("preset_combo")
                    .selected_text(format!("Profil: {active_preset_name}"))
                    .width(205.0)
                    .show_ui(ui, |ui| {
                        for preset in &presets {
                            let selected = preset.strip_mode == self.settings.strip_mode
                                && preset.image_ops == self.settings.image_ops;
                            if ui
                                .selectable_label(selected, &preset.name)
                                .on_hover_text(&preset.description)
                                .clicked()
                            {
                                chosen_preset = Some((preset.strip_mode, preset.image_ops.clone()));
                            }
                        }
                    });
                if let Some((mode, ops)) = chosen_preset
                    && !is_busy
                {
                    self.settings.strip_mode = mode;
                    self.settings.image_ops = ops;
                    self.sync_text_fields_from_settings();
                    self.persist_settings();
                }

                if ui
                    .add_enabled(!is_busy, egui::Button::new("Listeyi Temizle"))
                    .clicked()
                {
                    self.entries.clear();
                    self.selected_index = None;
                    self.preview_cache = None;
                    self.global_message = None;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(4.0);
                    if let Some(worker) = &self.batch_worker {
                        if ui.button("Durdur").clicked() {
                            worker.cancel.store(true, Ordering::Relaxed);
                        }
                    } else {
                        let enabled = self.has_cleanable_entries();
                        if ui
                            .add_enabled(enabled, egui::Button::new("Tümünü Uygula"))
                            .clicked()
                        {
                            self.start_batch_processing(&ctx);
                        }
                    }
                });
            });
        });
    }

    fn render_status_bar(&self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status_bar")
            .exact_size(30.0)
            .show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some(worker) = &self.batch_worker {
                        let progress = if worker.total == 0 {
                            0.0
                        } else {
                            worker.done as f32 / worker.total as f32
                        };
                        ui.add(
                            egui::ProgressBar::new(progress)
                                .desired_width(180.0)
                                .text(format!("{} / {}", worker.done, worker.total)),
                        );
                        ui.add_space(8.0);
                        if worker.total_original > 0 {
                            let saved = worker.total_original as i64 - worker.total_output as i64;
                            let pct = (saved as f32 / worker.total_original as f32) * 100.0;
                            ui.label(
                                RichText::new(format!(
                                    "Tasarruf: {} → {} ({pct:.1}%)",
                                    exif_reader::format_file_size(worker.total_original),
                                    exif_reader::format_file_size(worker.total_output),
                                ))
                                .size(12.0)
                                .color(GREEN_COLOR),
                            );
                        }
                    } else {
                        let text = self
                            .global_message
                            .as_deref()
                            .unwrap_or("Hazır — görsel işlem kapalıyken kayıpsız mod kullanılır.");
                        ui.label(RichText::new(text).size(12.0).color(MUTED_COLOR));
                    }
                });
            });
    }

    fn render_file_list(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("file_list")
            .default_size(220.0)
            .size_range(160.0..=320.0)
            .resizable(true)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Dosyalar ({})", self.entries.len()))
                        .size(12.0)
                        .color(MUTED_COLOR),
                );
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut new_selection = self.selected_index;
                    for (idx, entry) in self.entries.iter().enumerate() {
                        let is_selected = self.selected_index == Some(idx);
                        let has_gps = entry.metadata.gps_coords.is_some();

                        let row_fill = if is_selected {
                            Color32::from_gray(52)
                        } else {
                            Color32::TRANSPARENT
                        };

                        let response = egui::Frame::new()
                            .fill(row_fill)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        if has_gps {
                                            ui.label(
                                                RichText::new("●").size(11.0).color(AMBER_COLOR),
                                            )
                                            .on_hover_text("GPS verisi içeriyor");
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&entry.metadata.file_name).strong(),
                                            )
                                            .truncate(),
                                        );
                                    });

                                    match &entry.status {
                                        EntryStatus::Ready => {
                                            ui.label(
                                                RichText::new("İşlenmeye hazır")
                                                    .size(11.0)
                                                    .color(MUTED_COLOR),
                                            );
                                        }
                                        EntryStatus::Cleaned(_, report) => {
                                            let label = if report.target_size_missed {
                                                "⚠ Kaydedildi (hedef aşıldı)".to_string()
                                            } else {
                                                format!(
                                                    "✓ {:.1}% tasarruf",
                                                    report.saved_percent.max(0.0)
                                                )
                                            };
                                            let color = if report.target_size_missed {
                                                AMBER_COLOR
                                            } else {
                                                GREEN_COLOR
                                            };
                                            ui.label(RichText::new(label).size(11.0).color(color));
                                        }
                                        EntryStatus::ReadOnly(_) => {
                                            ui.label(
                                                RichText::new("Salt Okunur")
                                                    .size(11.0)
                                                    .color(AMBER_COLOR),
                                            );
                                        }
                                        EntryStatus::Error(_) => {
                                            ui.label(
                                                RichText::new("Hata").size(11.0).color(RED_COLOR),
                                            );
                                        }
                                    }
                                });
                            })
                            .response
                            .interact(egui::Sense::click());

                        if response.clicked() {
                            new_selection = Some(idx);
                        }
                        ui.add_space(2.0);
                    }
                    self.selected_index = new_selection;
                });
            });
    }

    fn render_preview_widget(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.preview_error {
            ui.label(RichText::new(err).size(11.0).color(RED_COLOR));
            return;
        }
        let Some(cache) = &self.preview_cache else {
            return;
        };

        let img_size = cache.after_tex.resolution_vec2();
        if img_size.x <= 0.0 || img_size.y <= 0.0 {
            return;
        }

        let max_w = ui.available_width().max(200.0);
        let max_h = 220.0;
        let scale = (max_w / img_size.x).min(max_h / img_size.y).min(1.0);
        let display_size = img_size * scale;

        egui::Frame::new()
            .fill(Color32::from_gray(20))
            .stroke(Stroke::new(1.0, Color32::from_gray(55)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let (rect, response) =
                        ui.allocate_exact_size(display_size, egui::Sense::click_and_drag());
                    if (response.dragged() || response.clicked())
                        && let Some(pos) = response.interact_pointer_pos()
                    {
                        self.split_pos = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    }

                    let painter = ui.painter();
                    let full_uv =
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    painter.image(cache.after_tex.id(), rect, full_uv, Color32::WHITE);

                    let split_x = rect.left() + rect.width() * self.split_pos;
                    let left_rect =
                        egui::Rect::from_min_max(rect.min, egui::pos2(split_x, rect.bottom()));
                    let left_uv = egui::Rect::from_min_max(
                        egui::pos2(0.0, 0.0),
                        egui::pos2(self.split_pos, 1.0),
                    );
                    painter.image(cache.before_tex.id(), left_rect, left_uv, Color32::WHITE);

                    painter.line_segment(
                        [
                            egui::pos2(split_x, rect.top()),
                            egui::pos2(split_x, rect.bottom()),
                        ],
                        Stroke::new(2.0, ACCENT_COLOR),
                    );
                    painter.circle_filled(egui::pos2(split_x, rect.center().y), 6.0, ACCENT_COLOR);
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Önce  ◀  sürükleyin  ▶  Sonra (önizleme maks 960px)")
                            .size(11.0)
                            .color(MUTED_COLOR),
                    );
                });
            });
    }

    fn render_privacy_tab(
        &mut self,
        ui: &mut egui::Ui,
        meta: &PhotoMetadata,
        status: &EntryStatus,
    ) {
        let is_busy = self.batch_worker.is_some();
        let mut settings_changed = false;

        egui::Frame::new()
            .fill(Color32::from_gray(28))
            .stroke(Stroke::new(1.0, Color32::from_gray(52)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(!is_busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for mode in StripMode::all_variants() {
                            let selected = self.settings.strip_mode == mode;
                            if ui.selectable_label(selected, mode.label()).clicked() && !selected {
                                self.settings.strip_mode = mode;
                                settings_changed = true;
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Çıktı Klasörü:")
                                .size(12.0)
                                .color(MUTED_COLOR),
                        );
                        let folder_label = self
                            .settings
                            .output_dir
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "Orijinal ile aynı klasör".to_string());
                        ui.add(egui::Label::new(RichText::new(folder_label).size(12.0)).truncate());
                        if ui.small_button("Seç").clicked() {
                            self.pick_output_folder();
                        }
                        if self.settings.output_dir.is_some()
                            && ui.small_button("Sıfırla").clicked()
                        {
                            self.settings.output_dir = None;
                            settings_changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Ad Şablonu:").size(12.0).color(MUTED_COLOR));
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.settings.name_template)
                                .desired_width(150.0)
                                .hint_text(DEFAULT_NAME_TEMPLATE),
                        );
                        if edit.changed() {
                            settings_changed = true;
                        }
                        let preview = exif_stripper::preview_output_name(
                            &meta.file_name,
                            &self.settings.name_template,
                        );
                        ui.label(
                            RichText::new(format!("→ {preview}"))
                                .size(11.0)
                                .color(MUTED_COLOR),
                        );
                    });
                });
            });

        if settings_changed {
            self.persist_settings();
        }

        ui.add_space(8.0);
        if let Some((lat, lon)) = meta.gps_coords {
            egui::Frame::new()
                .fill(GPS_BG_COLOR)
                .stroke(Stroke::new(1.0, AMBER_COLOR))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!(
                            "⚠ Konum verisi (GPS) içeriyor ({lat:.5}, {lon:.5})"
                        ))
                        .color(AMBER_COLOR)
                        .strong(),
                    );
                });
            ui.add_space(8.0);
        }

        if let EntryStatus::ReadOnly(reason) = status {
            egui::Frame::new()
                .fill(RAW_BG_COLOR)
                .stroke(Stroke::new(1.0, Color32::from_gray(90)))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(reason).color(AMBER_COLOR));
                });
            ui.add_space(8.0);
        }

        egui::Frame::new()
            .fill(Color32::from_gray(30))
            .stroke(Stroke::new(1.0, Color32::from_gray(55)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("metadata_grid")
                    .num_columns(2)
                    .spacing([20.0, 6.0])
                    .striped(true)
                    .show(ui, |ui| {
                        render_grid_row(ui, "Dosya Adı", &meta.file_name);
                        render_grid_row(
                            ui,
                            "Boyut",
                            &exif_reader::format_file_size(meta.file_size_bytes),
                        );
                        render_grid_row(ui, "Kamera", &format_camera(meta));
                        render_grid_row(ui, "Lens", opt_text(&meta.lens_model));
                        render_grid_row(ui, "ISO", opt_text(&meta.iso));
                        render_grid_row(ui, "Diyafram", opt_text(&meta.aperture));
                        render_grid_row(ui, "Enstantane", opt_text(&meta.shutter_speed));
                        render_grid_row(ui, "Odak Uzaklığı", opt_text(&meta.focal_length));
                        render_grid_row(ui, "Tarih", opt_text(&meta.date_taken));
                        let gps_text = meta
                            .gps_coords
                            .map(|(lat, lon)| format!("{lat:.6}, {lon:.6}"))
                            .unwrap_or_else(|| "Yok".to_string());
                        render_grid_row(ui, "GPS", &gps_text);
                        render_grid_row(
                            ui,
                            "EXIF Durumu",
                            if meta.has_exif { "Var" } else { "Yok" },
                        );
                    });
            });
    }

    fn render_size_format_tab(&mut self, ui: &mut egui::Ui) {
        let is_busy = self.batch_worker.is_some();
        let mut changed = false;

        egui::Frame::new()
            .fill(Color32::from_gray(28))
            .stroke(Stroke::new(1.0, Color32::from_gray(52)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(!is_busy, |ui| {
                    ui.label(RichText::new("Çıktı Formatı").size(12.0).color(MUTED_COLOR));
                    ui.horizontal_wrapped(|ui| {
                        for fmt in OutputFormat::all_variants() {
                            let selected = self.settings.image_ops.output_format == fmt;
                            if ui.selectable_label(selected, fmt.label()).clicked() && !selected {
                                self.settings.image_ops.output_format = fmt;
                                changed = true;
                            }
                        }
                    });

                    ui.add_space(8.0);
                    let jpeg_controls_active = matches!(
                        self.settings.image_ops.output_format,
                        OutputFormat::Jpeg | OutputFormat::Keep
                    );
                    if jpeg_controls_active {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("JPEG Kalitesi:").size(12.0).color(MUTED_COLOR));
                            let mut q = self.settings.image_ops.jpeg_quality as u32;
                            if ui
                                .add(egui::Slider::new(&mut q, MIN_JPEG_QUALITY as u32..=100))
                                .changed()
                            {
                                self.settings.image_ops.jpeg_quality = q as u8;
                                changed = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Hedef KB (opsiyonel):")
                                    .size(12.0)
                                    .color(MUTED_COLOR),
                            );
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.target_kb_text)
                                    .desired_width(80.0)
                                    .hint_text("ör. 500"),
                            );
                            if resp.changed() {
                                let parsed = self.target_kb_text.trim().parse::<u32>().ok().filter(|&v| v > 0);
                                self.settings.image_ops.target_size_kb = parsed;
                                changed = true;
                            }
                            if self.settings.image_ops.target_size_kb.is_some()
                                && ui.small_button("Temizle").clicked()
                            {
                                self.target_kb_text.clear();
                                self.settings.image_ops.target_size_kb = None;
                                changed = true;
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new("Kalite ve hedef KB yalnızca JPEG için geçerlidir (PNG/WebP kayıpsızdır).")
                                .size(11.0)
                                .color(MUTED_COLOR),
                        );
                    }

                    ui.separator();
                    ui.label(RichText::new("Yeniden Boyutlandırma").size(12.0).color(MUTED_COLOR));
                    let active_kind = match self.settings.image_ops.resize {
                        ResizeMode::None => 0,
                        ResizeMode::MaxLongEdge { .. } => 1,
                        ResizeMode::Percent { .. } => 2,
                        ResizeMode::Exact { .. } => 3,
                    };
                    ui.horizontal_wrapped(|ui| {
                        for (kind, label) in [(0, "Yok"), (1, "Uzun Kenar"), (2, "Yüzde"), (3, "Özel")] {
                            if ui.selectable_label(active_kind == kind, label).clicked()
                                && active_kind != kind
                            {
                                self.settings.image_ops.resize = match kind {
                                    1 => ResizeMode::MaxLongEdge {
                                        max_px: self.max_edge_text.parse().unwrap_or(2048),
                                    },
                                    2 => ResizeMode::Percent {
                                        percent: self.percent_text.parse().unwrap_or(50.0),
                                    },
                                    3 => ResizeMode::Exact {
                                        width: self.exact_w_text.parse().unwrap_or(1920),
                                        height: self.exact_h_text.parse().unwrap_or(1080),
                                        keep_aspect: true,
                                    },
                                    _ => ResizeMode::None,
                                };
                                changed = true;
                            }
                        }
                    });

                    match self.settings.image_ops.resize {
                        ResizeMode::None => {}
                        ResizeMode::MaxLongEdge { .. } => {
                            ui.horizontal(|ui| {
                                ui.label("Maksimum px:");
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.max_edge_text)
                                            .desired_width(80.0),
                                    )
                                    .changed()
                                    && let Ok(v) = self.max_edge_text.trim().parse::<u32>()
                                    && v > 0
                                {
                                    self.settings.image_ops.resize = ResizeMode::MaxLongEdge { max_px: v };
                                    changed = true;
                                }
                            });
                        }
                        ResizeMode::Percent { .. } => {
                            ui.horizontal(|ui| {
                                ui.label("Yüzde (%):");
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.percent_text)
                                            .desired_width(80.0),
                                    )
                                    .changed()
                                    && let Ok(v) = self.percent_text.trim().parse::<f32>()
                                    && v > 0.0
                                {
                                    self.settings.image_ops.resize =
                                        ResizeMode::Percent { percent: v.clamp(1.0, 400.0) };
                                    changed = true;
                                }
                            });
                        }
                        ResizeMode::Exact { keep_aspect, .. } => {
                            ui.horizontal(|ui| {
                                ui.label("G:");
                                let w_chg = ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.exact_w_text)
                                            .desired_width(64.0),
                                    )
                                    .changed();
                                ui.label("Y:");
                                let h_chg = ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.exact_h_text)
                                            .desired_width(64.0),
                                    )
                                    .changed();
                                let mut ka = keep_aspect;
                                let ka_chg = ui.checkbox(&mut ka, "Oranı koru").changed();
                                if (w_chg || h_chg || ka_chg)
                                    && let (Ok(w), Ok(h)) = (
                                        self.exact_w_text.trim().parse::<u32>(),
                                        self.exact_h_text.trim().parse::<u32>(),
                                    )
                                    && w > 0
                                    && h > 0
                                {
                                    self.settings.image_ops.resize = ResizeMode::Exact {
                                        width: w,
                                        height: h,
                                        keep_aspect: ka,
                                    };
                                    changed = true;
                                }
                            });
                        }
                    }
                });
            });

        if changed {
            self.persist_settings();
        }
    }

    fn render_adjustments_tab(&mut self, ui: &mut egui::Ui) {
        let is_busy = self.batch_worker.is_some();
        let mut changed = false;

        egui::Frame::new()
            .fill(Color32::from_gray(28))
            .stroke(Stroke::new(1.0, Color32::from_gray(52)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(!is_busy, |ui| {
                    let adj = &mut self.settings.image_ops.adjustments;
                    egui::Grid::new("adjustments_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Parlaklık:");
                            changed |= ui
                                .add(egui::Slider::new(&mut adj.brightness, -100.0..=100.0))
                                .changed();
                            ui.end_row();
                            ui.label("Kontrast:");
                            changed |= ui
                                .add(egui::Slider::new(&mut adj.contrast, -100.0..=100.0))
                                .changed();
                            ui.end_row();
                            ui.label("Doygunluk:");
                            changed |= ui
                                .add(egui::Slider::new(&mut adj.saturation, -100.0..=100.0))
                                .changed();
                            ui.end_row();
                            ui.label("Keskinlik:");
                            changed |= ui
                                .add(egui::Slider::new(&mut adj.sharpen, 0.0..=100.0))
                                .changed();
                            ui.end_row();
                        });

                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("⟲ 90° Sol").clicked() {
                            adj.rotation = adj.rotation.rotate_left();
                            changed = true;
                        }
                        if ui.button("⟳ 90° Sağ").clicked() {
                            adj.rotation = adj.rotation.rotate_right();
                            changed = true;
                        }
                        changed |= ui
                            .checkbox(&mut adj.flip_horizontal, "Yatay Çevir")
                            .changed();
                        changed |= ui.checkbox(&mut adj.flip_vertical, "Dikey Çevir").changed();
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Kırpma:").size(12.0).color(MUTED_COLOR));
                        for aspect in CropAspect::all_variants() {
                            let selected = adj.crop_aspect == aspect;
                            if ui.selectable_label(selected, aspect.label()).clicked() && !selected
                            {
                                adj.crop_aspect = aspect;
                                changed = true;
                            }
                        }
                    });

                    ui.add_space(8.0);
                    if ui.button("Ayarları Sıfırla").clicked() {
                        *adj = Adjustments::default();
                        changed = true;
                    }
                });
            });

        if changed {
            self.persist_settings();
        }
    }

    fn render_ai_tab(&mut self, ui: &mut egui::Ui) {
        let is_busy = self.batch_worker.is_some();
        let ai_compiled = ai_enhance::is_ai_compiled();
        let mut changed = false;

        if !ai_compiled {
            egui::Frame::new()
                .fill(RAW_BG_COLOR)
                .stroke(Stroke::new(1.0, Color32::from_gray(90)))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(
                            "Bu sürüm ultra hafif Standart sürümdür (ONNX Runtime dahil değil). \
                             Modelleri şimdiden içe aktarabilirsiniz; çalıştırmak için AI Edition \
                             (--features ai) derlemesini kullanın.",
                        )
                        .size(12.0)
                        .color(AMBER_COLOR),
                    );
                });
            ui.add_space(8.0);
        }

        let models_dir = ai_models::models_dir();
        let installed = models_dir
            .as_deref()
            .map(ai_models::list_installed_models)
            .unwrap_or_default();
        let catalog = ai_models::default_model_catalog();

        egui::Frame::new()
            .fill(Color32::from_gray(28))
            .stroke(Stroke::new(1.0, Color32::from_gray(52)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(!is_busy, |ui| {
                    if ai_compiled {
                        let ai = &mut self.settings.image_ops.ai;
                        changed |= ui
                            .checkbox(&mut ai.enabled, "AI İyileştirmeyi Etkinleştir")
                            .changed();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Karo (Tile):").size(12.0).color(MUTED_COLOR));
                            for size in [256u32, 512u32] {
                                if ui
                                    .selectable_label(ai.tile_size == size, format!("{size}px"))
                                    .clicked()
                                    && ai.tile_size != size
                                {
                                    ai.tile_size = size;
                                    changed = true;
                                }
                            }
                            ui.add_space(8.0);
                            ui.label(RichText::new("Ölçek:").size(12.0).color(MUTED_COLOR));
                            for scale in [1u32, 4u32] {
                                if ui
                                    .selectable_label(ai.scale_factor == scale, format!("{scale}×"))
                                    .clicked()
                                    && ai.scale_factor != scale
                                {
                                    ai.scale_factor = scale;
                                    changed = true;
                                }
                            }
                        });
                        ui.label(
                            RichText::new("Güvenli maksimum çıktı sınırı: 64 MP (OOM koruması)")
                                .size(11.0)
                                .color(MUTED_COLOR),
                        );
                        ui.separator();
                    }

                    ui.label(
                        RichText::new("Gömülü Hafif Modeller (~6.4 MB toplam)")
                            .size(12.0)
                            .strong()
                            .color(ACCENT_COLOR),
                    );
                    ui.add_space(6.0);
                    for spec in &catalog {
                        let selected = self.settings.image_ops.ai.model_id.as_deref()
                            == Some(spec.id.as_str())
                            && self.settings.image_ops.ai.custom_model_path.is_none();

                        ui.horizontal_wrapped(|ui| {
                            let badge = if ai_compiled { "●" } else { "○" };
                            let badge_color = if ai_compiled {
                                GREEN_COLOR
                            } else {
                                MUTED_COLOR
                            };
                            ui.label(RichText::new(badge).color(badge_color));
                            if ui
                                .selectable_label(
                                    selected,
                                    format!(
                                        "{} (~{:.2} MB · {})",
                                        spec.name,
                                        spec.approx_size_mb,
                                        spec.task.label()
                                    ),
                                )
                                .on_hover_text(&spec.description)
                                .clicked()
                            {
                                self.settings.image_ops.ai.model_id = Some(spec.id.clone());
                                self.settings.image_ops.ai.scale_factor = spec.scale_factor;
                                self.settings.image_ops.ai.tile_size = spec.recommended_tile_size;
                                self.settings.image_ops.ai.custom_model_path = None;
                                changed = true;
                            }
                        });
                    }

                    ui.add_space(6.0);
                    egui::CollapsingHeader::new("Özel .onnx (Gelişmiş)")
                        .default_open(self.settings.image_ops.ai.custom_model_path.is_some())
                        .show(ui, |ui| {
                            if ui.small_button("Yerel .onnx İçe Aktar").clicked()
                                && let Some(src) = rfd::FileDialog::new()
                                    .add_filter("ONNX Model", &["onnx"])
                                    .pick_file()
                                && let Some(dir) = &models_dir
                            {
                                match ai_models::import_local_model(&src, dir, None) {
                                    Ok(dst) => {
                                        self.settings.image_ops.ai.custom_model_path =
                                            Some(dst.clone());
                                        self.global_message = Some(format!(
                                            "✓ Model içe aktarıldı: {}",
                                            dst.display()
                                        ));
                                        changed = true;
                                    }
                                    Err(err) => {
                                        self.global_message = Some(format!("Model hatası: {err}"));
                                    }
                                }
                            }

                            if !installed.is_empty() {
                                ui.add_space(4.0);
                                for model in &installed {
                                    ui.horizontal(|ui| {
                                        let is_selected =
                                            self.settings.image_ops.ai.custom_model_path.as_deref()
                                                == Some(model.path.as_path());
                                        if ui
                                            .selectable_label(
                                                is_selected,
                                                format!(
                                                    "{} ({})",
                                                    model.file_name,
                                                    exif_reader::format_file_size(model.size_bytes)
                                                ),
                                            )
                                            .clicked()
                                        {
                                            self.settings.image_ops.ai.custom_model_path =
                                                Some(model.path.clone());
                                            changed = true;
                                        }
                                        if ui.small_button("Sil").clicked() {
                                            match ai_models::delete_installed_model(&model.path) {
                                                Ok(()) => {
                                                    if is_selected {
                                                        self.settings
                                                            .image_ops
                                                            .ai
                                                            .custom_model_path = None;
                                                        changed = true;
                                                    }
                                                    self.global_message = Some(format!(
                                                        "Model silindi: {}",
                                                        model.file_name
                                                    ));
                                                }
                                                Err(err) => {
                                                    self.global_message =
                                                        Some(format!("Hata: {err}"));
                                                }
                                            }
                                        }
                                    });
                                }
                            }
                        });
                });
            });

        if changed {
            self.persist_settings();
        }
    }

    fn render_detail_panel(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let Some(index) = self.selected_index else {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Soldaki listeden bir fotoğraf seçin.").color(MUTED_COLOR));
            });
            return;
        };

        let Some(entry) = self.entries.get(index).cloned() else {
            return;
        };
        let meta = &entry.metadata;
        let is_busy = self.batch_worker.is_some();

        if !meta.is_raw && exif_stripper::is_strippable(&meta.file_path) {
            self.ensure_preview_loaded(ctx, &meta.file_path);
        } else {
            self.preview_cache = None;
            self.preview_error = None;
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading(&meta.file_name);
            ui.label(
                RichText::new(meta.file_path.display().to_string())
                    .size(11.0)
                    .color(MUTED_COLOR),
            );
            ui.add_space(8.0);

            if self.preview_cache.is_some() || self.preview_error.is_some() {
                self.render_preview_widget(ui);
                ui.add_space(8.0);
            }

            // 4 sade sekme
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.active_tab, DetailTab::Privacy, "Gizlilik & Çıktı");
                ui.selectable_value(
                    &mut self.active_tab,
                    DetailTab::SizeAndFormat,
                    "Boyut & Format",
                );
                ui.selectable_value(&mut self.active_tab, DetailTab::Adjustments, "Ayarlar");
                ui.selectable_value(&mut self.active_tab, DetailTab::Ai, "AI");
            });
            ui.separator();

            match self.active_tab {
                DetailTab::Privacy => self.render_privacy_tab(ui, meta, &entry.status),
                DetailTab::SizeAndFormat => self.render_size_format_tab(ui),
                DetailTab::Adjustments => self.render_adjustments_tab(ui),
                DetailTab::Ai => self.render_ai_tab(ui),
            }

            ui.add_space(12.0);
            let mode_badge = if self.settings.image_ops.is_active() {
                "Yeniden encode (görsel işlem aktif)"
            } else {
                "Kayıpsız mod"
            };
            ui.label(RichText::new(mode_badge).size(11.0).color(MUTED_COLOR));
            ui.add_space(4.0);

            match &entry.status {
                EntryStatus::ReadOnly(reason) => {
                    ui.add_enabled(false, egui::Button::new("Uygula ve Kaydet"));
                    ui.add_space(4.0);
                    ui.label(RichText::new(reason).size(12.0).color(MUTED_COLOR));
                }
                EntryStatus::Cleaned(output_path, report) => {
                    let output_name = output_path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| output_path.display().to_string());
                    ui.horizontal_wrapped(|ui| {
                        let color = if report.target_size_missed {
                            AMBER_COLOR
                        } else {
                            GREEN_COLOR
                        };
                        ui.label(
                            RichText::new(format!(
                                "✓ {output_name} · {} ({} ms)",
                                format_savings_summary(report),
                                report.duration_ms
                            ))
                            .color(color),
                        );
                        if ui
                            .add_enabled(!is_busy, egui::Button::new("Tekrar Uygula"))
                            .clicked()
                        {
                            self.clean_single_entry(index, None);
                        }
                    });
                    if let Some(warning) = &report.warning {
                        ui.label(
                            RichText::new(format!("⚠ {warning}"))
                                .size(12.0)
                                .color(AMBER_COLOR),
                        );
                    }
                }
                EntryStatus::Error(err) => {
                    ui.label(RichText::new(format!("Hata: {err}")).color(RED_COLOR));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!is_busy, egui::Button::new("Tekrar Dene"))
                            .clicked()
                        {
                            self.clean_single_entry(index, None);
                        }
                        if pipeline::is_xmp_gps_error(err)
                            && ui
                                .add_enabled(
                                    !is_busy,
                                    egui::Button::new("Tümünü Sil (All) ile Yeniden Dene"),
                                )
                                .clicked()
                        {
                            self.clean_single_entry(index, Some(StripMode::All));
                        }
                    });
                }
                EntryStatus::Ready => {
                    if ui
                        .add_enabled(
                            !is_busy,
                            egui::Button::new("Uygula ve Kaydet").min_size(egui::vec2(170.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.clean_single_entry(index, None);
                    }
                }
            }
        });
    }
}

fn render_after_proxy(
    before: &image::DynamicImage,
    options: &ImageTransformOptions,
) -> image::DynamicImage {
    let mut after = image_ops::apply_transforms(before.clone(), &options.adjustments);
    after = image_ops::apply_adjustments(after, &options.adjustments);
    after
}

fn load_color_texture(
    ctx: &egui::Context,
    name: &str,
    img: &image::DynamicImage,
) -> egui::TextureHandle {
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR)
}

fn format_savings_summary(report: &ProcessReport) -> String {
    let dims = match (report.output_width, report.output_height) {
        (Some(w), Some(h)) => format!(" · {w}×{h}"),
        _ => String::new(),
    };
    format!(
        "{} → {} ({:.1}%){dims}",
        exif_reader::format_file_size(report.original_size_bytes),
        exif_reader::format_file_size(report.output_size_bytes),
        report.saved_percent.max(0.0),
    )
}

fn collect_supported_files(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        collect_path_recursive(&path, &mut out);
    }
    out
}

fn collect_path_recursive(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let Ok(read_dir) = fs::read_dir(path) else {
            return;
        };
        for entry in read_dir.flatten() {
            collect_path_recursive(&entry.path(), out);
        }
        return;
    }

    if path.is_file()
        && let Some(ext) = path.extension().and_then(|e| e.to_str())
        && SUPPORTED_PICKER_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
    {
        out.push(path.to_path_buf());
    }
}

fn render_grid_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).color(MUTED_COLOR));
    ui.label(value);
    ui.end_row();
}

fn opt_text(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or("—")
}

fn format_camera(meta: &PhotoMetadata) -> String {
    match (&meta.camera_make, &meta.camera_model) {
        (Some(make), Some(model)) => format!("{make} {model}"),
        (Some(make), None) => make.clone(),
        (None, Some(model)) => model.clone(),
        (None, None) => "—".to_string(),
    }
}

fn canonicalize_or_raw(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn render_drop_overlay(ctx: &egui::Context) {
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("drop_overlay"),
    ));
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(20, 32, 48, 170),
    );
    painter.rect_stroke(
        rect.shrink(12.0),
        CornerRadius::same(8),
        Stroke::new(2.0, ACCENT_COLOR),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Bırakmak için fareyi serbest bırakın",
        egui::FontId::proportional(20.0),
        Color32::WHITE,
    );
}
