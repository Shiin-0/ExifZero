//! Arayüz (egui / eframe) modülü.

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Stroke, StrokeKind};

use exif_cleaner::exif_reader::{self, PhotoMetadata};
use exif_cleaner::exif_stripper;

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
    Cleaned(PathBuf),
    ReadOnly(String),
    Error(String),
}

#[derive(Clone, Debug)]
struct PhotoEntry {
    metadata: PhotoMetadata,
    status: EntryStatus,
}

#[derive(Default)]
pub struct ExifCleanerApp {
    entries: Vec<PhotoEntry>,
    selected_index: Option<usize>,
    global_message: Option<String>,
}

impl eframe::App for ExifCleanerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Sürükle-bırak edilen dosyaları yakala.
        let dropped_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped_paths.is_empty() {
            self.add_files(dropped_paths);
        }

        let is_hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());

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
    fn open_file_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Fotoğraflar", &SUPPORTED_PICKER_EXTENSIONS)
            .pick_files()
        {
            self.add_files(paths);
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let mut added_count = 0usize;
        let mut skipped_duplicates = 0usize;
        let mut error_count = 0usize;

        for path in paths {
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

    fn clean_single_entry(&mut self, index: usize) {
        let Some(entry) = self.entries.get_mut(index) else {
            return;
        };

        if matches!(entry.status, EntryStatus::ReadOnly(_)) {
            return;
        }

        match exif_stripper::strip_metadata(&entry.metadata.file_path) {
            Ok(result) => {
                let prefix = if result.removed_metadata { "✓ " } else { "" };
                self.global_message = Some(format!("{prefix}{}", result.message));
                entry.status = EntryStatus::Cleaned(result.output_path);
            }
            Err(err) => {
                self.global_message = Some(format!("Hata: {err}"));
                entry.status = EntryStatus::Error(err);
            }
        }
    }

    fn clean_all_entries(&mut self) {
        let mut cleaned_count = 0usize;
        let mut skipped_raw = 0usize;
        let mut skipped_unsupported = 0usize;
        let mut skipped_cleaned = 0usize;
        let mut error_count = 0usize;

        for entry in &mut self.entries {
            match entry.status {
                EntryStatus::Ready | EntryStatus::Error(_) => {
                    match exif_stripper::strip_metadata(&entry.metadata.file_path) {
                        Ok(result) => {
                            entry.status = EntryStatus::Cleaned(result.output_path);
                            cleaned_count += 1;
                        }
                        Err(err) => {
                            entry.status = EntryStatus::Error(err);
                            error_count += 1;
                        }
                    }
                }
                EntryStatus::Cleaned(_) => {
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

        let total_skipped = skipped_raw + skipped_unsupported + skipped_cleaned;
        let mut skip_reasons = Vec::new();
        if skipped_raw > 0 {
            if skipped_raw == total_skipped {
                skip_reasons.push("RAW".to_string());
            } else {
                skip_reasons.push(format!("{skipped_raw} RAW"));
            }
        }
        if skipped_unsupported > 0 {
            if skipped_unsupported == total_skipped {
                skip_reasons.push("salt okunur".to_string());
            } else {
                skip_reasons.push(format!("{skipped_unsupported} salt okunur"));
            }
        }
        if skipped_cleaned > 0 {
            if skipped_cleaned == total_skipped {
                skip_reasons.push("zaten temiz".to_string());
            } else {
                skip_reasons.push(format!("{skipped_cleaned} zaten temiz"));
            }
        }

        let skipped_text = if skip_reasons.is_empty() {
            format!("{total_skipped} dosya atlandı")
        } else {
            format!("{total_skipped} dosya atlandı ({})", skip_reasons.join(", "))
        };

        self.global_message = Some(format!(
            "{cleaned_count} dosya temizlendi, {skipped_text}, {error_count} hata."
        ));
    }

    fn has_cleanable_entries(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry.status, EntryStatus::Ready | EntryStatus::Error(_)))
    }

    fn render_empty_state(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        ui.allocate_ui_with_layout(available, Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::same(32))
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0, Color32::from_gray(70)))
                .fill(Color32::from_gray(30))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Fotoğrafları buraya sürükleyin")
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
        });
    }

    fn render_toolbar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("toolbar")
            .exact_size(44.0)
            .show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add_space(4.0);
                    if ui.button("Dosya Ekle").clicked() {
                        self.open_file_dialog();
                    }
                    if ui.button("Listeyi Temizle").clicked() {
                        self.entries.clear();
                        self.selected_index = None;
                        self.global_message = None;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(4.0);
                        let enabled = self.has_cleanable_entries();
                        if ui
                            .add_enabled(enabled, egui::Button::new("Tümünü Temizle ve Kaydet"))
                            .clicked()
                        {
                            self.clean_all_entries();
                        }
                    });
                });
            });
    }

    fn render_status_bar(&self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status_bar")
            .exact_size(28.0)
            .show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let text = self
                        .global_message
                        .as_deref()
                        .unwrap_or("Hazır — orijinal dosyalara asla dokunulmaz.");
                    ui.label(RichText::new(text).size(12.0).color(MUTED_COLOR));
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
                                                RichText::new("Temizlenmeye hazır")
                                                    .size(11.0)
                                                    .color(MUTED_COLOR),
                                            );
                                        }
                                        EntryStatus::Cleaned(_) => {
                                            ui.label(
                                                RichText::new("✓ Temizlendi")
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

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading(&meta.file_name);
            ui.label(
                RichText::new(meta.file_path.display().to_string())
                    .size(11.0)
                    .color(MUTED_COLOR),
            );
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
                EntryStatus::Cleaned(output_path) => {
                    let output_name = output_path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| output_path.display().to_string());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("✓ Kaydedildi: {output_name}"))
                                .color(GREEN_COLOR),
                        );
                        if ui.button("Tekrar Temizle").clicked() {
                            self.clean_single_entry(index);
                        }
                    });
                }
                EntryStatus::Error(err) => {
                    ui.label(RichText::new(format!("Hata: {err}")).color(RED_COLOR));
                    ui.add_space(6.0);
                    if ui.button("Temizle ve Kaydet").clicked() {
                        self.clean_single_entry(index);
                    }
                }
                EntryStatus::Ready => {
                    if ui
                        .add_sized([170.0, 32.0], egui::Button::new("Temizle ve Kaydet"))
                        .clicked()
                    {
                        self.clean_single_entry(index);
                    }
                }
            }
        });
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
