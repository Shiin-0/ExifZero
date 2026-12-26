# exif-cleaner Teknik Şartnamesi (SPEC.md)

## Amaç
Çift tıklanabilir, tek binary masaüstü uygulaması (`.exe`). Sıfır terminal gereksinimiyle çalışır (release derlemesinde `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` kullanılır).

## Arayüz
- **Tema**: Koyu tema, minimalist tasarım (`eframe` / `egui`).
- **Dosya Girişi**: Sürükle-bırak desteği + isteğe bağlı **"Dosya Seç"** butonu (`rfd`).

## Desteklenen Formatlar
- **Okuma**: JPG/JPEG, PNG, WebP, TIFF ve yaygın RAW formatları (CR2, NEF, ARW, DNG).
- **Kayıpsız Temizleme**: **YALNIZCA** JPG/JPEG, PNG ve WebP.
- **RAW Kuralı**: RAW dosyaları salt okunur gösterilir, asla düzenlenmez.
- **Temizleme Kapsamı**: EXIF, XMP ve IPTC metadata blokları silinir; renk profili (ICC) korunur.

## Güvenlik ve Dosya Adlandırma
- Orijinal dosyaya asla dokunulmaz.
- Temizlenen kopya aynı klasöre `<dosya_adi>_clean.<uzanti>` adıyla kaydedilir.
- Hedef dosya zaten varsa üzerine yazmadan `_clean_1`, `_clean_2` gibi sıralı numara eklenir.

## Kod Kuralları
- `unwrap()` kullanılmaz; hata yönetimi `Result<T, String>` üzerinden yapılır.
- Tüm iş mantığı `src/app.rs` dışında tutulur (`src/exif_reader.rs`, `src/exif_stripper.rs`).

## Kullanım ve Derleme Talimatları
### Kullanım
1. Fotoğrafları uygulama penceresine sürükleyip bırakın veya **"Dosya Seç"** / **"Dosya Ekle"** butonunu kullanın.
2. Soldaki listeden bir fotoğraf seçerek sağ panelde EXIF/GPS bilgilerini inceleyin.
3. Tek dosya için **"Temizle ve Kaydet"**, toplu işlem için **"Tümünü Temizle ve Kaydet"** butonuna basın.
4. Temizlenen kopyalar orijinal dosyanın yanında `<dosya_adi>_clean.<uzanti>` olarak kaydedilir. RAW ve desteklenmeyen formatlar atlanır.

### Derleme ve Doğrulama
```bash
# Lint kontrolü (uyarılar hata sayılır)
cargo clippy --all-targets -- -D warnings

# Birim testleri
cargo test

# Release derlemesi (tek çalıştırılabilir dosya)
cargo build --release
```
Release çıktısı:
- Linux: `target/release/exif-cleaner`
- Windows: `target\release\exif-cleaner.exe`
