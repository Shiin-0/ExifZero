//! Kayıpsız ve seçici EXIF/TIFF IFD filtreleme ile XMP GPS sızıntı tespiti.

use crate::presets::StripMode;

const EXIF_HEADER_PREFIX: &[u8] = b"Exif\0\0";

// IFD0 etiketleri
const TAG_MAKE: u16 = 0x010F;
const TAG_MODEL: u16 = 0x0110;
const TAG_ORIENTATION: u16 = 0x0112;
const TAG_DATE_TIME: u16 = 0x0132;
const TAG_EXIF_IFD_POINTER: u16 = 0x8769;
const TAG_GPS_IFD_POINTER: u16 = 0x8825;

// ExifIFD etiketleri
const TAG_EXPOSURE_TIME: u16 = 0x829A;
const TAG_F_NUMBER: u16 = 0x829D;
const TAG_ISO: u16 = 0x8827;
const TAG_DATE_TIME_ORIGINAL: u16 = 0x9003;
const TAG_FOCAL_LENGTH: u16 = 0x920A;
const TAG_INTEROP_IFD_POINTER: u16 = 0xA005;
const TAG_LENS_MODEL: u16 = 0xA434;

const KEEP_IFD0_TAGS: [u16; 4] = [TAG_MAKE, TAG_MODEL, TAG_ORIENTATION, TAG_DATE_TIME];
const KEEP_EXIF_TAGS: [u16; 6] = [
    TAG_EXPOSURE_TIME,
    TAG_F_NUMBER,
    TAG_ISO,
    TAG_DATE_TIME_ORIGINAL,
    TAG_FOCAL_LENGTH,
    TAG_LENS_MODEL,
];

const XMP_GPS_MARKERS: [&[u8]; 8] = [
    b"exif:gps",
    b"gpslatitude",
    b"gpslongitude",
    b"gpsaltitude",
    b"gpsposition",
    b"gpsversionid",
    b"gpsdatestamp",
    b"gpstimestamp",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterError {
    InvalidExif(String),
}

impl std::fmt::Display for FilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidExif(msg) => write!(f, "{msg}"),
        }
    }
}

