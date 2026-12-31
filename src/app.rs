//! Arayüz (egui / eframe) modülü.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Stroke, StrokeKind};

use exif_cleaner::exif_reader::{self, PhotoMetadata};
use exif_cleaner::exif_stripper;
use exif_cleaner::pipeline;
use exif_cleaner::presets::{DEFAULT_NAME_TEMPLATE, ProcessReport, StripMode, default_presets};
use exif_cleaner::settings::{self, AppSettings};

const SUPPORTED_PICKER_EXTENSIONS: [&str; 13] = [
    "jpg", "jpeg", "png", "webp", "tif", "tiff", "cr2", "nef", "arw", "dng", "orf", "raf", "rw2",
];

const AMBER_COLOR: Color32 = Color32::from_rgb(245, 185, 66);
const GREEN_COLOR: Color32 = Color32::from_rgb(82, 196, 125);
const RED_COLOR: Color32 = Color32::from_rgb(230, 98, 98);
const MUTED_COLOR: Color32 = Color32::from_rgb(155, 160, 170);
const GPS_BG_COLOR: Color32 = Color32::from_rgb(56, 44, 18);
const RAW_BG_COLOR: Color32 = Color32::from_rgb(45, 48, 56);
const ACCENT_COLOR: Color32 = Color32::from_rgb(86, 156, 214);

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

pub struct ExifCleanerApp {
    entries: Vec<PhotoEntry>,
    selected_index: Option<usize>,
    global_message: Option<String>,
    settings: AppSettings,
    batch_worker: Option<BatchWorker>,
}

impl Default for ExifCleanerApp {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            selected_index: None,
            global_message: None,
            settings: settings::load_settings(),
            batch_worker: None,
        }
    }
}

