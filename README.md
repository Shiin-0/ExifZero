# <img src="assets/icon.png" alt="ExifZero" width="32" height="32" align="absmiddle" /> ExifZero

Fotoğraflardaki EXIF ve GPS konum bilgilerini görüntüleyen, orijinal dosyaya dokunmadan **kayıpsız** temizleyen; isteğe bağlı yeniden boyutlandırma, sıkıştırma, temel görsel ayarlamalar ve modüler **hafif AI** desteği sunan koyu temalı, çevrimdışı bir araç.

## Özellikler

### Gizlilik ve Metadata
- **Sürükle-bırak ve klasör tarama:** Tekli/çoklu fotoğraf veya alt klasörler dahil özyinelemeli klasör ekleme.
- **Kayıpsız varsayılan mod:** Görsel işlem kapalıyken görüntü yeniden encode edilmez; ICC renk profili korunur.
- **Seçici temizleme modları:**
  - **Tümünü Sil (`All`):** EXIF, XMP, IPTC ve yorum blokları silinir; ICC korunur.
  - **Sadece GPS Sil (`GpsOnly`):** Yalnızca GPS konum verileri kaldırılır; XMP/metin bloğunda GPS sızıntısı tespit edilirse açık uyarı verilip `All` önerilir.
  - **Kamera & Tarih Koru (`KeepCameraAndDate`):** Yalnızca marka, model, lens, ISO, enstantane, diyafram, odak uzaklığı ve çekim tarihi korunur; GPS, seri no, yorum, MakerNotes ve XMP/IPTC silinir.
- **Orijinal dosya güvenliği:** Çıktı `{name}_clean` (veya özel şablon / özel klasör) olarak çakışma korumalı (`_1`, `_2`) kaydedilir.
- **Arka plan toplu işlem:** UI'ı dondurmadan ilerleme çubuğu, toplam tasarruf göstergesi ve `Durdur` (iptal) desteği.
- **Ayar kalıcılığı:** Masaüstünde son seçilen profil, çıktı klasörü ve şablon hatırlanır.

### Görsel İşleme (Saf Rust)
- **EXIF Orientation düzeltme:** Yeniden encode öncesi yön bilgisi piksellere uygulanır.
- **Yeniden boyutlandırma:** Uzun kenar, yüzde veya özel piksel boyutu (Lanczos3, `fast_image_resize`).
- **Format dönüşümü ve sıkıştırma:** JPEG (kalite sürgüsü + **hedef KB ikili araması**), PNG ve kayıpsız WebP.
- **Temel ayarlamalar:** Parlaklık, kontrast, doygunluk, keskinleştirme, 90° döndürme, yatay/dikey çevirme ve oran tabanlı merkez kırpma (`1:1`, `4:5`, `16:9`, `4:3`, `3:2`).
- **Canlı önce/sonra önizleme:** Maks 960px proxy üzerinde sürüklenebilir karşılaştırma sürgüsü.
- **Hazır profiller:** *Kayıpsız Arşiv*, *Sadece GPS Sil*, *Kamera & Tarih Koru*, *Sosyal Medya (2048px)*, *E-posta (maks 500 KB)*.

### İsteğe Bağlı Hafif AI (AI Edition)
- Ana (**Standart**) sürümde harici ONNX Runtime ağırlığı bulunmaz (`+0 MB`).
- **AI Edition** (`--features ai`) derlemesi `ort` (ONNX Runtime) ile örtüşen karo (**tile**) tabanlı çıkarım ve güvenli piksel bütçesi (masaüstü 64 MP / mobil 36 MP) sunar.
- **Önerilen hafif açık kaynak ONNX modelleri** (SHA-256 doğrulama ve yerel `.onnx` içe aktarma destekli):
  - `4x ClearReality V1 (SPAN)` (~1.7 MB, upscale)
  - `Zero-DCE++` (<2 MB, düşük ışık iyileştirme)
  - `RealESR-General WDN x4v3` (~4.9 MB, opsiyonel upscale/denoise)
  - `4x PurePhoto RealPLKSR` (~29.9 MB, opsiyonel yüksek kalite)

## Desteklenen Formatlar

| Format | Okuma | Kayıpsız Temizleme | Yeniden Boyutlandırma / Ayar / Dönüşüm |
| --- | :---: | :---: | :---: |
| JPG / JPEG | Evet | Evet | Evet (kalite + hedef KB) |
| PNG | Evet | Evet | Evet |
| WebP | Evet | Evet | Evet (kayıpsız encode) |
| TIFF | Evet | Hayır (salt okunur) | Hayır |
| RAW (CR2, NEF, ARW, DNG, ORF, RAF, RW2) | Evet | Hayır (salt okunur) | Hayır |

## İndirme ve Kullanım

[GitHub Releases](https://github.com/Shiin-0/ExifZero/releases) sayfasından platformunuza uygun dosyayı indirip doğrudan kullanabilirsiniz:

- **Windows (Standart):** `exif-cleaner-windows-x86_64.exe`
- **Linux (Standart):** `exif-cleaner-linux-x86_64`
- **Windows (AI Edition):** `exif-cleaner-ai-windows-x86_64.exe`
- **Linux (AI Edition):** `exif-cleaner-ai-linux-x86_64`
- **Android (`arm64-v8a`):** `exif-cleaner-android-arm64-v8a.apk`

Linux'ta çalıştırmadan önce gerekirse çalıştırma izni verin:

```bash
chmod +x exif-cleaner-linux-x86_64
./exif-cleaner-linux-x86_64
```

Android uygulaması Kotlin + Jetpack Compose arayüzü ile aynı Rust çekirdeğini (`android-bridge/` JNI) kullanır; tüm işlemler cihazda çevrimdışı yapılır.

## Kaynaktan Derleme

```bash
# Release derlemesi (Standart, masaüstü)
cargo build --release

# Release derlemesi (AI Edition, masaüstü)
cargo build --release --features ai

# Birim testleri (masaüstü + Android köprüsü)
cargo test
cargo test --manifest-path android-bridge/Cargo.toml

# Lint kontrolü (uyarılar hata sayılır)
cargo clippy --all-targets -- -D warnings
cargo clippy --manifest-path android-bridge/Cargo.toml --all-targets -- -D warnings
```

Release çıktısı Linux'ta `target/release/exif-cleaner`, Windows'ta `target\release\exif-cleaner.exe` konumunda oluşturulur. Android APK derlemesi GitHub Actions üzerinden [`.github/workflows/android-apk.yml`](.github/workflows/android-apk.yml) ile yürütülür.

## Gizlilik Notu

Tüm okuma, temizleme, görsel işleme ve AI çıkarım işlemleri tamamen yerel cihazınızda ve çevrimdışı olarak gerçekleştirilir. Fotoğraflarınız hiçbir sunucuya gönderilmez.