/// Verilen XMP/metin baytlarında GPS konum belirteci olup olmadığını kontrol eder.
pub fn has_gps_in_xmp_bytes(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let lowered: Vec<u8> = data.iter().map(|b| b.to_ascii_lowercase()).collect();
    XMP_GPS_MARKERS
        .iter()
        .any(|marker| contains_subslice(&lowered, marker))
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// EXIF bloğundan `Orientation` (`0x0112`) etiketini (`1..=8`) okur.
pub fn read_orientation(exif_bytes: &[u8]) -> Option<u16> {
    let tiff = if exif_bytes.starts_with(EXIF_HEADER_PREFIX) {
        &exif_bytes[EXIF_HEADER_PREFIX.len()..]
    } else {
        exif_bytes
    };
    let (endian, ifd0_offset) = parse_tiff_header(tiff).ok()?;
    let (ifd0, _) = parse_ifd(tiff, ifd0_offset, endian).ok()?;
    let entry = ifd0.iter().find(|e| e.tag == TAG_ORIENTATION)?;
    if entry.field_type != 3 || entry.count < 1 || entry.value_bytes.len() < 2 {
        return None;
    }
    let val = match endian {
        Endian::Little => u16::from_le_bytes([entry.value_bytes[0], entry.value_bytes[1]]),
        Endian::Big => u16::from_be_bytes([entry.value_bytes[0], entry.value_bytes[1]]),
    };
    (1..=8).contains(&val).then_some(val)
}

/// EXIF bloğundaki `Orientation` (`0x0112`) etiketini `1` (normal) değerine normalize eder.
/// Yeniden encode öncesi piksellere orientation uygulandıysa çift dönüşü önler.
pub fn normalize_orientation_to_one(exif_bytes: &[u8]) -> Result<Vec<u8>, FilterError> {
    let (has_prefix, tiff) = if exif_bytes.starts_with(EXIF_HEADER_PREFIX) {
        (true, &exif_bytes[EXIF_HEADER_PREFIX.len()..])
    } else {
        (false, exif_bytes)
    };
    let (endian, ifd0_offset) = parse_tiff_header(tiff)?;
    let start = usize::try_from(ifd0_offset)
        .map_err(|_| FilterError::InvalidExif("IFD offset aralık dışı.".to_string()))?;
    let count = read_u16(tiff, start, endian)? as usize;

    let mut out = exif_bytes.to_vec();
    let prefix_len = if has_prefix {
        EXIF_HEADER_PREFIX.len()
    } else {
        0
    };
    let one_bytes = match endian {
        Endian::Little => 1u16.to_le_bytes(),
        Endian::Big => 1u16.to_be_bytes(),
    };

    for idx in 0..count {
        let entry_pos = start + 2 + idx * 12;
        if entry_pos + 12 > tiff.len() {
            break;
        }
        let tag = read_u16(tiff, entry_pos, endian)?;
        if tag == TAG_ORIENTATION {
            let val_pos = prefix_len + entry_pos + 8;
            if val_pos + 2 <= out.len() {
                out[val_pos..val_pos + 2].copy_from_slice(&one_bytes);
            }
            break;
        }
    }

    Ok(out)
}

/// EXIF yükünü (`"Exif\0\0"` önekli veya ham TIFF) seçilen `StripMode`'a göre
/// yeniden paketleyerek filtreler.
///
/// Başarılı olursa `(filtrelenmiş_baytlar, değişiklik_yapıldı_mı)` döner.
/// `StripMode::All` için boş vektör döner (çağıran taraf bloğu tamamen kaldırır).
pub fn filter_exif_payload(
    exif_bytes: &[u8],
    mode: StripMode,
) -> Result<(Vec<u8>, bool), FilterError> {
    if mode == StripMode::All {
        return Ok((Vec::new(), !exif_bytes.is_empty()));
    }

    let (has_prefix, tiff) = if exif_bytes.starts_with(EXIF_HEADER_PREFIX) {
        (true, &exif_bytes[EXIF_HEADER_PREFIX.len()..])
    } else {
        (false, exif_bytes)
    };

    let (endian, ifd0_offset) = parse_tiff_header(tiff)?;
    let (ifd0, ifd1_offset) = parse_ifd(tiff, ifd0_offset, endian)?;

    let mut removed_any = false;
    let mut rebuilt_ifd0 = filter_ifd(ifd0, mode, IfdKind::Ifd0, &mut removed_any)?;

    // Eğer IFD1 (thumbnail) mevcutsa KeepCameraAndDate modunda düşürürüz.
    let rebuilt_ifd1 = if mode == StripMode::GpsOnly && ifd1_offset != 0 {
        match parse_ifd(tiff, ifd1_offset, endian) {
            Ok((entries, _)) => {
                let kept = filter_ifd(entries, mode, IfdKind::Ifd1, &mut removed_any)?;
                if kept.is_empty() { None } else { Some(kept) }
            }
            Err(_) => {
                removed_any = true;
                None
            }
        }
    } else {
        if ifd1_offset != 0 {
            removed_any = true;
        }
        None
    };

    // Alt IFD'leri ayrıştır ve filtrele (yalnızca geçerli pointer'lar varsa).
    let exif_ifd_offset = find_pointer(&rebuilt_ifd0, TAG_EXIF_IFD_POINTER);
    let mut rebuilt_exif = None;
    if let Some(off) = exif_ifd_offset {
        let (entries, _) = parse_ifd(tiff, off, endian)?;
        let mut filtered = filter_ifd(entries, mode, IfdKind::Exif, &mut removed_any)?;

        if mode == StripMode::GpsOnly
            && let Some(interop_off) = find_pointer(&filtered, TAG_INTEROP_IFD_POINTER)
        {
            match parse_ifd(tiff, interop_off, endian) {
                Ok((interop_entries, _)) => {
                    let interop_filtered =
                        filter_ifd(interop_entries, mode, IfdKind::Interop, &mut removed_any)?;
                    if interop_filtered.is_empty() {
                        remove_tag(&mut filtered, TAG_INTEROP_IFD_POINTER);
                    } else {
                        // Alt IFD olarak saklamak için ayrı yazılır.
                        set_interop(&mut filtered, interop_filtered);
                    }
                }
                Err(_) => {
                    remove_tag(&mut filtered, TAG_INTEROP_IFD_POINTER);
                    removed_any = true;
                }
            }
        }

        if filtered.is_empty() {
            remove_tag(&mut rebuilt_ifd0, TAG_EXIF_IFD_POINTER);
        } else {
            rebuilt_exif = Some(filtered);
        }
    }

    // GpsOnly modunda hiçbir etiket kaldırılmadıysa orijinal veriyi aynen döndür.
    if mode == StripMode::GpsOnly && !removed_any {
        return Ok((exif_bytes.to_vec(), false));
    }

    if rebuilt_ifd0.is_empty() && rebuilt_exif.is_none() && rebuilt_ifd1.is_none() {
        return Ok((Vec::new(), true));
    }

    let built_tiff = write_tiff(
        endian,
        &rebuilt_ifd0,
        rebuilt_exif.as_deref(),
        rebuilt_ifd1.as_deref(),
    )?;
    let mut out = Vec::with_capacity(built_tiff.len() + if has_prefix { 6 } else { 0 });
    if has_prefix {
        out.extend_from_slice(EXIF_HEADER_PREFIX);
    }
    out.extend_from_slice(&built_tiff);

    Ok((out, true))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Endian {
    Little,
    Big,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IfdKind {
    Ifd0,
    Exif,
    Interop,
    Ifd1,
}

#[derive(Clone, Debug)]
struct ParsedEntry {
    tag: u16,
    field_type: u16,
    count: u32,
    /// Inline ise 4 bayta kadar ham değer, dışarıdaysa gerçek veri dilimi.
    value_bytes: Vec<u8>,
    /// Pointer yeniden yazımı için ham u32 değer (varsa).
    raw_u32: Option<u32>,
    /// Interop IFD pointer'ı için taşınan alt girişler.
    interop_children: Option<Vec<ParsedEntry>>,
}

fn parse_tiff_header(tiff: &[u8]) -> Result<(Endian, u32), FilterError> {
    if tiff.len() < 8 {
        return Err(FilterError::InvalidExif(
            "EXIF/TIFF başlığı çok kısa.".to_string(),
        ));
    }
    let endian = match &tiff[0..2] {
        b"II" => Endian::Little,
        b"MM" => Endian::Big,
        _ => {
            return Err(FilterError::InvalidExif(
                "Bilinmeyen TIFF byte sırası.".to_string(),
            ));
        }
    };
    let magic = read_u16(tiff, 2, endian)?;
    if magic != 0x002A {
        return Err(FilterError::InvalidExif(
            "Geçersiz TIFF magic değeri.".to_string(),
        ));
    }
    let ifd0_offset = read_u32(tiff, 4, endian)?;
    Ok((endian, ifd0_offset))
}

fn parse_ifd(
    tiff: &[u8],
    offset: u32,
    endian: Endian,
) -> Result<(Vec<ParsedEntry>, u32), FilterError> {
    let start = usize::try_from(offset)
        .map_err(|_| FilterError::InvalidExif("IFD offset aralık dışı.".to_string()))?;
    let count = read_u16(tiff, start, endian)? as usize;

    let mut entries = Vec::with_capacity(count);
    let mut cursor = start
        .checked_add(2)
        .ok_or_else(|| FilterError::InvalidExif("IFD cursor taşması.".to_string()))?;

    for _ in 0..count {
        let entry_end = cursor
            .checked_add(12)
            .ok_or_else(|| FilterError::InvalidExif("IFD girişi taşması.".to_string()))?;
        if entry_end > tiff.len() {
            return Err(FilterError::InvalidExif(
                "IFD girişi dosya sınırını aşıyor.".to_string(),
            ));
        }

        let tag = read_u16(tiff, cursor, endian)?;
        let field_type = read_u16(tiff, cursor + 2, endian)?;
        let val_count = read_u32(tiff, cursor + 4, endian)?;
        let raw_field = &tiff[cursor + 8..cursor + 12];

        let unit_size = type_unit_size(field_type).ok_or_else(|| {
            FilterError::InvalidExif(format!("Desteklenmeyen EXIF veri tipi: {field_type}"))
        })?;
        let byte_len = usize::try_from(val_count)
            .ok()
            .and_then(|c| c.checked_mul(unit_size))
            .ok_or_else(|| FilterError::InvalidExif("EXIF alan boyutu taşması.".to_string()))?;

        let value_bytes = if byte_len <= 4 {
            raw_field.to_vec()
        } else {
            let data_off = usize::try_from(read_u32(tiff, cursor + 8, endian)?).map_err(|_| {
                FilterError::InvalidExif("EXIF veri offset aralık dışı.".to_string())
            })?;
            let data_end = data_off
                .checked_add(byte_len)
                .ok_or_else(|| FilterError::InvalidExif("EXIF veri sonu taşması.".to_string()))?;
            if data_end > tiff.len() {
                return Err(FilterError::InvalidExif(
                    "EXIF veri dilimi dosya sınırını aşıyor.".to_string(),
                ));
            }
            tiff[data_off..data_end].to_vec()
        };

        let raw_u32 = if field_type == 4 && val_count == 1 {
            Some(read_u32(tiff, cursor + 8, endian)?)
        } else {
            None
        };

        entries.push(ParsedEntry {
            tag,
            field_type,
            count: val_count,
            value_bytes,
            raw_u32,
            interop_children: None,
        });

        cursor = entry_end;
    }

    let next_ifd = if cursor + 4 <= tiff.len() {
        read_u32(tiff, cursor, endian)?
    } else {
        0
    };

    Ok((entries, next_ifd))
}

fn filter_ifd(
    entries: Vec<ParsedEntry>,
    mode: StripMode,
    kind: IfdKind,
    removed_any: &mut bool,
) -> Result<Vec<ParsedEntry>, FilterError> {
    let mut kept = Vec::with_capacity(entries.len());

    for entry in entries {
        let keep = match mode {
            StripMode::All => false,
            StripMode::GpsOnly => entry.tag != TAG_GPS_IFD_POINTER,
            StripMode::KeepCameraAndDate => match kind {
                IfdKind::Ifd0 => {
                    entry.tag == TAG_EXIF_IFD_POINTER || KEEP_IFD0_TAGS.contains(&entry.tag)
                }
                IfdKind::Exif => KEEP_EXIF_TAGS.contains(&entry.tag),
                IfdKind::Interop | IfdKind::Ifd1 => false,
            },
        };

        if keep {
            kept.push(entry);
        } else {
            *removed_any = true;
        }
    }

    kept.sort_by_key(|e| e.tag);
    Ok(kept)
}

fn find_pointer(entries: &[ParsedEntry], tag: u16) -> Option<u32> {
    entries
        .iter()
        .find(|e| e.tag == tag)
        .and_then(|e| e.raw_u32)
}

fn remove_tag(entries: &mut Vec<ParsedEntry>, tag: u16) {
    entries.retain(|e| e.tag != tag);
}

fn set_interop(entries: &mut [ParsedEntry], children: Vec<ParsedEntry>) {
    if let Some(entry) = entries
        .iter_mut()
        .find(|e| e.tag == TAG_INTEROP_IFD_POINTER)
    {
        entry.interop_children = Some(children);
    }
}

fn write_tiff(
    endian: Endian,
    ifd0: &[ParsedEntry],
    exif_ifd: Option<&[ParsedEntry]>,
    ifd1: Option<&[ParsedEntry]>,
) -> Result<Vec<u8>, FilterError> {
    let mut out = Vec::with_capacity(512);
    // Header: byte order + 0x002A + IFD0 offset (8)
    out.extend_from_slice(match endian {
        Endian::Little => b"II",
        Endian::Big => b"MM",
    });
    push_u16(&mut out, 0x002A, endian);
    push_u32(&mut out, 8, endian);

    let (ifd0_base, ifd0_next_patch) = write_ifd_skeleton(&mut out, ifd0, endian)?;
    let mut exif_ptr_patch = None;

    for (idx, entry) in ifd0.iter().enumerate() {
        let entry_val_pos = ifd0_base + idx * 12 + 8;
        if entry.tag == TAG_EXIF_IFD_POINTER && exif_ifd.is_some() {
            exif_ptr_patch = Some(entry_val_pos);
        } else {
            write_entry_value(&mut out, entry_val_pos, entry, endian)?;
        }
    }

    // ExifIFD
    if let (Some(ptr_pos), Some(exif_entries)) = (exif_ptr_patch, exif_ifd) {
        let exif_offset = u32::try_from(out.len()).map_err(|_| {
            FilterError::InvalidExif("TIFF çıktı boyutu u32 sınırını aştı.".to_string())
        })?;
        patch_u32(&mut out, ptr_pos, exif_offset, endian);

        let (exif_base, _exif_next_patch) = write_ifd_skeleton(&mut out, exif_entries, endian)?;
        let mut interop_patches = Vec::new();

        for (idx, entry) in exif_entries.iter().enumerate() {
            let entry_val_pos = exif_base + idx * 12 + 8;
            if entry.tag == TAG_INTEROP_IFD_POINTER
                && let Some(children) = &entry.interop_children
            {
                interop_patches.push((entry_val_pos, children));
                continue;
            }
            write_entry_value(&mut out, entry_val_pos, entry, endian)?;
        }

        for (interop_ptr_pos, children) in interop_patches {
            let interop_offset = u32::try_from(out.len()).map_err(|_| {
                FilterError::InvalidExif("TIFF çıktı boyutu u32 sınırını aştı.".to_string())
            })?;
            patch_u32(&mut out, interop_ptr_pos, interop_offset, endian);
            let (interop_base, _) = write_ifd_skeleton(&mut out, children, endian)?;
            for (idx, entry) in children.iter().enumerate() {
                write_entry_value(&mut out, interop_base + idx * 12 + 8, entry, endian)?;
            }
        }
    }

    // IFD1 (thumbnail)
    if let Some(ifd1_entries) = ifd1 {
        let ifd1_offset = u32::try_from(out.len()).map_err(|_| {
            FilterError::InvalidExif("TIFF çıktı boyutu u32 sınırını aştı.".to_string())
        })?;
        patch_u32(&mut out, ifd0_next_patch, ifd1_offset, endian);
        let (ifd1_base, _) = write_ifd_skeleton(&mut out, ifd1_entries, endian)?;
        for (idx, entry) in ifd1_entries.iter().enumerate() {
            write_entry_value(&mut out, ifd1_base + idx * 12 + 8, entry, endian)?;
        }
    }

    Ok(out)
}

fn write_ifd_skeleton(
    out: &mut Vec<u8>,
    entries: &[ParsedEntry],
    endian: Endian,
) -> Result<(usize, usize), FilterError> {
    let count = u16::try_from(entries.len())
        .map_err(|_| FilterError::InvalidExif("IFD giriş sayısı u16 sınırını aştı.".to_string()))?;
    push_u16(out, count, endian);
    let entries_base = out.len();

    for entry in entries {
        push_u16(out, entry.tag, endian);
        push_u16(out, entry.field_type, endian);
        push_u32(out, entry.count, endian);
        out.extend_from_slice(&[0, 0, 0, 0]);
    }

    let next_ifd_patch = out.len();
    push_u32(out, 0, endian);
    Ok((entries_base, next_ifd_patch))
}

fn write_entry_value(
    out: &mut Vec<u8>,
    entry_val_pos: usize,
    entry: &ParsedEntry,
    endian: Endian,
) -> Result<(), FilterError> {
    if entry.value_bytes.len() <= 4 {
        let mut inline = [0u8; 4];
        inline[..entry.value_bytes.len()].copy_from_slice(&entry.value_bytes);
        out[entry_val_pos..entry_val_pos + 4].copy_from_slice(&inline);
        return Ok(());
    }

    if out.len() % 2 == 1 {
        out.push(0);
    }
    let data_offset = u32::try_from(out.len()).map_err(|_| {
        FilterError::InvalidExif("TIFF çıktı boyutu u32 sınırını aştı.".to_string())
    })?;
    patch_u32(out, entry_val_pos, data_offset, endian);
    out.extend_from_slice(&entry.value_bytes);
    Ok(())
}

fn type_unit_size(field_type: u16) -> Option<usize> {
    match field_type {
        1 | 2 | 6 | 7 => Some(1),
        3 | 8 => Some(2),
        4 | 9 | 11 => Some(4),
        5 | 10 | 12 => Some(8),
        _ => None,
    }
}

fn read_u16(data: &[u8], offset: usize, endian: Endian) -> Result<u16, FilterError> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| FilterError::InvalidExif("u16 offset taşması.".to_string()))?;
    if end > data.len() {
        return Err(FilterError::InvalidExif(
            "Beklenmeyen EXIF sonu (u16).".to_string(),
        ));
    }
    let bytes = [data[offset], data[offset + 1]];
    Ok(match endian {
        Endian::Little => u16::from_le_bytes(bytes),
        Endian::Big => u16::from_be_bytes(bytes),
    })
}

fn read_u32(data: &[u8], offset: usize, endian: Endian) -> Result<u32, FilterError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| FilterError::InvalidExif("u32 offset taşması.".to_string()))?;
    if end > data.len() {
        return Err(FilterError::InvalidExif(
            "Beklenmeyen EXIF sonu (u32).".to_string(),
        ));
    }
    let bytes = [
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ];
    Ok(match endian {
        Endian::Little => u32::from_le_bytes(bytes),
        Endian::Big => u32::from_be_bytes(bytes),
    })
}

