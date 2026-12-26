# <img src="assets/icon.png" alt="EXIF Cleaner" width="32" height="32" align="absmiddle" /> EXIF Cleaner

Fotoğraflardaki EXIF ve GPS konum bilgilerini görüntüleyen, orijinal dosyaya dokunmadan kayıpsız temizleyen koyu temalı masaüstü uygulaması.

## Özellikler

- **Sürükle-bırak ve dosya seçici:** Tekli veya çoklu fotoğraf ekleme (`rfd`).
- **Koyu ve sade arayüz:** `eframe` / `egui` ile minimalist, dikkat dağıtmayan tasarım.
- **Kayıpsız temizleme:** Görüntü yeniden encode edilmeden EXIF, XMP, IPTC ve yorum blokları çıkarılır; renk profili (ICC) korunur.
- **Orijinal dosyaya dokunmama:** Temizlenen kopya aynı klasörde `<dosya_adi>_clean.<uzanti>` adıyla kaydedilir; çakışma varsa `_clean_1`, `_clean_2` şeklinde numaralandırılır.
- **GPS uyarısı:** Konum verisi içeren dosyalar listede ve detay panelinde açıkça işaretlenir.
- **Toplu işlem:** Uygun tüm dosyalar tek tıkla temizlenir; RAW ve önceden temizlenmiş dosyalar otomatik atlanır.

## Desteklenen Formatlar

| Format | Okuma | Kayıpsız Temizleme |
| --- | :---: | :---: |
| JPG / JPEG | Evet | Evet |
| PNG | Evet | Evet |
| WebP | Evet | Evet |
| TIFF | Evet | Hayır (salt okunur) |
| RAW (CR2, NEF, ARW, DNG, ORF, RAF, RW2) | Evet | Hayır (salt okunur) |

## İndirme ve Kullanım

[GitHub Releases](https://github.com/Shiin-0/Rust1/releases) sayfasından platformunuza uygun dosyayı indirip doğrudan kullanabilirsiniz:

- **Windows:** `exif-cleaner-windows-x86_64.exe`
- **Linux:** `exif-cleaner-linux-x86_64`
- **Android (`arm64-v8a`):** `exif-cleaner-android-arm64-v8a.apk` — APK dosyasını indirip bilinmeyen kaynaklardan kurulum izniyle yükleyebilirsiniz.

Linux'ta çalıştırmadan önce gerekirse çalıştırma izni verin:

```bash
chmod +x exif-cleaner-linux-x86_64
./exif-cleaner-linux-x86_64
```

Android uygulaması Kotlin + Jetpack Compose arayüzü ile aynı Rust EXIF çekirdeğini (`android-bridge/` JNI) kullanır; tüm işlemler cihazda çevrimdışı yapılır.

## Kaynaktan Derleme

```bash
# Release derlemesi (masaüstü)
cargo build --release

# Birim testleri
cargo test
```

Release çıktısı Linux'ta `target/release/exif-cleaner`, Windows'ta `target\release\exif-cleaner.exe` konumunda oluşturulur. Android APK derlemesi GitHub Actions üzerinden [`.github/workflows/android-apk.yml`](.github/workflows/android-apk.yml) ile yürütülür.

## Gizlilik Notu

Tüm okuma ve temizleme işlemleri tamamen yerel cihazınızda ve çevrimdışı olarak gerçekleştirilir. Fotoğraflarınız hiçbir sunucuya gönderilmez.