impl eframe::App for ExifCleanerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.poll_batch_events(&ctx);

        // Sürükle-bırak edilen dosya/klasörleri yakala (toplu işlem sürerken kilitle).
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
                self.render_detail_panel(ui);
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
                            "Bu formatta kayıpsız temizleme desteklenmiyor (salt okunur)."
                                .to_string(),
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

    fn clean_single_entry(&mut self, index: usize, override_mode: Option<StripMode>) {
        if self.batch_worker.is_some() {
            return;
        }
        let Some(entry) = self.entries.get_mut(index) else {
            return;
        };
        if matches!(entry.status, EntryStatus::ReadOnly(_)) {
            return;
        }

        let mut options = self.settings.to_process_options();
        if let Some(mode) = override_mode {
            options.strip_mode = mode;
        }

        match pipeline::process_file(&entry.metadata.file_path, &options) {
            Ok((output_path, report)) => {
                let prefix = if report.removed_metadata { "✓ " } else { "" };
                let savings = format_savings_summary(&report);
                self.global_message = Some(format!(
                    "{prefix}Kaydedildi: {} ({savings}, {} ms)",
                    output_path.display(),
                    report.duration_ms
                ));
                entry.status = EntryStatus::Cleaned(output_path, report);
            }
            Err(err) => {
                self.global_message = Some(format!("Hata: {err}"));
                entry.status = EntryStatus::Error(err);
            }
        }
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

        let total = jobs.len();
        let options = self.settings.to_process_options();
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
                                RichText::new("Kayıpsız temizleme: JPG, JPEG, PNG, WebP")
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
            .find(|p| p.strip_mode == self.settings.strip_mode)
            .map(|p| p.name.as_str())
            .unwrap_or("Özel");

        egui::Panel::top("toolbar")
            .exact_size(44.0)
            .show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add_space(4.0);
                    if ui
                        .add_enabled(!is_busy, egui::Button::new("Dosya Ekle"))
                        .clicked()
                    {
                        self.open_file_dialog();
                    }

                    ui.add_space(6.0);
                    let mut chosen_mode: Option<StripMode> = None;
                    egui::ComboBox::from_id_salt("preset_combo")
                        .selected_text(format!("Profil: {active_preset_name}"))
                        .width(175.0)
                        .show_ui(ui, |ui| {
                            for preset in &presets {
                                let selected = preset.strip_mode == self.settings.strip_mode;
                                if ui
                                    .selectable_label(selected, &preset.name)
                                    .on_hover_text(&preset.description)
                                    .clicked()
                                {
                                    chosen_mode = Some(preset.strip_mode);
                                }
                            }
                        });
                    if let Some(mode) = chosen_mode
                        && !is_busy
                        && mode != self.settings.strip_mode
                    {
                        self.settings.strip_mode = mode;
                        self.persist_settings();
                    }

                    if ui
                        .add_enabled(!is_busy, egui::Button::new("Listeyi Temizle"))
                        .clicked()
                    {
                        self.entries.clear();
                        self.selected_index = None;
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
                            .unwrap_or("Hazır — orijinal dosyalara asla dokunulmaz.");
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
                                                RichText::new("●")
                                                    .size(11.0)
                                                    .color(AMBER_COLOR),
                                            )
                                            .on_hover_text("GPS verisi içeriyor");
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&entry.metadata.file_name)
                                                    .strong(),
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
                                            ui.label(
                                                RichText::new(format!(
                                                    "✓ {:.1}% tasarruf",
                                                    report.saved_percent.max(0.0)
                                                ))
                                                .size(11.0)
                                                .color(GREEN_COLOR),
                                            );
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
                                                RichText::new("Hata")
                                                    .size(11.0)
                                                    .color(RED_COLOR),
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

    fn render_options_card(&mut self, ui: &mut egui::Ui, sample_name: &str) {
        let is_busy = self.batch_worker.is_some();
        let mut settings_changed = false;

        egui::Frame::new()
            .fill(Color32::from_gray(28))
            .stroke(Stroke::new(1.0, Color32::from_gray(52)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Gizlilik & Çıktı")
                        .size(13.0)
                        .strong()
                        .color(ACCENT_COLOR),
                );
                ui.add_space(6.0);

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
                        ui.label(RichText::new("Çıktı Klasörü:").size(12.0).color(MUTED_COLOR));
                        let folder_label = self
                            .settings
                            .output_dir
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "Orijinal ile aynı klasör".to_string());
                        ui.add(
                            egui::Label::new(RichText::new(folder_label).size(12.0)).truncate(),
                        );
                        if ui.small_button("Seç").clicked() {
                            self.pick_output_folder();
                        }
                        if self.settings.output_dir.is_some() && ui.small_button("Sıfırla").clicked()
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
                        let preview =
                            exif_stripper::preview_output_name(sample_name, &self.settings.name_template);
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
    }

    fn render_detail_panel(&mut self, ui: &mut egui::Ui) {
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

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading(&meta.file_name);
            ui.label(
                RichText::new(meta.file_path.display().to_string())
                    .size(11.0)
                    .color(MUTED_COLOR),
            );
            ui.add_space(10.0);

            self.render_options_card(ui, &meta.file_name);
            ui.add_space(10.0);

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
                ui.add_space(10.0);
            }

            if let EntryStatus::ReadOnly(reason) = &entry.status {
                egui::Frame::new()
                    .fill(RAW_BG_COLOR)
                    .stroke(Stroke::new(1.0, Color32::from_gray(90)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(reason).color(AMBER_COLOR));
                    });
                ui.add_space(10.0);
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
                        .spacing([20.0, 8.0])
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

            ui.add_space(14.0);

            match &entry.status {
                EntryStatus::ReadOnly(reason) => {
                    ui.add_enabled(false, egui::Button::new("Temizle ve Kaydet"));
                    ui.add_space(4.0);
                    ui.label(RichText::new(reason).size(12.0).color(MUTED_COLOR));
                }
                EntryStatus::Cleaned(output_path, report) => {
                    let output_name = output_path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| output_path.display().to_string());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "✓ {output_name} · {} ({} ms)",
                                format_savings_summary(report),
                                report.duration_ms
                            ))
                            .color(GREEN_COLOR),
                        );
                        if ui
                            .add_enabled(!is_busy, egui::Button::new("Tekrar Uygula"))
                            .clicked()
                        {
                            self.clean_single_entry(index, None);
                        }
                    });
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
                            egui::Button::new("Temizle ve Kaydet").min_size(egui::vec2(170.0, 32.0)),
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

fn format_savings_summary(report: &ProcessReport) -> String {
    format!(
        "{} → {} ({:.1}%)",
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