fn push_u16(out: &mut Vec<u8>, value: u16, endian: Endian) {
    let bytes = match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    };
    out.extend_from_slice(&bytes);
}

fn push_u32(out: &mut Vec<u8>, value: u32, endian: Endian) {
    let bytes = match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    };
    out.extend_from_slice(&bytes);
}

fn patch_u32(out: &mut [u8], pos: usize, value: u32, endian: Endian) {
    let bytes = match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    };
    out[pos..pos + 4].copy_from_slice(&bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_exif(endian: Endian) -> Vec<u8> {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(match endian {
            Endian::Little => b"II",
            Endian::Big => b"MM",
        });
        push_u16(&mut tiff, 0x002A, endian);
        push_u32(&mut tiff, 8, endian);

        // IFD0: Make, Artist, ExifIFDPointer, GPSInfoIFDPointer (4 entries)
        let ifd0_base = tiff.len();
        push_u16(&mut tiff, 4, endian);
        let push_entry = |buf: &mut Vec<u8>, tag: u16, ftype: u16, count: u32, val: [u8; 4]| {
            push_u16(buf, tag, endian);
            push_u16(buf, ftype, endian);
            push_u32(buf, count, endian);
            buf.extend_from_slice(&val);
        };
        let make = b"Canon\0";
        let artist = b"SECRET_ARTIST\0";
        push_entry(&mut tiff, TAG_MAKE, 2, make.len() as u32, [0; 4]);
        push_entry(&mut tiff, 0x013B, 2, artist.len() as u32, [0; 4]); // Artist
        push_entry(&mut tiff, TAG_EXIF_IFD_POINTER, 4, 1, [0; 4]);
        push_entry(&mut tiff, TAG_GPS_IFD_POINTER, 4, 1, [0; 4]);
        push_u32(&mut tiff, 0, endian); // next IFD

        let make_off = tiff.len() as u32;
        tiff.extend_from_slice(make);
        patch_u32(&mut tiff, ifd0_base + 2 + 8, make_off, endian);

        let artist_off = tiff.len() as u32;
        tiff.extend_from_slice(artist);
        patch_u32(&mut tiff, ifd0_base + 2 + 12 + 8, artist_off, endian);

        // ExifIFD: ISO, BodySerialNumber, DateTimeOriginal
        let exif_off = tiff.len() as u32;
        patch_u32(&mut tiff, ifd0_base + 2 + 24 + 8, exif_off, endian);
        let exif_base = tiff.len();
        push_u16(&mut tiff, 3, endian);
        let iso_inline = match endian {
            Endian::Little => 400u16.to_le_bytes(),
            Endian::Big => 400u16.to_be_bytes(),
        };
        push_entry(
            &mut tiff,
            TAG_ISO,
            3,
            1,
            [iso_inline[0], iso_inline[1], 0, 0],
        );
        let date = b"2026:12:31 12:00:00\0";
        let serial = b"SN99887766\0";
        push_entry(
            &mut tiff,
            TAG_DATE_TIME_ORIGINAL,
            2,
            date.len() as u32,
            [0; 4],
        );
        push_entry(&mut tiff, 0xA431, 2, serial.len() as u32, [0; 4]); // BodySerialNumber
        push_u32(&mut tiff, 0, endian);

        let date_off = tiff.len() as u32;
        tiff.extend_from_slice(date);
        patch_u32(&mut tiff, exif_base + 2 + 12 + 8, date_off, endian);

        let serial_off = tiff.len() as u32;
        tiff.extend_from_slice(serial);
        patch_u32(&mut tiff, exif_base + 2 + 24 + 8, serial_off, endian);

        // GPS IFD: GPSLatitudeRef = "N\0" + sentinel payload
        let gps_off = tiff.len() as u32;
        patch_u32(&mut tiff, ifd0_base + 2 + 36 + 8, gps_off, endian);
        let gps_base = tiff.len();
        push_u16(&mut tiff, 1, endian);
        let secret_gps = b"GPS_LAT_41_0082\0";
        push_entry(&mut tiff, 0x0002, 2, secret_gps.len() as u32, [0; 4]);
        push_u32(&mut tiff, 0, endian);
        let secret_gps_off = tiff.len() as u32;
        tiff.extend_from_slice(secret_gps);
        patch_u32(&mut tiff, gps_base + 2 + 8, secret_gps_off, endian);

        let mut out = EXIF_HEADER_PREFIX.to_vec();
        out.extend_from_slice(&tiff);
        out
    }

    #[test]
    fn has_gps_in_xmp_detects_markers_case_insensitively() {
        assert!(has_gps_in_xmp_bytes(
            br#"<rdf:Description exif:GPSLatitude="41,0N"/>"#
        ));
        assert!(has_gps_in_xmp_bytes(b"some header gpslongitude=28.9"));
        assert!(!has_gps_in_xmp_bytes(
            br#"<rdf:Description dc:creator="Alice"/>"#
        ));
    }

    #[test]
    fn gps_only_strips_gps_pointer_and_payload_in_both_endians() {
        for endian in [Endian::Little, Endian::Big] {
            let exif = build_synthetic_exif(endian);
            let (filtered, changed) =
                filter_exif_payload(&exif, StripMode::GpsOnly).expect("filter should succeed");
            assert!(changed);
            assert!(filtered.starts_with(EXIF_HEADER_PREFIX));
            assert!(!contains_subslice(&filtered, b"GPS_LAT_41_0082"));
            assert!(contains_subslice(&filtered, b"Canon\0"));
            assert!(contains_subslice(&filtered, b"SECRET_ARTIST\0"));
            assert!(contains_subslice(&filtered, b"2026:12:31 12:00:00\0"));
        }
    }

    #[test]
    fn keep_camera_and_date_strips_gps_artist_and_serial_in_both_endians() {
        for endian in [Endian::Little, Endian::Big] {
            let exif = build_synthetic_exif(endian);
            let (filtered, changed) = filter_exif_payload(&exif, StripMode::KeepCameraAndDate)
                .expect("filter should succeed");
            assert!(changed);
            assert!(!contains_subslice(&filtered, b"GPS_LAT_41_0082"));
            assert!(!contains_subslice(&filtered, b"SECRET_ARTIST"));
            assert!(!contains_subslice(&filtered, b"SN99887766"));
            assert!(contains_subslice(&filtered, b"Canon\0"));
            assert!(contains_subslice(&filtered, b"2026:12:31 12:00:00\0"));
        }
    }

    #[test]
    fn invalid_exif_returns_err() {
        assert!(filter_exif_payload(b"bad", StripMode::GpsOnly).is_err());
        assert!(filter_exif_payload(b"Exif\0\0XX\x00\x2A", StripMode::KeepCameraAndDate).is_err());
    }
}
