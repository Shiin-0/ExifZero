# ExifZero v2 — Çok Fonksiyonlu, Hafif ve Modüler Görsel Aracı Tasarım Dokümanı

**Tarih:** 2026-12-31  
**Durum:** Onaylandı (Final)  
**Seçilen Yaklaşım:** Yaklaşım A — Modüler Ortak Rust Çekirdeği + İsteğe Bağlı ONNX (`ort` / ONNX Runtime Mobile)  
**Release Dağıtımı:** İki ayrı çıktı — **Standart** (AI'sız, ultra hafif) ve **AI Edition** (`--features ai`, ONNX Runtime dahil; modeller isteğe bağlı indirilir)

---

## 1. Amaç ve Motivasyon

ExifZero şu anda masaüstünde (`eframe`/`egui`) ve Android'de (Kotlin + Jetpack Compose + `android-bridge/` JNI) aynı Rust EXIF çekirdeğini paylaşan; koyu temalı, minimalist, tamamen çevrimdışı ve kayıpsız metadata temizleme yapan hafif bir araçtır.

Bu geliştirmenin amacı ExifZero'yu:
- **Çok fonksiyonlu** (EXIF temizleme + yeniden boyutlandırma + sıkıştırma/format dönüştürme + temel görsel ayarlamalar + isteğe bağlı AI iyileştirme),
- **Minimalist, hafif ve hızlı** (varsayılan derleme küçük, arayüz dikkat dağıtmayan, gereksiz ağırlık yok),
- **Optimize ve kaliteli** (SIMD hızlandırmalı ölçekleme, kayıpsız varsayılan mod, renk profili koruma)

bir kişisel görsel işleme aracına dönüştürmektir.

**Platform stratejisi:** Tüm iş mantığı ortak Rust çekirdeğinde geliştirilir ve **masaüstü + Android aynı anda** ilerletilir. Her fazın ilk çıktıları ve doğrulamaları **masaüstünde** test edilir, ardından aynı çekirdek üzerinden Android köprüsü ve arayüzü güncellenir.

---

## 2. Hedefler, Hedef Dışı Konular ve Anti-Hedefler

### Hedefler
- **Kayıpsız varsayılan davranış:** Kullanıcı yalnızca metadata temizleme seçtiğinde görsel yeniden encode edilmez; EXIF/XMP/IPTC/yorum blokları silinir ve ICC renk profili korunur.
- **Orijinal dosya güvenliği:** Orijinal dosyaya asla dokunulmaz; çıktı yeni dosya olarak (`_clean`, özel sonek veya seçilen klasöre) çakışma korumalı kaydedilir.
- **Tek kaynaklı iş mantığı:** `src/` altındaki modüller hem masaüstü UI (`src/app.rs`) hem Android JNI köprüsü (`android-bridge/`) tarafından paylaşılır.
- **Modüler AI:** Ana uygulama AI modelleri olmadan küçük kalır; AI özellikleri isteğe bağlı (`--features ai`) derleme ve kullanıcının sonradan indirebildiği küçük ONNX modelleriyle sunulur.
- **Duyarlı arayüz:** Toplu işlemler ve ağır görsel/AI işlemleri UI thread'ini dondurmadan arka planda yürütülür ve ilerleme/iptal bilgisi gösterir.

### Hedef Dışı (Non-Goals)
- Profesyonel katmanlı fotoğraf editörü (Photoshop/GIMP) veya tam kapsamlı RAW geliştirme aracı (Darktable/Lightroom) olmak.
- Bulut tabanlı işleme, hesap/giriş sistemi, telemetri veya herhangi bir dış sunucuya fotoğraf gönderimi.
- Video işleme veya video kare hızı artırma.

### Anti-Hedefler (Başarısızlık Sayılacak Durumlar)
- Temel ExifZero binary boyutunun AI modelleri veya ağır Python/PyTorch bağımlılıkları nedeniyle yüzlerce MB'a şişmesi.
- Metadata temizleme sırasında görselin habersiz yeniden encode edilip kalite kaybetmesi.
- RAW dosyalarının yanlışlıkla değiştirilmesi (RAW her zaman salt okunur kalır).
- AI iyileştirmenin fotoğrafın aslını (yazılar, yüzler, dokular) fark edilebilir şekilde bozması veya varsayılan olarak zorunlu kılınması.

---

## 3. Kısıtlar ve Teknik Kurallar

- **Dil ve mevcut kurallar (`SPEC.md`):**
  - İş mantığı `src/app.rs` dışında tutulur.
  - Üretim kodunda `unwrap()` kullanılmaz; hatalar `Result<T, String>` üzerinden yönetilir.
  - `cargo clippy --all-targets -- -D warnings` ve `cargo test` temiz geçmelidir.
- **Desteklenen formatlar:**
  - **Salt okunur (EXIF okuma):** TIFF ve RAW formatları (`cr2`, `nef`, `arw`, `dng`, `orf`, `raf`, `rw2`).
  - **Tam işleme (temizleme / dönüştürme / boyutlandırma / ayar / AI):** JPG/JPEG, PNG, WebP (ileride opsiyonel AVIF).
- **Android kısıtları:**
  - `android-bridge/Cargo.toml` Release profili `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `strip = true` ile boyut odaklı kalır.
  - Dosya erişimi Android `ContentResolver` / `ByteArray` tabanlı olduğu için tüm çekirdek fonksiyonlar hem dosya yolu (`&Path`) hem bellek içi bayt (`&[u8]`) arayüzlerini destekler.
- **Gizlilik:** Tüm işlemler çevrimdışı ve yerel cihazda yapılır. Model indirme yalnızca kullanıcı açıkça talep ettiğinde gerçekleşir ve SHA-256 ile doğrulanır.

---

## 4. Değerlendirilen Yaklaşımlar

| Yaklaşım | Özet | Artılar | Eksiler | Karar |
| :--- | :--- | :--- | :--- | :---: |
| **A — Modüler Rust Çekirdeği + İsteğe Bağlı ONNX (`ort` / ONNX Runtime Mobile)** | Ortak `src/` çekirdeğine `image_ops` ve `pipeline` eklenir; AI katmanı `--features ai` arkasında ve isteğe bağlı indirilebilir ONNX modelleriyle çalışır. | Tek iş mantığı, küçük temel binary, masaüstü (DirectML/CPU) ve Android (NNAPI/CPU) donanım hızlandırma, standart ONNX ekosistemi. | AI aktif derlemelerde ONNX Runtime paketleme/CI adımı gerekir. | **Seçildi** |
| **B — Saf Rust + `tract-onnx`** | Görsel işleme ve AI çıkarımının tamamı C/C++ bağımlılığı olmadan saf Rust ile yapılır. | Cross-compile ve tek binary derlemesi çok kolay. | GPU hızlandırması yok; yüksek çözünürlüklü fotoğraflarda CPU çıkarımı belirgin biçimde yavaş kalır. | Elendi |
| **C — Hibrit (Masaüstü `ort` + Steppe Yan Uygulama, Android ORT Mobile)** | Masaüstünde ComfyUI-Steppe için harici Python/PyTorch yan uygulama çalıştırılır. | Steppe 2.1'in tüm özelliklerine erişim. | İki farklı runtime bakım maliyeti, ağır kurulum/VRAM gereksinimi, üretken detay kayması riski. | Ertelendi (ileride masaüstü eklentisi olabilir) |

**Seçim gerekçesi:** Yaklaşım A, ExifZero'nun "hafif, hızlı, minimalist ve masaüstü+Android ortak çekirdek" kimliğini bozmadan yüksek performanslı AI desteği sunmanın en dengeli yoludur.

---

## 5. `ComfyUI-Steppe` Değerlendirmesi ve AI Model Stratejisi

[`tensorforger/ComfyUI-Steppe`](https://github.com/tensorforger/ComfyUI-Steppe) incelendiğinde şu teknik gerçekler nedeniyle **ana AI motoru olarak seçilmemiştir**:
1. En küçük modeli (`steppe_ayvae_recursive_20M_1step.safetensors`) **41 MB**'tır (100M: **205 MB**, 500M: **1.01 GB**). Doğrudan görselden çalışmak için ayrıca **`ayvae_2d.safetensors`** (encoder/decoder) gerektirir.
2. Python / PyTorch + CUDA GPU odaklıdır; saf Rust ve Android ARM64 dağıtımı için pratik ve hafif değildir.
3. Üretken (generative) latent upscaler yapısı gereği küçük yazılar, yüzler ve ince tekrarlı desenlerde halüsinasyon/değişiklik riski taşır.

### Seçilen Hafif Açık Kaynak ONNX Modelleri
Tüm modeller tek biçimde (**ONNX**, doğrudan piksel girdi/çıktı `[1,3,H,W] -> [1,3,H·s,W·s]`) tutulur ve kullanıcı tarafından isteğe bağlı indirilir:

| Katman / Görev | Model | Yaklaşık Boyut | Varsayılan / Opsiyonel |
| :--- | :--- | :---: | :--- |
| **Ultra Hafif Upscale** | `4x ClearReality V1` (SPAN tabanlı) | **~1.7 MB** | **Öncelikli (Faz 3 ilk model)** |
| **Düşük Işık İyileştirme** | `Zero-DCE++` | **<1 MB** | **Öncelikli (Faz 3 ilk model)** |
| **Genel Upscale + Denoise** | `Real-ESRGAN general-x4v3` | **~4–5 MB** | İsteğe bağlı paket |
| **Fotoğraf Odaklı Yüksek Kalite** | `4x PurePhoto RealPLKSR` | **~30 MB** | İsteğe bağlı (güçlü cihazlar için) |

*Not:* Büyük görsellerde bellek patlamasını önlemek için AI çıkarımı **tile (karo) tabanlı** (ör. 256×256 veya 512×512 örtüşen karolarla) yürütülür. İleride masaüstünde isteyen kullanıcılar için ComfyUI-Steppe ayrı bir harici eklenti olarak yeniden değerlendirilebilir.

---

## 6. Mimari Tasarım

### 6.1 Ortak Rust Çekirdeği (`src/`)

Mevcut [`src/exif_reader.rs`](file:///home/antigravity/Shiin-0/ExifZero/src/exif_reader.rs) ve [`src/exif_stripper.rs`](file:///home/antigravity/Shiin-0/ExifZero/src/exif_stripper.rs) korunur ve yanına şu modüller eklenir:

```text
src/
├── lib.rs              # Ortak kütüphane dışa aktarımları
├── exif_reader.rs      # (Mevcut) EXIF/GPS okuma
├── exif_stripper.rs    # (Mevcut, genişletilmiş) Kayıpsız + seçici metadata temizleme
├── image_ops.rs        # (Yeni) Boyutlandırma, sıkıştırma, format dönüşümü, temel ayarlar
├── presets.rs          # (Yeni) Hazır işlem profilleri ve ayar şeması
├── pipeline.rs         # (Yeni) Tüm adımları yöneten tek işlem hattı + ilerleme geri bildirimi
├── ai_enhance.rs       # (Yeni, cfg(feature = "ai")) ONNX tabanlı tile çıkarım ve model doğrulama
├── main.rs             # (Masaüstü) Pencere kurulumu
└── app.rs              # (Masaüstü) Minimalist eframe/egui arayüz + arka plan worker kanalı
```

### 6.2 İşlem Hattı (`pipeline.rs`) Mantığı

Tek bir `ProcessOptions` yapısı hem masaüstü hem Android (JSON üzerinden) tarafından gönderilir:

```text
Girdi (bayt / dosya)
  │
  ├─► [Yalnızca metadata temizleme seçili ve görsel/AI işlemi kapalı mı?]
  │       ├── EVET ──► Kayıpsız Mod (exif_stripper) ──► Çıktı + boyut farkı raporu
  │       └── HAYIR ─► Decode (image)
  │                      ├─► EXIF Orientation düzeltme (piksel döndürme)
  │                      ├─► Kırpma / Döndürme / Çevirme (opsiyonel)
  │                      ├─► AI İyileştirme (opsiyonel, feature="ai")
  │                      ├─► Yeniden Boyutlandırma (fast_image_resize, Lanczos3)
  │                      ├─► Temel Ayarlar (parlaklık, kontrast, pozlama, doygunluk, keskinlik)
  │                      ├─► Hedef Format Encode (JPG/PNG/WebP + kalite veya hedef KB arama)
  │                      └─► Seçici metadata uygulama / temizleme (ICC profili korunur)
  │                                  │
  │                                  ▼
  └──────────────────────────► Çıktı + ProcessReport (eski/yeni boyut, tasarruf %, süre)
```

- **Format ve hedef dosya boyutu modu (saf Rust kararı):** `libwebp` C bağımlılığı eklenmez (Android NDK/CI basitliğini ve küçük binary boyutunu korumak için). Saf Rust `image` / `image-webp` encoder'ı nedeniyle **kalite sürgüsü ve "hedef KB" ikili araması (binary search, en fazla 6–8 iterasyon) JPEG için** çalışır; **WebP çıkışı kayıpsız (lossless)** dönüşüm olarak sunulur.
- **EXIF Orientation güvenliği:** Yeniden encode edilen görsellerde EXIF silinmeden önce yön (orientation) etiketi piksellere uygulanır ki fotoğraflar yan dönmesin.
- **Seçici temizleme ve gizlilik sözleşmesi:**
  - `All`: Tüm EXIF/XMP/IPTC/yorum blokları silinir, ICC korunur.
  - `GpsOnly`: Yalnızca GPS IFD etiketleri çıkarılır; kamera ve tarih bilgileri korunur.
  - `KeepCameraAndDate`: **Yalnızca** kamera markası/modeli, lens modeli, ISO, enstantane, diyafram, odak uzaklığı ve çekim tarihi (`DateTimeOriginal`/`DateTime`) korunur. GPS, cihaz/lens seri numaraları, sanatçı/telif, kullanıcı yorumu, MakerNotes, XMP, IPTC, JPEG COM ve PNG `tEXt`/`iTXt`/`zTXt` chunk'ları silinir.
  - **Hata/geri dönüş kuralı:** Kayıpsız seçici temizleme istenen alanları güvenle ayıramadığında (ör. XMP/MakerNotes içinde gömülü GPS veya bozuk IFD), sessizce veri sızdırmaz ve habersiz `All`'a düşmez; **açık hata döndürür ve kullanıcıya `Tümünü Temizle (All)` seçeneğini sunar.**

### 6.3 Android Köprüsü (`android-bridge/` ve `android/`)

- `android-bridge/src/lib.rs`, `src/` altındaki `pipeline.rs`, `image_ops.rs` ve `presets.rs` modüllerini `#[path = "../../src/..."]` ile doğrudan kullanır (mevcut desen korunur).
- Mevcut JNI metodları (`readMetadataJson` vb.) geriye dönük uyumlu kalır.
- Küçük/orta boyutlu işlemler için bellek içi giriş noktası: `processImageBytes(bytes: ByteArray, fileName: String, optionsJson: String): ByteArray`.
- **Android 4× AI bellek koruması:** `ByteArray` kopyalama kaynaklı OOM riskini önlemek için Faz 3'te büyük ve AI işlemleri için **dosya yolu / FD tabanlı** ayrı bir köprü metodu ve güvenli maksimum piksel sınırı tanımlanır.
- **Android AI motoru:** Tiling ve ön/son işlem mantığını iki kez yazmamak için öncelikli hedef **Rust `ort` (ORT Mobile / ARM64)**'tür. CI/ABI paketleme karmaşası aşırı artarsa **Kotlin `onnxruntime-android` (NNAPI)** yedek plan olarak kullanılır.

### 6.4 Arayüz Tasarımı (Minimalist Koyu Tema)

Mevcut sade 2 sütunlu (dosya listesi + detay/araç paneli) yapı korunur; karmaşa yaratmamak için sağ panelde **4 sade sekme** kullanılır:

```text
┌────────────────────────────────────────────────────────────────────┐
│ [+ Dosya Ekle]  [Preset ▾]            [Temizle/Uygula] [Tümü (N)]  │
├──────────────┬─────────────────────────────────────────────────────┤
│              │  [Gizlilik] [Boyut & Format] [Ayarlar] [AI]         │
│  Dosya       ├─────────────────────────────────────────────────────┤
│  Listesi     │  ┌───────────────────────────────────────────────┐  │
│  • img1.jpg  │  │        Önizleme (Önce | Sonra sürgüsü)        │  │
│    ⚠ GPS     │  └───────────────────────────────────────────────┘  │
│  • img2.png  │                                                     │
│  • raw.dng   │  (Seçili sekmeye ait 2–5 sade kontrol)              │
│    (Salt ok.)│                                                     │
├──────────────┴─────────────────────────────────────────────────────┤
│ İlerleme: [████████░░] 4/5 · Tasarruf: 6.2 MB → 1.9 MB (%69)       │
└────────────────────────────────────────────────────────────────────┘
```

- **İlk açılışta** yalnızca sade sürükle-bırak alanı ve `Dosya Seç` butonu görünür (mevcut minimalist deneyim korunur).
- **Android (Jetpack Compose)** tarafında aynı 4 bölüm alt sayfa (BottomSheet) veya yatay sekmeler (TabRow) halinde sunulur.

---

## 7. Aşamalı Yol Haritası

Her faz, masaüstü testleri ve `cargo test` / `cargo clippy` doğrulamaları tamamlandıktan sonra Android köprü/UI eşitlemesi ile kapanır.

### Faz 1 — Çekirdek & UX Temelleri (Ek yük: ~0 MB)
- `src/presets.rs` ve `src/pipeline.rs` iskeletinin oluşturulması.
- Seçici temizleme modları (`All`, `GpsOnly`, `KeepCameraAndDate`).
- İşlem raporu (`ProcessReport`: eski boyut, yeni boyut, tasarruf oranı, süre).
- Özel çıktı klasörü ve adlandırma şablonu (`{name}_clean`, `{name}_web` vb.).
- Klasör sürükle-bırak desteği ve masaüstünde arka plan worker thread + ilerleme çubuğu.
- `android-bridge/` JSON DTO genişletmesi ve Compose arayüzünde preset + seçici temizleme + tasarruf göstergesi.
- **Doğrulama:** Birim testleri (özellikle GPS silinip tarih korunma testi, çakışma testi), masaüstü release testi, Android CI APK derlemesi.

### Faz 2 — Görsel İşleme Motoru (Ek yük: ~2–5 MB)
- `Cargo.toml` ve `android-bridge/Cargo.toml`'a saf Rust görsel bağımlılıkları (`image`, `fast_image_resize`).
- `src/image_ops.rs`:
  - EXIF orientation piksel düzeltme.
  - Yeniden boyutlandırma (piksel / yüzde / uzun kenar, en-boy oranı kilidi, Lanczos3).
  - **Format dönüştürme (saf Rust):** JPG (kalite sürgüsü + hedef KB ikili arama), PNG ve kayıpsız WebP dönüşümü.
  - Temel ayarlamalar (parlaklık, kontrast, doygunluk, keskinleştirme, döndürme 90°/çevirme, basit kırpma).
- Masaüstünde ve Android'de küçük önizleme + önce/sonra karşılaştırma sürgüsü.
- Hazır profiller: *Kayıpsız Arşiv*, *Sosyal Medya (max 2048px, JPEG %85, GPS yok)*, *E-posta (maks 500 KB, JPG)*.
- **Doğrulama:** Boyutlandırma oranı, hedef KB sınırı, orientation korunumu, format dönüşüm testleri ve masaüstü görsel kontrolü.

### Faz 3 — İsteğe Bağlı Hafif AI İyileştirme (Standart +0 MB; ayrı AI Edition)
- `src/ai_enhance.rs` (`--features ai` arkasında):
  - İki release çıktısı: **Standart** (AI'sız, ultra hafif) ve **AI Edition** (ONNX Runtime dahil).
  - Örtüşen karolarla (tiled) bellek dostu çıkarım.
  - Model kataloğu, yerel önbellek yönetimi, SHA-256 doğrulama, silme desteği.
- İlk desteklenen modeller:
  - `4x ClearReality V1` (~1.7 MB, ONNX)
  - `Zero-DCE++` (<1 MB, ONNX)
- İsteğe bağlı ek modeller: `Real-ESRGAN general-x4v3` (~4–5 MB) ve `4x PurePhoto RealPLKSR` (~30 MB).
- Android'de dosya yolu/FD tabanlı köprü, güvenli maksimum piksel sınırı, isteğe bağlı model indirme ekranı ve `ort` (yedek: `onnxruntime-android` NNAPI) çalıştırma.
- **Doğrulama:** Model checksum doğrulaması, tiling kenar dikişi (seam) testi, bellek/süre ölçümü, masaüstü ve Android cihaz testi.

---

## 8. Builder'a Bırakılan Teknik Detaylar

- `image` ve `fast_image_resize` sürümlerinin `edition = "2024"` ve `android-bridge` cross-compile ile uyumlu en güncel kararlı sürümlerinin seçilmesi.
- `eframe`/`egui` sürümünün (`0.38.1`) mevcut widget API'lerine uygun şekilde sekme ve önce/sonra sürgüsü çizimi.
- Hedef dosya boyutu ikili arama toleransı (öneri: hedefin %95–%100 bandında durma, en fazla 7 iterasyon).
- AI model indirme URL'lerinin ve SHA-256 özetlerinin Faz 3 başında tek bir sabit manifestte (`models.json`) toplanması.
